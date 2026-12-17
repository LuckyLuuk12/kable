use crate::features::logging::file::LogFileWriter;
use crate::features::logging::process::{LogEvent, LogLevel};
use crate::features::logging::store;
use api_types::settings::CategorizedLauncherSettings;
use std::sync::{Arc, Mutex};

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
        let manager = Self::global();
        let mut inner = manager.inner.lock().unwrap();

        inner.file = Some(LogFileWriter::new());
    }

    /// Core routing entrypoint
    pub fn emit(event: LogEvent) {
        store::push(&event);

        let manager = Self::global();
        let inner = manager.inner.lock().unwrap();

        if let Some(file) = &inner.file {
            file.write(&event);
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
        let manager = Self::global();
        let inner = manager.inner.lock().unwrap();

        if let Some(file) = &inner.file {
            file.update_settings(settings);
        }

        store::set_launcher_capacity(settings.logging.max_memory_logs as usize);
    }

    pub fn cleanup() -> Result<(), String> {
        let manager = Self::global();
        let inner = manager.inner.lock().unwrap();

        if let Some(file) = &inner.file {
            file.cleanup().map_err(|e| e.to_string())?;
        }

        Ok(())
    }

    pub fn export(instance_id: Option<String>) -> Result<(), String> {
        let manager = Self::global();
        let inner = manager.inner.lock().unwrap();

        if let Some(file) = &inner.file {
            file.export(instance_id).map_err(|e| e.to_string())?;
        }

        Ok(())
    }

    fn global() -> &'static Self {
        use std::sync::OnceLock;

        static INSTANCE: OnceLock<LogManager> = OnceLock::new();

        INSTANCE.get_or_init(|| LogManager { inner: Arc::new(Mutex::new(Inner { file: None })) })
    }
}
