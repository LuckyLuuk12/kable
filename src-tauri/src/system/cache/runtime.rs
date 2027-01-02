use std::collections::HashMap;
use std::future::Future;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use chrono::Utc;
use moka::future::Cache;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;

use super::config::cache_root;
use super::entry::CacheEntry;
use super::hashing::hash_args;

use crate::{
    system::fs::{read, write},
    Logger,
};

/// Maximum total weight of serialized entries retained in memory.
const MEMORY_CACHE_MAX_BYTES: u64 = 256 * 1024 * 1024; // 256 MB

/// Maximum size of a single entry retained in memory.
const MEMORY_CACHE_MAX_ENTRY_BYTES: usize = 32 * 1024 * 1024; // 32 MB

/// Maximum size of a persistent cache entry, for reading and writing.
const PERSISTENT_CACHE_MAX_ENTRY_BYTES: usize = 64 * 1024 * 1024; // 64 MB

/// Maximum time an unused entry remains in the memory cache.
const MEMORY_CACHE_IDLE_SECS: u64 = 600; // 10 minutes

/// Process-wide L1 cache containing serialized CacheEntry values.
static MEMORY_CACHE: OnceLock<Cache<String, Vec<u8>>> = OnceLock::new();

/// Coordinates cache operations with invalidation and cache inspection.
static CACHE_OPERATION_LOCK: OnceLock<RwLock<()>> = OnceLock::new();

/// Keys being computed right now, with whether they were invalidated meanwhile.
///
/// Computing happens without the operation lock: cached functions call other
/// cached functions, and waiting for a lock that an invalidation is queued for
/// would deadlock.
static COMPUTING: Mutex<Option<HashMap<String, bool>>> = Mutex::new(None);

/// Marks a key as being computed until dropped.
struct Computing {
    key: String,
}

impl Computing {
    /// The caller must hold the entry lock, so each key is computed once at a time.
    fn start(key: &str) -> Self {
        computing(|keys| keys.insert(key.to_string(), false));
        Self { key: key.to_string() }
    }

    /// Whether the entry was invalidated after computing started.
    fn is_stale(&self) -> bool {
        computing(|keys| keys.get(&self.key).copied().unwrap_or(true))
    }
}

impl Drop for Computing {
    fn drop(&mut self) {
        computing(|keys| keys.remove(&self.key));
    }
}

fn computing<T>(access: impl FnOnce(&mut HashMap<String, bool>) -> T) -> T {
    access(COMPUTING.lock().expect("cache lock poisoned").get_or_insert_with(HashMap::new))
}

/// Prevents running computations of matching keys from storing outdated results.
///
/// The caller must hold the operation write lock.
fn mark_stale(matches: impl Fn(&str) -> bool) {
    computing(|keys| {
        for (key, stale) in keys.iter_mut() {
            *stale |= matches(key);
        }
    });
}

fn memory_cache() -> &'static Cache<String, Vec<u8>> {
    MEMORY_CACHE.get_or_init(|| {
        Cache::builder()
            .max_capacity(MEMORY_CACHE_MAX_BYTES)
            .weigher(|_key: &String, value: &Vec<u8>| value.len().min(u32::MAX as usize) as u32)
            .time_to_idle(Duration::from_secs(MEMORY_CACHE_IDLE_SECS))
            .build()
    })
}

fn operation_lock() -> &'static RwLock<()> {
    CACHE_OPERATION_LOCK.get_or_init(|| RwLock::new(()))
}

