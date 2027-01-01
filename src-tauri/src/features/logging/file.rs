//! Saves logs to files, and rotates, compresses, exports and removes those.
//!
//! Files are `logs/launcher/launcher-<day>.log` and `logs/installations/<profile>/installations-<day>.log`.
//! A file that reaches the size limit is renamed to include the time, and compressed if enabled.

use crate::{features::logging::process::LogEvent, system::fs::validate_name};
use api_types::settings::CategorizedLauncherSettings;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    mpsc::{sync_channel, Receiver, SyncSender},
    Arc, Mutex,
};
use std::time::{Duration, SystemTime};

const LAUNCHER_FOLDER: &str = "launcher";
const INSTALLATIONS_FOLDER: &str = "installations";

/// Entries waiting to be written. More are dropped, so that logging never slows down the game.
const QUEUE_LENGTH: usize = 16_384;

/// Entries written at once.
const MAX_BATCH: usize = 1_024;

const MILLIS_PER_DAY: i64 = 86_400_000;

/// Writes logs on its own thread.
pub struct LogFileWriter {
    sender: SyncSender<LogEvent>,
    dropped: Arc<AtomicU64>,
    config: Arc<Mutex<FileConfig>>,
}

#[derive(Clone)]
struct FileConfig {
    enable_persistent: bool,
    enable_compression: bool,
    size_limit_mb: u64,
    retention_days: u64,
    logs_dir: PathBuf,
}

impl LogFileWriter {
    pub fn new(logs_dir: PathBuf) -> Self {
        let (sender, receiver) = sync_channel(QUEUE_LENGTH);

        let config = Arc::new(Mutex::new(FileConfig {
            enable_persistent: true,
            enable_compression: true,
            size_limit_mb: 10,
            retention_days: 30,
            logs_dir,
        }));
        let dropped = Arc::new(AtomicU64::new(0));

        std::thread::spawn({
            let (config, dropped) = (config.clone(), dropped.clone());
            move || write_events(&receiver, &config, &dropped)
        });

        Self { sender, dropped, config }
    }

    pub fn write(&self, event: &LogEvent) {
        if self.sender.try_send(event.clone()).is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn update_settings(&self, settings: &CategorizedLauncherSettings) {
        let mut config = lock(&self.config);

        config.enable_persistent = settings.logging.persistent;
        config.enable_compression = settings.logging.compression;
        config.size_limit_mb = u64::from(settings.logging.max_file_size_mb);
        config.retention_days = u64::from(settings.logging.retention_days);
    }

    pub fn logs_dir(&self) -> PathBuf {
        lock(&self.config).logs_dir.clone()
    }

    /// Returns a function that removes the files older than the retention period.
    pub fn cleanup_task(&self) -> impl FnOnce() -> Result<(), String> {
        let config = lock(&self.config).clone();

        move || {
            let age = Duration::from_secs(config.retention_days.saturating_mul(24 * 60 * 60));
            let Some(cutoff) = SystemTime::now().checked_sub(age) else {
                return Ok(());
            };

            [LAUNCHER_FOLDER, INSTALLATIONS_FOLDER]
                .iter()
                .try_for_each(|folder| remove_older(&config.logs_dir.join(folder), cutoff))
        }
    }
}

fn lock(config: &Mutex<FileConfig>) -> std::sync::MutexGuard<'_, FileConfig> {
    config.lock().expect("log file settings lock poisoned")
}

/// Runs until the writer is dropped.
fn write_events(receiver: &Receiver<LogEvent>, config: &Mutex<FileConfig>, dropped: &AtomicU64) {
    while let Ok(first) = receiver.recv() {
        let config = lock(config).clone();
        let events = std::iter::once(first).chain(receiver.try_iter().take(MAX_BATCH - 1));
        let mut batch: HashMap<PathBuf, String> = HashMap::new();

        for event in events {
            let text = batch.entry(log_path(&config.logs_dir, &event)).or_default();

            text.push_str(&format!("[{}] {} {}\n", format_time(event.timestamp), event.level, event.message));

            let missing = dropped.swap(0, Ordering::Relaxed);
            if missing > 0 {
                text.push_str(&format!("[{}] warn {missing} log entries could not be saved in time\n", format_time(event.timestamp)));
            }
        }

        if !config.enable_persistent {
            continue;
        }

        for (path, text) in batch {
            if let Err(error) = append(&config, &path, &text) {
                // Not through the logger, which would send this right back here.
                eprintln!("Failed to write {}: {error}", path.display());
            }
        }
    }
}

