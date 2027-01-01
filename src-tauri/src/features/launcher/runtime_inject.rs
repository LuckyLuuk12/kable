use crate::features::logging::manager::LogManager;
use crate::features::logging::process::{LogEvent, LogLevel, ProcessLogParser};
use crate::features::logging::store;
use crate::Logger;
use api_types::profiles::KableProfile;
use serde_json::Value;
use std::sync::Arc;
use tauri::Emitter;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Child;
use tokio::task::JoinHandle;

pub type RuntimeId = uuid::Uuid;

/// How long to wait for remaining output after the game exited.
const OUTPUT_GRACE_PERIOD: std::time::Duration = std::time::Duration::from_secs(2);

#[derive(Clone, Debug)]
pub enum ProcessEvent {
    GameLaunched(Box<KableProfile>),
    Log(LogEvent),
    Exit(i32),

    Custom { key: &'static str, data: Value },
}

pub trait ProcessSink: Send + Sync + 'static {
    fn handle(&self, runtime_id: RuntimeId, event: ProcessEvent);
}

#[derive(Clone)]
pub struct ProcessPipeline {
    sinks: Arc<[Arc<dyn ProcessSink>]>,
}

impl ProcessPipeline {
    pub fn new() -> Self {
        Self { sinks: Arc::from([]) }
    }

    pub fn with_sink(self, sink: Arc<dyn ProcessSink>) -> Self {
        let mut vec = Vec::with_capacity(self.sinks.len() + 1);

        vec.extend(self.sinks.iter().cloned());
        vec.push(sink);

        Self { sinks: Arc::from(vec) }
    }

    pub fn emit(&self, runtime_id: RuntimeId, event: ProcessEvent) {
        for sink in self.sinks.iter() {
            sink.handle(runtime_id, event.clone());
        }
    }
}

impl Default for ProcessPipeline {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug)]
pub struct ProcessRuntime {
    pub id: RuntimeId,
    pub child: Child,
    pub profile: KableProfile,
    pub started_at: std::time::Instant,
}

impl ProcessRuntime {
    /// Starts forwarding the game's output and exit to the pipeline.
    ///
    /// The returned task ends once the game has exited and everything about it is recorded.
    pub fn run(self, pipeline: ProcessPipeline) -> Result<JoinHandle<()>, String> {
        let mut child = self.child;
        let id = self.id;

        pipeline.emit(id, ProcessEvent::GameLaunched(Box::new(self.profile.clone())));

        Logger::debug(
            format!("ProcessRuntime started for profile: {}, PID: {}", self.profile.id, child.id().unwrap_or(0)).as_str(),
            Some(self.profile.id.as_str()),
        );

        let stdout = child.stdout.take().ok_or("missing stdout")?;
        let stderr = child.stderr.take().ok_or("missing stderr")?;

        let output = [
            tokio::spawn(Self::pipe_output(stdout, id, pipeline.clone())),
            tokio::spawn(Self::pipe_output(stderr, id, pipeline.clone())),
        ];

        Ok(tokio::spawn(Self::wait_exit(child, id, pipeline, self.profile, self.started_at, output)))
    }

    /// Forwards every line of a game output stream to the log pipeline.
    ///
    /// Java may print in the system's native code page, so invalid UTF-8 is
    /// replaced instead of ending the capture.
    async fn pipe_output(output: impl tokio::io::AsyncRead + Unpin, id: RuntimeId, pipeline: ProcessPipeline) {
        let mut reader = BufReader::new(output);
        let mut buffer = Vec::new();
        let mut parser = ProcessLogParser::new();

        loop {
            buffer.clear();

            match reader.read_until(b'\n', &mut buffer).await {
                Ok(0) => break,
                Ok(_) => {}
                Err(error) => {
                    Logger::warn_global(&format!("Stopped reading game output: {error}"), None);
                    break;
                }
            }

            let line = String::from_utf8_lossy(&buffer);
            let mut log = parser.parse_line(line.trim_end_matches(['\r', '\n']));
            log.instance_id = Some(id.to_string());

            pipeline.emit(id, ProcessEvent::Log(log));
        }
    }