/// Returns the stable identity used by the memory cache.
fn cache_key(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Rejects absolute paths and parent-directory traversal in namespaces.
fn validate_namespace(parent: &str) -> Result<(), String> {
    let path = Path::new(parent);

    if parent.trim().is_empty()
        || path.components().any(|component| matches!(component, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
    {
        return Err(format!("Invalid cache namespace: {parent}"));
    }

    Ok(())
}

/// Logs cache failures without making logging failures part of cache behavior.
fn log_cache_warning(message: &str) {
    Logger::warn_global(message, None);
}

/// Logs cache diagnostics.
fn log_cache_debug(message: &str) {
    Logger::debug_global(message, None);
}

/// Inserts a serialized entry into the in-memory cache when it fits the budget.
async fn insert_memory_cache(key: String, raw: Vec<u8>) {
    if raw.len() > MEMORY_CACHE_MAX_ENTRY_BYTES {
        log_cache_debug(&format!("Skipping memory cache insertion because the entry is too large ({} bytes)", raw.len()));
        return;
    }

    memory_cache().insert(key, raw).await;
}

enum Decoded<T> {
    Valid(T),
    /// Past its time-to-live, which is still better than nothing when offline.
    Expired(T),
    /// Written by another version of Kable.
    Outdated,
}

/// Decodes and validates a serialized cache entry.
///
/// Invalid or trailing data is an error.
fn decode_entry<T: DeserializeOwned>(raw: &[u8]) -> Result<Decoded<T>, String> {
    if raw.len() > PERSISTENT_CACHE_MAX_ENTRY_BYTES {
        return Err(format!("Cache entry exceeds the maximum supported size of {} bytes", PERSISTENT_CACHE_MAX_ENTRY_BYTES));
    }

    let config = bincode::config::standard().with_limit::<PERSISTENT_CACHE_MAX_ENTRY_BYTES>();

    let (entry, consumed): (CacheEntry<T>, usize) =
        bincode::serde::decode_from_slice(raw, config).map_err(|e| format!("Failed to decode cache entry: {e}"))?;

    if consumed != raw.len() {
        return Err(format!("Cache entry contains {} trailing bytes", raw.len() - consumed));
    }

    if !entry.is_current_format() {
        return Ok(Decoded::Outdated);
    }

    if entry.is_expired(Utc::now().timestamp().max(0) as u64) {
        return Ok(Decoded::Expired(entry.value));
    }

    Ok(Decoded::Valid(entry.value))
}

/// Persistent cache entry metadata suitable for frontend consumption.
///
/// Paths are relative to the configured cache root.
#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
pub struct CacheEntryInfo {
    /// Relative path, for example `projects/abc123.bin`.
    pub path: PathBuf,

    /// Namespace directory relative to the cache root.
    pub namespace: String,

    /// Persistent file size in bytes.
    pub size_bytes: f64,
}

/// Reads a persistent cache file, rejecting oversized files before loading them.
async fn read_cache_file(path: &Path) -> Result<Vec<u8>, String> {
    let metadata = tokio::fs::metadata(path).await.map_err(|e| format!("Failed to inspect cache file {}: {e}", path.display()))?;

    if !metadata.is_file() {
        return Err(format!("Cache entry is not a regular file: {}", path.display()));
    }

    if metadata.len() > PERSISTENT_CACHE_MAX_ENTRY_BYTES as u64 {
        return Err(format!("Cache file {} exceeds the maximum supported size ({} bytes)", path.display(), metadata.len()));
    }

    let raw = read(path).await.map_err(|e| format!("Failed to read cache file {}: {e}", path.display()))?;

    if raw.len() > PERSISTENT_CACHE_MAX_ENTRY_BYTES {
        return Err(format!("Cache file {} exceeds the maximum supported size after reading", path.display()));
    }

    Ok(raw)
}

/// Removes a persistent file, treating an already-missing file as success.
async fn remove_file_if_exists(path: &Path) -> Result<(), String> {
    match tokio::fs::remove_file(path).await {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("Failed to remove cache file {}: {error}", path.display())),
    }
}

/// Best-effort removal of an unusable entry.
async fn discard_cache_file(path: &Path) {
    if let Err(error) = remove_file_if_exists(path).await {
        log_cache_warning(&format!("Could not remove unusable cache entry {}: {error}", path.display()));
    }
}

/// Best-effort persistence. A successful computation remains successful if
/// encoding or disk persistence fails.
async fn persist_cache_entry<T: Serialize>(path: &Path, result: &T, ttl_secs: Option<u64>) -> Option<Vec<u8>> {
    let entry = CacheEntry::new(result, ttl_secs, Utc::now().timestamp().max(0) as u64);

    let config = bincode::config::standard().with_limit::<PERSISTENT_CACHE_MAX_ENTRY_BYTES>();

    let bytes = match bincode::serde::encode_to_vec(&entry, config) {
        Ok(bytes) => bytes,
        Err(error) => {
            log_cache_warning(&format!("Failed to encode cache entry {}: {error}", path.display()));
            return None;
        }
    };

    if bytes.len() > PERSISTENT_CACHE_MAX_ENTRY_BYTES {
        log_cache_warning(&format!("Skipping persistence for oversized cache entry {} ({} bytes)", path.display(), bytes.len()));
        return None;
    }

    if let Err(error) = write(path, &bytes, false).await {
        log_cache_warning(&format!("Failed to persist cache entry {}: {error}", path.display()));
        return None;
    }

    Some(bytes)
}

/// Public API for getting or computing cached values.
///
/// Lookup order:
/// 1. In-memory cache.
/// 2. Persistent cache file.
/// 3. Compute the value.
///
/// Cache storage is best-effort: cache failures do not turn a successful
/// computation into an error. Errors from the computation itself are returned,
/// unless `offline_fallback` is set and there is an expired result.
pub async fn get_or_compute<T, F, Fut>(
    root: PathBuf,
    parent: &str,
    args: impl Serialize,
    ttl_secs: Option<u64>,
    offline_fallback: bool,
    compute: F,
) -> Result<T, String>
where
    T: Serialize + DeserializeOwned,
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<T, String>>,
{
    validate_namespace(parent)?;

    let hash = hash_args(&args);
    let path = root.join(parent).join(format!("{hash}.bin"));
    let path_str = path.to_string_lossy().into_owned();
    let memory_key = cache_key(&path);

    let lock = super::locks::get_lock(&memory_key);
    let _entry_guard = lock.lock().await;

    let operation_guard = operation_lock().read().await;

    // L1: in-memory cache.
    if let Some(raw) = memory_cache().get(&memory_key).await {
        match decode_entry::<T>(&raw) {
            Ok(Decoded::Valid(value)) => {
                return Ok(value);
            }
            // The file has the same content, and is looked at next.
            Ok(Decoded::Expired(_) | Decoded::Outdated) => {
                log_cache_debug(&format!("Invalidating expired or outdated memory cache entry: {path_str}"));
                memory_cache().invalidate(&memory_key).await;
            }
            Err(error) => {
                log_cache_warning(&format!("Invalid memory cache entry for {path_str}; discarding and rebuilding: {error}"));
                memory_cache().invalidate(&memory_key).await;
            }
        }
    }

    let mut expired = None;

    // L2: persistent cache. Any lookup or cleanup failure is treated as a miss.
    match read_cache_file(&path).await {
        Ok(raw) => match decode_entry::<T>(&raw) {
            Ok(Decoded::Valid(value)) => {
                insert_memory_cache(memory_key, raw).await;
                return Ok(value);
            }
            // The file stays until it's replaced, so that it also helps at the next start.
            Ok(Decoded::Expired(value)) if offline_fallback => expired = Some(value),
            Ok(Decoded::Expired(_) | Decoded::Outdated) => {
                log_cache_debug(&format!("Persistent cache entry is expired or outdated: {path_str}"));
                discard_cache_file(&path).await;
            }
            Err(error) => {
                log_cache_warning(&format!("Invalid persistent cache entry for {path_str}; rebuilding: {error}"));
                discard_cache_file(&path).await;
            }
        },
        Err(_error) => {
            // Missing files need no cleanup. For other errors, removal is
            // best-effort because the computation can proceed without the cache.
            if tokio::fs::metadata(&path).await.is_ok() {
                discard_cache_file(&path).await;
            }
        }
    }

    // Cache miss or unusable entry: compute the value, without blocking
    // invalidations or other cache reads.
    let computing = Computing::start(&memory_key);
    drop(operation_guard);

    let result = match (compute().await, expired) {
        (Ok(result), _) => result,
        (Err(error), Some(value)) if !computing.is_stale() => {
            log_cache_warning(&format!("Using an expired result of {parent}, because getting a new one failed: {error}"));
            return Ok(value);
        }
        (Err(error), _) => return Err(error),
    };

    let _operation_guard = operation_lock().read().await;

    if computing.is_stale() {
        return Ok(result);
    }

    // Persistence is optional. Return the computed value even if the cache
    // directory is unavailable, the entry is too large, or writing fails.
    if let Some(bytes) = persist_cache_entry(&path, &result, ttl_secs).await {
        insert_memory_cache(memory_key, bytes).await;
    }

    Ok(result)
}

/// Macro-facing wrapper. The generated-code API remains unchanged.
///
/// If the cache root cannot be resolved, execute the computation without caching.
#[doc(hidden)]
pub async fn __macro_get_or_compute<T, F, Fut>(
    parent: &str,
    args: impl Serialize,
    ttl_secs: Option<u64>,
    offline_fallback: bool,
    compute: F,
) -> Result<T, String>
where
    T: Serialize + DeserializeOwned,
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<T, String>>,
{
    let root = match cache_root() {
        Ok(root) => root.to_path_buf(),
        Err(error) => {
            log_cache_warning(&format!("Could not resolve cache root; computing without cache: {error}"));
            return compute().await;
        }
    };

    get_or_compute(root, parent, args, ttl_secs, offline_fallback, compute).await
}

/// A cached value that was read without computing it when missing.
#[derive(Debug, Clone)]
pub struct StoredEntry<T> {
    pub value: T,
    pub is_expired: bool,
}

/// Where an entry of [`read_entry`] and [`store_entry`] is. The name keeps entries of different types apart.
fn entry_path(parent: &str, name: &str, args: &impl Serialize) -> Result<PathBuf, String> {
    validate_namespace(parent)?;

    let root = cache_root().map_err(|e| format!("Failed to get cache root: {e}"))?;

    Ok(root.join(parent).join(format!("{}.bin", hash_args(&(name, args)))))
}

/// Reads an entry of [`store_entry`], even when it's expired.
///
/// Unlike [`get_or_compute`] this leaves missing entries to the caller, which can request them together.
pub async fn read_entry<T: DeserializeOwned>(parent: &str, name: &str, args: &impl Serialize) -> Option<StoredEntry<T>> {
    let path = entry_path(parent, name, args).inspect_err(|error| log_cache_warning(error)).ok()?;

    read_entry_at(&path).await
}

async fn read_entry_at<T: DeserializeOwned>(path: &Path) -> Option<StoredEntry<T>> {
    let memory_key = cache_key(path);
    let _operation_guard = operation_lock().read().await;

    let (raw, is_in_memory) = match memory_cache().get(&memory_key).await {
        Some(raw) => (raw, true),
        None => (read_cache_file(path).await.ok()?, false),
    };

    let entry = match decode_entry::<T>(&raw) {
        Ok(Decoded::Valid(value)) => StoredEntry { value, is_expired: false },
        Ok(Decoded::Expired(value)) => StoredEntry { value, is_expired: true },
        Ok(Decoded::Outdated) => return None,
        Err(error) => {
            log_cache_warning(&format!("Invalid cache entry {}: {error}", path.display()));
            return None;
        }
    };

    if !is_in_memory {
        insert_memory_cache(memory_key, raw).await;
    }

    Some(entry)
}

/// Saves a value for [`read_entry`]. Like all caching this is best-effort.
pub async fn store_entry<T: Serialize>(parent: &str, name: &str, args: &impl Serialize, value: &T, ttl_secs: Option<u64>) {
    match entry_path(parent, name, args) {
        Ok(path) => store_entry_at(&path, value, ttl_secs).await,
        Err(error) => log_cache_warning(&error),
    }
}

async fn store_entry_at<T: Serialize>(path: &Path, value: &T, ttl_secs: Option<u64>) {
    let _operation_guard = operation_lock().read().await;

    if let Some(bytes) = persist_cache_entry(path, value, ttl_secs).await {
        insert_memory_cache(cache_key(path), bytes).await;
    }
}

/// Invalidates a single cached entry.
pub async fn invalidate<T: Serialize>(parent: &str, fn_name: &str, args: &T) -> Result<(), String> {
    validate_namespace(parent)?;

    let _operation_guard = operation_lock().write().await;

    let root = cache_root().map_err(|e| format!("Failed to get cache root: {e}"))?;

    let key = hash_args(&(fn_name, args));
    let path = root.join(parent).join(format!("{key}.bin"));
    let memory_key = cache_key(&path);

    mark_stale(|key| key == memory_key);
    remove_file_if_exists(&path).await?;
    memory_cache().invalidate(&memory_key).await;

    Ok(())
}

/// Invalidates an entry for a function without arguments.
pub async fn invalidate_no_args(parent: &str, fn_name: &str) -> Result<(), String> {
    validate_namespace(parent)?;

    let _operation_guard = operation_lock().write().await;

    let root = cache_root().map_err(|e| format!("Failed to get cache root: {e}"))?;

    let key = hash_args(&(fn_name, ()));
    let path = root.join(parent).join(format!("{key}.bin"));
    let memory_key = cache_key(&path);

    mark_stale(|key| key == memory_key);
    remove_file_if_exists(&path).await?;
    memory_cache().invalidate(&memory_key).await;

    Ok(())
}

/// Invalidates every cached entry in a namespace.
pub async fn invalidate_group(parent: &str) -> Result<(), String> {
    validate_namespace(parent)?;

    let _operation_guard = operation_lock().write().await;

    let root = cache_root().map_err(|e| format!("Failed to get cache root: {e}"))?;
    let dir = root.join(parent);

    // Use a trailing separator to avoid invalidating similarly named namespaces.
    let mut prefix = cache_key(&dir);

    if !prefix.ends_with(std::path::MAIN_SEPARATOR) {
        prefix.push(std::path::MAIN_SEPARATOR);
    }

    mark_stale(|key| key.starts_with(&prefix));

    match tokio::fs::remove_dir_all(&dir).await {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!("Failed to remove cache namespace {}: {error}", dir.display()));
        }
    }

    let keys: Vec<String> = memory_cache().iter().filter_map(|(key, _value)| key.starts_with(&prefix).then(|| key.to_string())).collect();

    for key in keys {
        memory_cache().invalidate(&key).await;
    }

    Ok(())
}

