use crate::features::logging::file::{export, LogFileWriter};
use crate::features::logging::process::{LogEvent, LogLevel};
use crate::features::logging::store;
use api_types::settings::CategorizedLauncherSettings;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

/// Central orchestration layer
/// Owns the file pipeline and routes events to it and the in-memory store
pub struct LogManager {
    inner: Arc<Mutex<Inner>>,
}

struct Inner {
    file: Option<LogFileWriter>,
}

impl LogManager {
    pub fn init() {
        let file = match crate::system::fs::kable_dir() {
            Ok(folder) => Some(LogFileWriter::new(folder.join(crate::constants::LOGS_DIR))),
            Err(error) => {
                Self::console_emit(LogLevel::Error, &format!("Logs are not saved: {error}"), None);
                None
            }
        };

        Self::inner().file = file;
    }

    /// Core routing entrypoint
    pub fn emit(event: LogEvent) {
        store::push(&event);
        Self::write_file(&event);
    }

    /// Saves an event without showing it as a launcher log.
    pub fn write_file(event: &LogEvent) {
        if let Some(file) = &Self::inner().file {
            file.write(event);
        }
    }

    /// Console fallback (no state, no dependencies)
    pub fn console_emit(level: LogLevel, message: &str, instance_id: Option<&str>) {
        match level {
            LogLevel::Info => println!("[INFO] {}", message),
            LogLevel::Warn => println!("[WARN] {}", message),
            LogLevel::Error => eprintln!("[ERROR] {}", message),
            LogLevel::Debug => println!("[DEBUG] {}", message),
        }

        if let Some(id) = instance_id {
            println!("instance: {}", id);
        }
    }

    pub fn update_settings(settings: &CategorizedLauncherSettings) {
        if let Some(file) = &Self::inner().file {
            file.update_settings(settings);
        }

        store::set_launcher_capacity(settings.logging.max_memory_logs as usize);
    }

    pub fn cleanup() -> Result<(), String> {
        // Not under the lock, because this can take a while.
        let cleanup = Self::inner().file.as_ref().map(LogFileWriter::cleanup_task);

        cleanup.map_or(Ok(()), |cleanup| cleanup())
    }

    pub fn export(instance_id: Option<String>) -> Result<PathBuf, String> {
        let file = Self::inner().file.as_ref().map(LogFileWriter::logs_dir);
        let logs_dir = file.ok_or_else(|| "Logs are not being saved".to_string())?;

        export(&logs_dir, instance_id.as_deref())
    }

    fn inner() -> MutexGuard<'static, Inner> {
        Self::global().inner.lock().expect("log manager lock poisoned")
    }

    fn global() -> &'static Self {
        use std::sync::OnceLock;

        static INSTANCE: OnceLock<LogManager> = OnceLock::new();

        INSTANCE.get_or_init(|| LogManager { inner: Arc::new(Mutex::new(Inner { file: None })) })
    }
}
