use crate::{
    features::launcher::{resolver, runtime, runtime_inject},
    integrations::loaders::version_manifests,
    system::activity,
    Logger,
};
use api_types::{launcher::LaunchResult, profiles::KableProfile};
use std::{
    process::{Command, Stdio},
    time::Instant,
};
use tokio::{process::Command as TokioCommand, task::JoinHandle};

/// Launches a profile and returns as soon as the game process runs.
pub async fn launch_game(profile: KableProfile) -> Result<LaunchResult, String> {
    start_game(profile).await.map(|(result, _)| result)
}

/// Launches a profile and returns once the game has exited and its play time is saved.
pub async fn launch_game_and_wait(profile: KableProfile) -> Result<(), String> {
    let (_, exit) = start_game(profile).await?;

    exit.await.map_err(|error| format!("Waiting for the game was interrupted: {error}"))
}

/// Returns the launched game and the task that follows it until it exits.
async fn start_game(profile: KableProfile) -> Result<(LaunchResult, JoinHandle<()>), String> {
    let launch_started = Instant::now();

    let mut phases = PhaseTimer::new();

    activity::phase("Preparing");

    // Ensure the version manifest and its parent manifests are installed.
    version_manifests::ensure_version_installed(&profile.version).await?;
    phases.mark("manifests");

    // Prepare the isolated filesystem environment for this profile.
    let runtime = runtime::prepare(&profile).await?;
    phases.mark("runtime");

    // Resolve the Minecraft command against the prepared runtime.
    let cmd = resolver::resolve(profile.clone(), &runtime.game_dir).await?;
    phases.mark("resolve");

    let command = redacted_command(&cmd);
    Logger::debug_global(format!("Launching game: {command}").as_str(), Some(profile.id.as_str()));

    // Spawn Minecraft inside the profile-specific runtime directory.
    let mut tokio_cmd = TokioCommand::new(cmd.get_program());
    tokio_cmd.args(cmd.get_args());
    tokio_cmd.current_dir(&runtime.game_dir);

    #[cfg(target_os = "windows")]
    {
        tokio_cmd.creation_flags(0x08000000);
    }

    tokio_cmd.stdout(Stdio::piped());
    tokio_cmd.stderr(Stdio::piped());

    let child = match tokio_cmd.spawn() {
        Ok(child) => child,
        Err(error) => {
            let _ = crate::features::advanced::symlink::cleanup_profile(&profile.id).await;
            return Err(format!("Failed to launch: {error}"));
        }
    };

    // Only missing after the process has been waited for.
    let pid = child.id().ok_or_else(|| "The game process has no ID".to_string())?;
    phases.mark("spawn");

    crate::system::processes::track_process(pid);

    // Update profile metadata after a successful process spawn (single save).
    if let Err(error) = crate::features::profiles::management::record_launch(&profile).await {
        Logger::error_global(format!("Failed to record launch in profile metadata: {error}").as_str(), Some(profile.id.as_str()));
    }
    phases.mark("metadata");

    let (runtime_id, runtime_process, pipeline) = runtime_inject::handle_injections(profile.clone(), child);

    let exit = runtime_process.run(pipeline)?;
    phases.mark("inject");

    Logger::debug_global(format!("Game launched with PID: {}, Runtime ID: {}", pid, runtime_id).as_str(), Some(profile.id.as_str()));

    Logger::info(
        format!("Launched {} in {} ms ({})", profile.version.id, launch_started.elapsed().as_millis(), phases.summary()).as_str(),
        Some(profile.id.as_str()),
    );

    Ok((LaunchResult { pid, runtime_id: runtime_id.to_string(), command }, exit))
}

/// Formats the launch command for display, without the account's credentials.
fn redacted_command(cmd: &Command) -> String {
    let program = cmd.get_program().to_string_lossy();

    let mut redact_next = false;

    let args = cmd
        .get_args()
        .map(|arg| {
            let arg = arg.to_string_lossy();

            if redact_next {
                redact_next = false;
                return "<redacted>".to_string();
            }

            if matches!(arg.as_ref(), "--accessToken" | "--clientId" | "--xuid") {
                redact_next = true;
            }

            if arg.contains(' ') || arg.contains(';') {
                format!("{arg:?}")
            } else {
                arg.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");

    format!("{program:?} {args}")
}

/// Records the duration of consecutive launch phases.
struct PhaseTimer {
    last: Instant,
    phases: Vec<(&'static str, u128)>,
}

impl PhaseTimer {
    fn new() -> Self {
        Self { last: Instant::now(), phases: Vec::new() }
    }

    fn mark(&mut self, phase: &'static str) {
        let now = Instant::now();
        self.phases.push((phase, now.duration_since(self.last).as_millis()));
        self.last = now;
    }

    fn summary(&self) -> String {
        self.phases.iter().map(|(phase, ms)| format!("{phase}: {ms} ms")).collect::<Vec<_>>().join(", ")
    }
}