/// Invalidates every persistent cache entry and clears the memory cache.
pub async fn invalidate_all() -> Result<(), String> {
    let _operation_guard = operation_lock().write().await;

    mark_stale(|_| true);

    let root = cache_root().map_err(|e| format!("Failed to get cache root: {e}"))?;

    let mut entries = match tokio::fs::read_dir(&root).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            memory_cache().invalidate_all();
            return Ok(());
        }
        Err(error) => {
            return Err(format!("Failed to read cache root directory {}: {error}", root.display()));
        }
    };

    while let Some(entry) = entries.next_entry().await.map_err(|e| format!("Failed to enumerate cache root: {e}"))? {
        let path = entry.path();
        let file_type = entry.file_type().await.map_err(|e| format!("Failed to inspect {}: {e}", path.display()))?;

        if file_type.is_dir() {
            tokio::fs::remove_dir_all(&path).await.map_err(|e| format!("Failed to remove {}: {e}", path.display()))?;
        } else {
            remove_file_if_exists(&path).await?;
        }
    }

    memory_cache().invalidate_all();

    Ok(())
}

/// Clears only the in-memory cache.
///
/// Persistent `.bin` files are left untouched.
pub async fn invalidate_memory() {
    let _operation_guard = operation_lock().write().await;
    memory_cache().invalidate_all();
}

