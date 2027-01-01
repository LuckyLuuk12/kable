use crate::constants::{CACHE_DIR, KABLE_DIR_NAME, LAUNCHER_DIR, PROFILES_DIR_NAME, PROJECTS_DIR_NAME, RUNTIME_DIR_NAME};

use once_cell::sync::Lazy;
use std::{
    collections::HashMap,
    future::Future,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex, RwLock},
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::fs as async_fs;

type FsResult<T> = Result<T, String>;

// TODO: this is quite a hack, we should aim to make a `fsdb` module or crate that can do actual transactions and provide an API that takes a close to run to modify a file or smth...
static FILE_LOCKS: Lazy<Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>> = Lazy::new(|| Mutex::new(HashMap::new()));

fn get_file_lock(path: &Path) -> Arc<tokio::sync::Mutex<()>> {
    /// Unused locks are removed once there are more than this.
    const MAX_IDLE_LOCKS: usize = 1_000;

    let mut locks = FILE_LOCKS.lock().expect("filesystem lock registry poisoned");

    if locks.len() > MAX_IDLE_LOCKS {
        // Others can only get hold of a lock through this map, so one without other owners is not in use.
        locks.retain(|_, lock| Arc::strong_count(lock) > 1);
    }

    locks.entry(path.to_path_buf()).or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))).clone()
}

/// Windows: C:\Users\<User>\AppData\Roaming\.minecraft
/// MacOS: /Users/<User>/Library/Application Support/minecraft
/// Linux: /home/<User>/.minecraft
///
/// The user can choose another folder in the settings.
pub fn mc_dir() -> FsResult<PathBuf> {
    match GAME_DIRECTORY.read().expect("game directory lock poisoned").clone() {
        Some(folder) => Ok(folder),
        None => default_mc_dir(),
    }
}

/// The folder chosen in the settings.
static GAME_DIRECTORY: RwLock<Option<PathBuf>> = RwLock::new(None);

/// Applies the folder from the settings and returns whether it changed.
///
/// A folder that can't be used is ignored with a warning, for example when it's on a drive that isn't connected.
pub fn set_game_directory(folder: Option<&str>) -> bool {
    let folder = folder.map(str::trim).filter(|folder| !folder.is_empty()).map(PathBuf::from);
    let folder = folder.filter(|folder| {
        let is_usable = folder.is_absolute() && folder.is_dir();

        if !is_usable {
            crate::Logger::warn(&format!("Using the default game directory, because {} is not an existing folder", folder.display()), None);
        }

        is_usable
    });

    let mut current = GAME_DIRECTORY.write().expect("game directory lock poisoned");
    let is_changed = *current != folder;
    *current = folder;

    is_changed
}

/// Tests get an empty folder, so that they can never damage the real one.
#[cfg(test)]
fn default_mc_dir() -> FsResult<PathBuf> {
    Ok(std::env::temp_dir().join(format!("kable-tests-{}", std::process::id())).join(".minecraft"))
}

#[cfg(not(test))]
fn default_mc_dir() -> FsResult<PathBuf> {
    let home = dirs::home_dir().ok_or_else(|| "missing home dir".to_string())?;

    #[cfg(target_os = "windows")]
    return Ok(home.join("AppData").join("Roaming").join(".minecraft"));

    #[cfg(target_os = "macos")]
    return Ok(home.join("Library").join("Application Support").join("minecraft"));

    #[cfg(target_os = "linux")]
    return Ok(home.join(".minecraft"));
}

/// Kable directory is a subdirectory of the .minecraft directory, used for storing Kable-specific data.
///
/// Always the default one: the settings with the chosen game directory are in here too.
pub fn kable_dir() -> FsResult<PathBuf> {
    Ok(default_mc_dir()?.join(KABLE_DIR_NAME))
}

/// Launcher directory is a subdirectory of the Kable directory, used for storing launcher-specific data.
pub fn launcher_dir() -> FsResult<PathBuf> {
    Ok(kable_dir()?.join(LAUNCHER_DIR))
}

pub fn cache_dir() -> FsResult<PathBuf> {
    Ok(kable_dir()?.join(CACHE_DIR))
}

