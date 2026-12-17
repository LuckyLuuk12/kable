use crate::features::logging::process::{LogEvent, ProcessLogParser};
use crate::features::logging::store;
use crate::Logger;
use api_types::profiles::KableProfile;
use serde_json::Value;
use std::sync::Arc;
use tauri::Emitter;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Child;

pub type RuntimeId = uuid::Uuid;

#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)]
pub enum ProcessEvent {
    GameLaunched(KableProfile),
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
    pub async fn run(self, pipeline: ProcessPipeline) -> Result<(), String> {
        let mut child = self.child;
        let id = self.id;

        pipeline.emit(id, ProcessEvent::GameLaunched(self.profile.clone()));

        Logger::debug(
            format!("ProcessRuntime started for profile: {}, PID: {}", self.profile.id, child.id().unwrap_or(0)).as_str(),
            Some(self.profile.id.as_str()),
        );

        let stdout = child.stdout.take().ok_or("missing stdout")?;
        let stderr = child.stderr.take().ok_or("missing stderr")?;

        tokio::spawn(Self::pipe_stdout(stdout, id, pipeline.clone()));
        tokio::spawn(Self::pipe_stderr(stderr, id, pipeline.clone()));

        tokio::spawn(Self::wait_exit(child, id, pipeline, self.profile, self.started_at));

        Ok(())
    }

    async fn pipe_stdout(stdout: impl tokio::io::AsyncRead + Unpin, id: RuntimeId, pipeline: ProcessPipeline) {
        let mut lines = BufReader::new(stdout).lines();
        let mut parser = ProcessLogParser::new();

        while let Ok(Some(line)) = lines.next_line().await {
            let mut log = parser.parse_line(&line);
            log.instance_id = Some(id.to_string());

            pipeline.emit(id, ProcessEvent::Log(log));
        }
    }

    async fn pipe_stderr(stderr: impl tokio::io::AsyncRead + Unpin, id: RuntimeId, pipeline: ProcessPipeline) {
        let mut lines = BufReader::new(stderr).lines();
        let mut parser = ProcessLogParser::new();

        while let Ok(Some(line)) = lines.next_line().await {
            let mut log = parser.parse_line(&line);
            log.instance_id = Some(id.to_string());

            pipeline.emit(id, ProcessEvent::Log(log));
        }
    }

    async fn wait_exit(mut child: Child, id: RuntimeId, pipeline: ProcessPipeline, profile: KableProfile, started_at: std::time::Instant) {
        let status = child.wait().await;

        let code = status.map(|status| status.code().unwrap_or(-1)).unwrap_or(-1);

        let duration_ms = started_at.elapsed().as_millis().min(u32::MAX as u128) as u32;

        if let Err(error) = crate::features::profiles::management::add_play_time(profile.clone(), duration_ms).await {
            Logger::error_global(format!("Failed to update total play time: {error}").as_str(), Some(profile.id.as_str()));
        }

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

pub fn handle_injections(profile: KableProfile, child: Child) -> (RuntimeId, ProcessRuntime, ProcessPipeline) {
    let runtime_id = uuid::Uuid::new_v4();

    let pipeline = ProcessPipeline::new().with_sink(Arc::new(TauriSink));

    let runtime = ProcessRuntime { id: runtime_id, child, profile, started_at: std::time::Instant::now() };

    (runtime_id, runtime, pipeline)
}