/// Lists persistent `.bin` cache entries.
///
/// The returned paths are relative to the configured cache root.
/// Entries are sorted by relative path.
pub async fn list_entries() -> Result<Vec<CacheEntryInfo>, String> {
    let _operation_guard = operation_lock().read().await;

    let root = cache_root().map_err(|e| format!("Failed to get cache root: {e}"))?.to_path_buf();

    let mut pending = vec![root.clone()];
    let mut result = Vec::new();

    while let Some(dir) = pending.pop() {
        let mut entries = match tokio::fs::read_dir(&dir).await {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(format!("Failed to read cache directory {}: {error}", dir.display()));
            }
        };

        while let Some(entry) =
            entries.next_entry().await.map_err(|e| format!("Failed to enumerate cache directory {}: {e}", dir.display()))?
        {
            let path = entry.path();

            let file_type = entry.file_type().await.map_err(|e| format!("Failed to inspect {}: {e}", path.display()))?;

            if file_type.is_dir() {
                pending.push(path);
                continue;
            }

            if !file_type.is_file() || path.extension().and_then(|ext| ext.to_str()) != Some("bin") {
                continue;
            }

            let metadata = entry.metadata().await.map_err(|e| format!("Failed to read metadata for {}: {e}", path.display()))?;

            let relative_path = path.strip_prefix(&root).map_err(|e| format!("Cache entry is outside the cache root: {e}"))?.to_path_buf();

            let namespace = relative_path.parent().unwrap_or_else(|| Path::new("")).to_string_lossy().into_owned();

            result.push(CacheEntryInfo { path: relative_path, namespace, size_bytes: metadata.len() as f64 });
        }
    }

    result.sort_by(|a, b| a.path.cmp(&b.path));

    Ok(result)
}