/// Returns the <kable_dir>/<projects> directory in which shared "projects" are stored,
/// e.g. mods, resourcepacks, shaders, etc. that can be enabled/disabled per profile.
pub fn projects_dir() -> FsResult<PathBuf> {
    Ok(kable_dir()?.join(PROJECTS_DIR_NAME))
}

/// Returns the <kable_dir>/<runtime> directory in which runtime data is stored.
pub fn runtime_dir(profile_id: &str) -> FsResult<PathBuf> {
    Ok(kable_dir()?.join(RUNTIME_DIR_NAME).join(validate_name(profile_id)?))
}

/// Checks that a name from outside stays a single file or folder name, and returns it without surrounding spaces.
pub fn validate_name(name: &str) -> FsResult<&str> {
    let trimmed = name.trim();

    if trimmed.is_empty() || trimmed == "." || trimmed == ".." || trimmed.contains(['/', '\\', ':', '\0']) {
        return Err(format!("Invalid name: {name:?}"));
    }

    Ok(trimmed)
}

/// Validate a portable relative path from a manifest or archive.
///
/// Both slash styles are checked explicitly so that a path cannot become
/// traversal when moved between Unix and Windows.
pub fn validate_relative_path(path: &str) -> Result<PathBuf, String> {
    if path.is_empty() {
        return Err("Path cannot be empty".to_string());
    }

    if path.starts_with('/') || path.starts_with('\\') || path.contains('\\') || path.contains(':') || path.contains('\0') {
        return Err(format!("Path is absolute or contains unsafe characters: {path:?}"));
    }

    let mut result = PathBuf::new();

    for component in Path::new(path).components() {
        match component {
            Component::Normal(part) => result.push(part),
            _ => return Err(format!("Path is not a safe relative path: {path:?}")),
        }
    }

    if result.as_os_str().is_empty() {
        return Err(format!("Path cannot be empty: {path:?}"));
    }

    Ok(result)
}

/// Creates missing directories one by one, without following existing symlinks.
pub fn ensure_directory_without_symlinks(path: &Path) -> Result<(), String> {
    let mut current = PathBuf::new();

    for component in path.components() {
        current.push(component.as_os_str());

        match std::fs::symlink_metadata(&current) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(format!("Refusing to write through symbolic link: {}", current.display()));
                }

                if !metadata.is_dir() {
                    return Err(format!("Expected a directory: {}", current.display()));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                match std::fs::create_dir(&current) {
                    Ok(()) => {}
                    // Created by another task in the meantime.
                    Err(create_error) if create_error.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(create_error) => return Err(format!("Failed to create directory {}: {create_error}", current.display())),
                }
            }
            Err(error) => {
                return Err(format!("Failed to inspect directory {}: {error}", current.display()));
            }
        }
    }

    Ok(())
}

/// Rejects a symlink or directory where a file will be written. Existing files may be replaced.
pub fn ensure_target_is_not_symlink(path: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => Err(format!("Refusing to overwrite symbolic link: {}", path.display())),
        Ok(metadata) if metadata.is_dir() => Err(format!("File target conflicts with directory: {}", path.display())),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Failed to inspect file target {}: {error}", path.display())),
    }
}

/// Compares paths like the file system does, without reading it.
pub fn same_path(left: &Path, right: &Path) -> bool {
    path_key(left) == path_key(right)
}

/// Returns a text that is equal for equal paths, which ignore case on Windows.
pub fn path_key(path: &Path) -> String {
    let normalized = normalize_path(path);
    let value = normalized.to_string_lossy().to_string();

    #[cfg(windows)]
    {
        value.to_lowercase()
    }

    #[cfg(not(windows))]
    {
        value
    }
}

/// Resolves `.` and `..` without reading the file system.
pub fn normalize_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();

    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }

    normalized
}

/// Returns the <kable_dir>/<profiles> directory in which profile-specific info is stored
/// like a config folder, options.txt, and other things that are usually in the .minecraft folder.
pub fn profiles_dir() -> FsResult<PathBuf> {
    Ok(kable_dir()?.join(PROFILES_DIR_NAME))
}

/// Resolve a path to an absolute path, relative to the kable_dir if not already absolute.
fn resolve(path: impl AsRef<Path>) -> FsResult<PathBuf> {
    let p = path.as_ref();

    if p.is_absolute() {
        Ok(p.to_path_buf())
    } else {
        Ok(kable_dir()?.join(p))
    }
}