fn log_path(logs_dir: &Path, event: &LogEvent) -> PathBuf {
    let day = event.timestamp / MILLIS_PER_DAY;

    match event.instance_id.as_deref().filter(|id| validate_name(id).is_ok()) {
        Some(id) => logs_dir.join(INSTALLATIONS_FOLDER).join(id).join(format!("{INSTALLATIONS_FOLDER}-{day}.log")),
        None => logs_dir.join(LAUNCHER_FOLDER).join(format!("{LAUNCHER_FOLDER}-{day}.log")),
    }
}

fn format_time(timestamp: i64) -> String {
    chrono::DateTime::from_timestamp_millis(timestamp)
        .map_or_else(|| timestamp.to_string(), |time| time.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

fn append(config: &FileConfig, path: &Path, text: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let limit = config.size_limit_mb.saturating_mul(1024 * 1024);

    if fs::metadata(path).is_ok_and(|metadata| metadata.len() > limit) {
        rotate(path, config.enable_compression)?;
    }

    OpenOptions::new().create(true).append(true).open(path)?.write_all(text.as_bytes())
}

/// Renames a full log file, so that a new one is started.
fn rotate(path: &Path, compress_file: bool) -> io::Result<()> {
    let now = chrono::Utc::now().timestamp_millis();
    // Files within one millisecond only happen with a tiny limit, but must never replace each other.
    let rotated = (now..).map(|time| path.with_extension(format!("{time}.log"))).find(|path| !path.exists()).unwrap_or_default();

    fs::rename(path, &rotated)?;

    if compress_file {
        std::thread::spawn(move || {
            if let Err(error) = compress(&rotated) {
                eprintln!("Failed to compress {}: {error}", rotated.display());
            }
        });
    }

    Ok(())
}

/// Replaces a log file by an archive of it. The file stays when this fails.
fn compress(path: &Path) -> Result<(), String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let archive = path.with_extension("log.7z");

    let write = || -> Result<(), sevenz_rust::Error> {
        let mut encoder = sevenz_rust::SevenZWriter::new(File::create(&archive)?)?;

        encoder.push_archive_entry(sevenz_rust::SevenZArchiveEntry::from_path(path, name), Some(File::open(path)?))?;
        encoder.finish()?;

        Ok(())
    };

    if let Err(error) = write() {
        let _ = fs::remove_file(&archive);
        return Err(error.to_string());
    }

    fs::remove_file(path).map_err(|error| error.to_string())
}

/// Removes files that were last written before `cutoff`, and folders that are empty after that.
fn remove_older(folder: &Path, cutoff: SystemTime) -> Result<(), String> {
    if !folder.exists() {
        return Ok(());
    }

    let describe = |error: io::Error| format!("Failed to read {}: {error}", folder.display());

    for entry in fs::read_dir(folder).map_err(describe)? {
        let entry = entry.map_err(describe)?;
        let metadata = entry.metadata().map_err(describe)?;
        let path = entry.path();

        if metadata.is_dir() {
            remove_older(&path, cutoff)?;
            // Fails when it's not empty, which is fine.
            let _ = fs::remove_dir(path);
        } else if metadata.is_file() && metadata.modified().is_ok_and(|modified| modified < cutoff) {
            fs::remove_file(&path).map_err(|error| format!("Failed to remove {}: {error}", path.display()))?;
        }
    }

    Ok(())
}

/// Combines the log files of a profile, or of the launcher, into one text file and returns its path.
pub fn export(logs_dir: &Path, instance_id: Option<&str>) -> Result<PathBuf, String> {
    let (folder, name) = match instance_id {
        Some(id) => (logs_dir.join(INSTALLATIONS_FOLDER).join(validate_name(id)?), id),
        None => (logs_dir.join(LAUNCHER_FOLDER), "launcher"),
    };

    let mut files: Vec<(SystemTime, PathBuf)> = fs::read_dir(&folder)
        .map_err(|error| format!("There are no saved logs in {}: {error}", folder.display()))?
        .flatten()
        .filter_map(|entry| Some((entry.metadata().ok().filter(fs::Metadata::is_file)?.modified().ok()?, entry.path())))
        .collect();

    files.sort();

    let exports = logs_dir.join(crate::constants::EXPORTS_DIR);
    let target = exports.join(format!("logs_{name}_{}.txt", chrono::Utc::now().format("%Y-%m-%d_%H-%M-%S%.3f")));
    let describe = |error: io::Error| format!("Failed to export logs to {}: {error}", target.display());

    fs::create_dir_all(&exports).map_err(describe)?;
    let mut output = io::BufWriter::new(File::create(&target).map_err(describe)?);

    for (_, path) in files {
        copy_log(&path, &mut output).map_err(|error| format!("Failed to export {}: {error}", path.display()))?;
    }

    output.flush().map_err(describe)?;

    Ok(target)
}

fn copy_log(path: &Path, output: &mut impl Write) -> Result<(), String> {
    if path.extension().is_some_and(|extension| extension == "7z") {
        let mut archive = sevenz_rust::SevenZReader::open(path, sevenz_rust::Password::empty()).map_err(|error| error.to_string())?;

        return archive
            .for_each_entries(|_, reader| {
                io::copy(reader, output)?;
                Ok(true)
            })
            .map_err(|error| error.to_string());
    }

    File::open(path).and_then(|mut file| io::copy(&mut file, output)).map(|_| ()).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_folder(folder: &Path) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path()).collect();
        files.sort();
        files
    }

    #[test]
    fn rotated_files_never_replace_each_other() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("launcher-1.log");

        for text in ["first\n", "second\n", "third\n"] {
            fs::write(&path, text).unwrap();
            rotate(&path, false).unwrap();
        }

        let contents: Vec<String> = read_folder(folder.path()).iter().map(|path| fs::read_to_string(path).unwrap()).collect();

        assert_eq!(contents, ["first\n", "second\n", "third\n"]);
    }

    #[test]
    fn exports_compressed_and_plain_logs() {
        let logs = tempfile::tempdir().unwrap();
        let folder = logs.path().join(INSTALLATIONS_FOLDER).join("profile");
        let old = folder.join("installations-1.5.log");

        fs::create_dir_all(&folder).unwrap();
        fs::write(&old, "old\n").unwrap();
        compress(&old).unwrap();
        assert!(!old.exists());

        // File times can be too coarse to order files that are written right after each other.
        std::thread::sleep(Duration::from_millis(50));
        fs::write(folder.join("installations-2.log"), "new\n").unwrap();

        let exported = export(logs.path(), Some("profile")).unwrap();

        assert_eq!(fs::read_to_string(exported).unwrap(), "old\nnew\n");
        assert!(export(logs.path(), Some("../launcher")).is_err());
    }

    #[test]
    fn removes_only_old_files() {
        let folder = tempfile::tempdir().unwrap();
        let (old, new) = (folder.path().join("a").join("old.log"), folder.path().join("new.log"));

        fs::create_dir_all(old.parent().unwrap()).unwrap();
        fs::write(&old, "").unwrap();
        fs::write(&new, "").unwrap();

        let week = Duration::from_secs(7 * 24 * 60 * 60);
        File::options().write(true).open(&old).unwrap().set_modified(SystemTime::now() - 2 * week).unwrap();

        remove_older(folder.path(), SystemTime::now() - week).unwrap();

        assert_eq!(read_folder(folder.path()), [new]);
    }
}