    async fn wait_exit(
        mut child: Child,
        id: RuntimeId,
        pipeline: ProcessPipeline,
        profile: KableProfile,
        started_at: std::time::Instant,
        output: [JoinHandle<()>; 2],
    ) {
        let pid = child.id();
        let status = child.wait().await;

        if let Some(pid) = pid {
            crate::system::processes::untrack_process(pid);
        }

        let code = status.map(|status| status.code().unwrap_or(-1)).unwrap_or(-1);

        let duration_ms = u64::try_from(started_at.elapsed().as_millis()).unwrap_or(u64::MAX);

        if let Err(error) = crate::features::profiles::management::add_play_time(profile.clone(), duration_ms).await {
            Logger::error_global(format!("Failed to update total play time: {error}").as_str(), Some(profile.id.as_str()));
        }

        // The last lines often explain a crash, so wait for them. Programs started by the
        // game can keep its output open, hence the limit.
        let _ = tokio::time::timeout(OUTPUT_GRACE_PERIOD, futures::future::join_all(output)).await;

        pipeline.emit(id, ProcessEvent::Exit(code));
    }
}

pub struct TauriSink;

impl ProcessSink for TauriSink {
    fn handle(&self, runtime_id: RuntimeId, event: ProcessEvent) {
        let Ok(app) = crate::app_handle() else {
            return;
        };

        match event {
            ProcessEvent::GameLaunched(profile) => {
                store::register_instance(&runtime_id.to_string(), &profile.metadata.name);

                let _ = app.emit(
                    "game-launched",
                    serde_json::json!({
                        "runtimeId": runtime_id,
                        "profile": profile
                    }),
                );
            }

            // Log lines go to the store only; the frontend fetches what it renders.
            ProcessEvent::Log(log_event) => {
                store::push_game(&runtime_id.to_string(), &log_event);
            }

            ProcessEvent::Exit(code) => {
                store::finish_instance(&runtime_id.to_string(), code);

                let _ = app.emit(
                    "game-process-event",
                    serde_json::json!({
                        "runtimeId": runtime_id,
                        "type": "exit",
                        "data": {
                            "exitCode": code
                        }
                    }),
                );
            }

            ProcessEvent::Custom { key, data } => {
                let _ = app.emit(
                    "game-process-event",
                    serde_json::json!({
                        "runtimeId": runtime_id,
                        "type": key,
                        "data": data
                    }),
                );
            }
        }
    }
}

/// Writes the game's output to the log files of its profile.
struct FileSink {
    profile_id: String,
}

impl ProcessSink for FileSink {
    fn handle(&self, _runtime_id: RuntimeId, event: ProcessEvent) {
        let event = match event {
            ProcessEvent::Log(event) => event,
            ProcessEvent::Exit(code) => LogEvent::message(LogLevel::Info, format!("Game exited with code {code}")),
            ProcessEvent::GameLaunched(profile) => LogEvent::message(LogLevel::Info, format!("Launched {}", profile.metadata.name)),
            ProcessEvent::Custom { .. } => return,
        };

        LogManager::write_file(&LogEvent { instance_id: Some(self.profile_id.clone()), ..event });
    }
}

pub fn handle_injections(profile: KableProfile, child: Child) -> (RuntimeId, ProcessRuntime, ProcessPipeline) {
    let runtime_id = uuid::Uuid::new_v4();

    let pipeline = ProcessPipeline::new().with_sink(Arc::new(TauriSink)).with_sink(Arc::new(FileSink { profile_id: profile.id.clone() }));

    let runtime = ProcessRuntime { id: runtime_id, child, profile, started_at: std::time::Instant::now() };

    (runtime_id, runtime, pipeline)
}