/// Execute an asynchronous operation while holding the lock associated with a file path.
///
/// This is intended for read-modify-write operations:
///
/// ```ignore
/// fs::with_file_lock("kable_profiles.json", || async {
///     let data = fs::read_str("kable_profiles.json").await?;
///
///     // modify data...
///
///     fs::write_str("kable_profiles.json", &data, false).await?;
///
///     Ok(())
/// }).await?;
/// ```
///
/// The lock is held for the entire lifetime of the future returned by `operation`.
/// Therefore, concurrent operations using the same path are serialized.
pub async fn with_file_lock<F, Fut, T>(path: impl AsRef<Path>, operation: F) -> FsResult<T>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = FsResult<T>>,
{
    let p = resolve(path)?;
    let lock = get_file_lock(&p);

    let _guard = lock.lock().await;

    operation().await
}

pub async fn exists(path: impl AsRef<Path>) -> FsResult<bool> {
    let p = resolve(path)?;

    match async_fs::metadata(&p).await {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}

pub async fn is_file(path: impl AsRef<Path>) -> FsResult<bool> {
    let p = resolve(path)?;

    match async_fs::metadata(&p).await {
        Ok(md) => Ok(md.is_file()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}

pub async fn is_dir(path: impl AsRef<Path>) -> FsResult<bool> {
    let p = resolve(path)?;

    match async_fs::metadata(&p).await {
        Ok(md) => Ok(md.is_dir()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}

pub async fn create_dir(path: impl AsRef<Path>) -> FsResult<PathBuf> {
    let p = resolve(path)?;

    if is_dir(&p).await? {
        return Ok(p);
    }

    async_fs::create_dir_all(&p).await.map_err(|e| format!("create_dir failed {}: {}", p.display(), e))?;

    Ok(p)
}

pub async fn read_dir(path: impl AsRef<Path>) -> FsResult<Vec<PathBuf>> {
    let p = resolve(path)?;

    let mut entries = async_fs::read_dir(&p).await.map_err(|e| format!("read_dir failed {}: {}", p.display(), e))?;

    let mut out = Vec::new();

    while let Some(entry) = entries.next_entry().await.map_err(|e| format!("read_dir entry error {}: {}", p.display(), e))? {
        out.push(entry.path());
    }

    Ok(out)
}

pub async fn read(path: impl AsRef<Path>) -> FsResult<Vec<u8>> {
    let p = resolve(path)?;

    async_fs::read(&p).await.map_err(|e| format!("read failed {}: {}", p.display(), e))
}

pub async fn read_str(path: impl AsRef<Path>) -> FsResult<String> {
    let p = resolve(path)?;

    async_fs::read_to_string(&p).await.map_err(|e| format!("read_str failed {}: {}", p.display(), e))
}

async fn ensure_parent(path: &Path) -> FsResult<PathBuf> {
    let parent = path.parent().ok_or_else(|| format!("no parent: {}", path.display()))?;

    async_fs::create_dir_all(parent).await.map_err(|e| format!("mkdir failed {}: {}", parent.display(), e))?;

    Ok(parent.to_path_buf())
}

pub fn write_startup_error(error: &str) -> Result<(), String> {
    use std::io::Write;
    let directory = launcher_dir()?;
    std::fs::create_dir_all(&directory).map_err(|e| format!("Failed to create launcher directory: {e}"))?;

    let path = directory.join("error.txt");
    let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();

    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| format!("Failed to open startup error log: {e}"))?;

    writeln!(file, "\n[{timestamp}] Kable startup error")
        .and_then(|_| writeln!(file, "{error}"))
        .map_err(|e| format!("Failed to write startup error log: {e}"))?;

    Ok(())
}

/// Writes next to the target first, so that the target always has either the old or the new content.
async fn write_atomic(path: &Path, data: &[u8]) -> FsResult<PathBuf> {
    ensure_parent(path).await?;

    replace_file(path, &path.with_file_name(format!(".{}.tmp", uuid::Uuid::new_v4())), data).await
}

/// Like [`write_atomic`], but keeps the temporary file in a separate folder, where nothing mistakes it for content.
async fn write_staged(path: &Path, data: &[u8]) -> FsResult<PathBuf> {
    let parent = ensure_parent(path).await?;

    let tmp_dir = parent.join(".kable_tmp");

    async_fs::create_dir_all(&tmp_dir).await.map_err(|e| format!("tmp dir failed {}: {}", tmp_dir.display(), e))?;

    replace_file(path, &tmp_dir.join(format!("{}.tmp", uuid::Uuid::new_v4())), data).await
}

async fn replace_file(path: &Path, tmp: &Path, data: &[u8]) -> FsResult<PathBuf> {
    let result = match async_fs::write(tmp, data).await {
        Ok(()) => async_fs::rename(tmp, path).await.map_err(|e| format!("rename failed {}: {}", path.display(), e)),
        Err(e) => Err(format!("tmp write failed {}: {}", tmp.display(), e)),
    };

    if let Err(error) = result {
        let _ = async_fs::remove_file(tmp).await;
        return Err(error);
    }

    Ok(path.to_path_buf())
}

pub async fn write(path: impl AsRef<Path>, data: &[u8], staged: bool) -> FsResult<PathBuf> {
    let p = resolve(path)?;

    if staged {
        write_staged(&p, data).await
    } else {
        write_atomic(&p, data).await
    }
}

pub async fn write_str(path: impl AsRef<Path>, data: &str, staged: bool) -> FsResult<PathBuf> {
    write(path, data.as_bytes(), staged).await
}

pub async fn create_file(path: impl AsRef<Path>) -> FsResult<PathBuf> {
    let p = resolve(path)?;

    ensure_parent(&p).await?;

    async_fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&p)
        .await
        .map_err(|e| format!("create file failed {}: {}", p.display(), e))?;

    Ok(p)
}

pub async fn remove_file(path: impl AsRef<Path>) -> FsResult<()> {
    let p = resolve(path)?;

    async_fs::remove_file(&p).await.map_err(|e| format!("remove_file failed {}: {}", p.display(), e))?;

    Ok(())
}

pub async fn remove_dir(path: impl AsRef<Path>) -> FsResult<()> {
    let p = resolve(path)?;

    async_fs::remove_dir(&p).await.map_err(|e| format!("remove_dir failed {}: {}", p.display(), e))?;

    Ok(())
}

pub async fn remove_dir_all(path: impl AsRef<Path>) -> FsResult<()> {
    let p = resolve(path)?;

    async_fs::remove_dir_all(&p).await.map_err(|e| format!("remove_dir_all failed {}: {}", p.display(), e))?;

    Ok(())
}

pub async fn copy(src: impl AsRef<Path>, dst: impl AsRef<Path>) -> FsResult<u64> {
    let s = resolve(src)?;
    let d = resolve(dst)?;

    async_fs::copy(&s, &d).await.map_err(|e| format!("copy {} -> {} failed: {}", s.display(), d.display(), e))
}

pub async fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> FsResult<()> {
    let f = resolve(from)?;
    let t = resolve(to)?;

    async_fs::rename(&f, &t).await.map_err(|e| format!("rename failed {} -> {}: {}", f.display(), t.display(), e))?;

    Ok(())
}

pub fn tmp_dir(instance: &str, pack: &str) -> FsResult<PathBuf> {
    Ok(kable_dir()?.join("tmp").join(instance).join(pack))
}

/// Opens a file or folder with its default program.
pub fn open_path(path: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;

    crate::app_handle()?.opener().open_path(&path, None::<&str>).map_err(|error| format!("Failed to open {path}: {error}"))
}

pub fn open_dir(dir: PathBuf) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer").arg(&dir).spawn().map_err(|e| format!("Failed to open directory: {}", e))?;
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(&dir).spawn().map_err(|e| format!("Failed to open directory: {}", e))?;
    }

    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open").arg(&dir).spawn().map_err(|e| format!("Failed to open directory: {}", e))?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_paths_stay_in_their_folder() {
        for name in ["", " ", ".", "..", "a/b", "a\\b", "C:", "nul\0"] {
            assert!(validate_name(name).is_err(), "{name:?}");
        }

        for path in ["", "/a", "../a", "a/../../b", "a\\b", "C:/a"] {
            assert!(validate_relative_path(path).is_err(), "{path:?}");
        }

        assert_eq!(validate_name(" My pack "), Ok("My pack"));
        assert_eq!(validate_relative_path("music/menu.mp3"), Ok(Path::new("music").join("menu.mp3")));
    }
}