/// Invalidates a cache entry by its relative path.
pub async fn invalidate_entry(path: &str) -> Result<(), String> {
    let relative_path = Path::new(path);

    // Reject traversal and absolute paths explicitly.
    if relative_path.is_absolute()
        || relative_path
            .components()
            .any(|component| matches!(component, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
    {
        return Err(format!("Invalid cache entry path: {path}"));
    }

    let root = cache_root().map_err(|e| format!("Failed to get cache root: {e}"))?.to_path_buf();

    let full_path = root.join(relative_path);

    if !full_path.starts_with(&root) {
        return Err(format!("Invalid cache entry path: {path}"));
    }

    let memory_key = cache_key(&full_path);

    remove_file_if_exists(&full_path).await?;
    memory_cache().invalidate(&memory_key).await;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_root(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("kable-cache-{name}-{}", uuid::Uuid::new_v4()))
    }

    /// Stands in for an invalidation, which waits for the write lock.
    async fn invalidate_matching(part: &'static str) {
        let _guard = operation_lock().write().await;
        mark_stale(|key| key.contains(part));
    }

    #[tokio::test]
    async fn stored_entries_are_read_even_when_expired() {
        let root = test_root("stored");
        let (kept, expired) = (root.join("kept.bin"), root.join("expired.bin"));

        assert!(read_entry_at::<u32>(&kept).await.is_none());

        store_entry_at(&kept, &1_u32, None).await;

        let old = CacheEntry::new(2_u32, Some(1), 0);
        let bytes = bincode::serde::encode_to_vec(&old, bincode::config::standard()).expect("the entry can be encoded");
        tokio::fs::write(&expired, bytes).await.expect("the entry can be written");

        memory_cache().invalidate(&cache_key(&kept)).await;

        for source in ["disk", "memory"] {
            let kept = read_entry_at::<u32>(&kept).await.expect("the entry was stored");
            let expired = read_entry_at::<u32>(&expired).await.expect("expired entries are still returned");

            assert_eq!((kept.value, kept.is_expired), (1, false), "from {source}");
            assert_eq!((expired.value, expired.is_expired), (2, true), "from {source}");
        }

        tokio::fs::remove_dir_all(&root).await.expect("the test folder can be removed");
    }

    #[tokio::test]
    async fn nested_reads_survive_a_concurrent_invalidation() {
        let root = test_root("nested");
        let inner_root = root.clone();

        let outer = get_or_compute(root.clone(), "outer", 1, None, false, || async move {
            let invalidation = tokio::spawn(invalidate_matching("unrelated"));
            tokio::time::sleep(Duration::from_millis(50)).await;
            let value = get_or_compute(inner_root, "inner", 1, None, false, || async { Ok(7) }).await;
            invalidation.await.expect("invalidation panicked");
            value
        });

        let value = tokio::time::timeout(Duration::from_secs(5), outer).await.expect("the cache deadlocked");
        assert_eq!(value, Ok(7));
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn results_invalidated_while_computing_are_not_stored() {
        let root = test_root("stale");

        let first = get_or_compute(root.clone(), "stale-results", 1, None, false, || async {
            invalidate_matching("stale-results").await;
            Ok(1)
        })
        .await;
        let second = get_or_compute(root.clone(), "stale-results", 1, None, false, || async { Ok(2) }).await;
        let third = get_or_compute(root.clone(), "stale-results", 1, None, false, || async { Ok(3) }).await;

        assert_eq!((first, second, third), (Ok(1), Ok(2), Ok(2)));
        let _ = std::fs::remove_dir_all(root);
    }

    #[tokio::test]
    async fn expired_results_are_only_used_when_computing_fails() {
        let root = tempfile::tempdir().expect("a temporary folder can be created");
        let path = root.path().join("test").join(format!("{}.bin", hash_args(&"key")));
        let config = bincode::config::standard();
        let entry = bincode::serde::encode_to_vec(CacheEntry::new(1, Some(1), 0), config).expect("the entry can be encoded");
        let get = |offline_fallback, result: Result<i32, String>| {
            get_or_compute(root.path().to_path_buf(), "test", "key", Some(60), offline_fallback, || async { result })
        };

        write(&path, &entry, false).await.expect("the entry can be written");
        assert_eq!(get(true, Err("offline".to_string())).await, Ok(1));
        assert_eq!(get(true, Ok(2)).await, Ok(2));
        assert_eq!(get(true, Ok(3)).await, Ok(2));

        memory_cache().invalidate(&cache_key(&path)).await;
        write(&path, &entry, false).await.expect("the entry can be written");
        assert_eq!(get(false, Err("offline".to_string())).await, Err("offline".to_string()));
    }
}
