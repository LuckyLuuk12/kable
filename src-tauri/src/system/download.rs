//! Downloads files with progress, verification and limited concurrency.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::Duration,
};

use futures::{stream, StreamExt, TryStreamExt};
use reqwest::{Response, StatusCode};
use sha1::{Digest, Sha1};
use sha2::{Sha256, Sha512};

use crate::{
    system::{activity, fs, net},
    Logger,
};

/// Pauses before trying a failed download again.
const RETRY_DELAYS: [Duration; 2] = [Duration::from_millis(300), Duration::from_millis(1500)];

/// Largest buffer reserved up front for a response of a given size.
const MAX_RESERVED_BYTES: u64 = 64 * 1024 * 1024;

/// A file that has to exist at `path`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileDownload {
    pub url: String,
    pub path: PathBuf,
    pub size: Option<u64>,
    pub sha1: Option<String>,
    pub sha256: Option<String>,
    pub sha512: Option<String>,
    /// Keep an existing file whatever its size, because users may modify it.
    pub keep_existing: bool,
}

impl FileDownload {
    fn name(&self) -> String {
        file_name(&self.path)
    }

    /// Whether a usable file is present.
    ///
    /// Only the size is compared when it is known: downloads are verified before
    /// they get their final name, and hashing everything dominates launch time.
    fn is_present(&self) -> bool {
        let Ok(metadata) = std::fs::metadata(&self.path) else {
            return false;
        };

        if !metadata.is_file() {
            return false;
        }

        if self.keep_existing {
            return true;
        }

        match self.size {
            Some(size) => metadata.len() == size,
            None if self.hashes().next().is_none() => true,
            None => std::fs::read(&self.path).is_ok_and(|bytes| self.verify(&bytes).is_ok()),
        }
    }

    /// The expected hashes with the functions that compute them.
    fn hashes(&self) -> impl Iterator<Item = (&str, fn(&[u8]) -> String)> {
        let sha1 = self.sha1.as_deref().map(|hash| (hash, hex_digest::<Sha1> as fn(&[u8]) -> String));
        let sha256 = self.sha256.as_deref().map(|hash| (hash, hex_digest::<Sha256> as fn(&[u8]) -> String));
        let sha512 = self.sha512.as_deref().map(|hash| (hash, hex_digest::<Sha512> as fn(&[u8]) -> String));

        [sha1, sha256, sha512].into_iter().flatten()
    }

    fn verify(&self, bytes: &[u8]) -> Result<(), String> {
        if let Some(size) = self.size {
            if bytes.len() as u64 != size {
                return Err(format!("{} has {} bytes, expected {size}", self.url, bytes.len()));
            }
        }

        for (expected, digest) in self.hashes() {
            let actual = digest(bytes);

            if !actual.eq_ignore_ascii_case(expected) {
                return Err(format!("{} has hash {actual}, expected {expected}", self.url));
            }
        }

        Ok(())
    }

    async fn run(&self) -> Result<(), String> {
        let bytes = self.bytes().await?;

        // Atomic: an interrupted download never leaves a partial file behind.
        fs::write(&self.path, &bytes, false).await?;

        Ok(())
    }

    /// Downloads and verifies the content without saving it, trying again when the connection or the server fails.
    pub async fn bytes(&self) -> Result<Vec<u8>, String> {
        let mut delays = RETRY_DELAYS.iter();

        loop {
            let failure = match self.fetch().await {
                Ok(bytes) => return Ok(bytes),
                Err(failure) => failure,
            };

            let Some(delay) = delays.next().filter(|_| failure.is_temporary) else {
                return Err(failure.message);
            };

            Logger::debug_global(&format!("Trying again: {}", failure.message), None);
            tokio::time::sleep(*delay).await;
        }
    }

    async fn fetch(&self) -> Result<Vec<u8>, Failure> {
        let temporary = |message| Failure { message, is_temporary: true };

        let _permit = net::download_permit().await;
        let response = request(&self.url).await?;
        let bytes = read_body(response, &self.name(), self.size).await.map_err(temporary)?;

        // Mirrors occasionally serve a truncated or outdated file.
        self.verify(&bytes).map_err(temporary)?;

        Ok(bytes)
    }
}

/// Why a download failed, and whether trying again can help.
struct Failure {
    message: String,
    is_temporary: bool,
}

/// Downloads the files that are missing or have the wrong size.
///
/// Knowing all files before starting lets the progress cover them as a whole.
pub async fn ensure_files(files: Vec<FileDownload>) -> Result<(), String> {
    let missing = tokio::task::spawn_blocking(move || {
        // Different assets can have the same content and therefore the same path.
        let mut seen = HashSet::new();

        files.into_iter().filter(|file| seen.insert(file.path.clone()) && !file.is_present()).collect::<Vec<_>>()
    })
    .await
    .map_err(|error| format!("Checking existing files was interrupted: {error}"))?;

    if missing.is_empty() {
        return Ok(());
    }

    Logger::debug_global(&format!("Downloading {} missing files", missing.len()), None);

    activity::phase("Downloading files");
    activity::plan(missing.len(), missing.iter().filter_map(|file| file.size).sum());

    stream::iter(missing)
        .map(|file| async move { file.run().await })
        .buffer_unordered(net::max_downloads())
        .try_collect()
        .await
}

/// Requests data from an API and turns unsuccessful statuses into errors.
pub async fn get(url: &str) -> Result<Response, String> {
    net::pace_request().await;
    request(url).await.map_err(|failure| failure.message)
}

async fn request(url: &str) -> Result<Response, Failure> {
    net::http().get(url).send().await.and_then(Response::error_for_status).map_err(|error| Failure {
        message: format!("Failed to download {url}: {}", describe(&error)),
        // Asking again doesn't help when the server rejected the request itself.
        is_temporary: !error.is_builder()
            && error.status().is_none_or(|status| {
                !status.is_client_error() || status == StatusCode::REQUEST_TIMEOUT || status == StatusCode::TOO_MANY_REQUESTS
            }),
    })
}

/// Reads a response into memory while reporting progress to the current activity.
///
/// `planned_size` is the size this download has in the activity's plan.
pub async fn read_body(mut response: Response, name: &str, planned_size: Option<u64>) -> Result<Vec<u8>, String> {
    let size = planned_size.or_else(|| response.content_length());
    let transfer = activity::Transfer::start(name, planned_size, size);
    let mut bytes = Vec::with_capacity(size.unwrap_or(0).min(MAX_RESERVED_BYTES) as usize);

    while let Some(chunk) = response.chunk().await.map_err(|error| format!("Failed to download {name}: {}", describe(&error)))? {
        bytes.extend_from_slice(&chunk);
        transfer.advance(chunk.len());
        net::pace_download(chunk.len()).await;
    }

    transfer.finish();

    Ok(bytes)
}

/// The last component of a path, for display.
pub fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// Includes the cause, because reqwest's own message only says "error sending request".
fn describe(error: &reqwest::Error) -> String {
    let mut message = error.to_string();
    let mut source = std::error::Error::source(error);

    while let Some(cause) = source {
        message.push_str(&format!(": {cause}"));
        source = cause.source();
    }

    message
}

fn hex_digest<D: Digest>(bytes: &[u8]) -> String {
    hex::encode(D::digest(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    /// Serves `hello` with a 200 status for every request, a 404 for `/missing`, or a 503 for the first request of `/busy`.
    async fn serve() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a local port is free");
        let address = listener.local_addr().expect("the listener is bound");

        tokio::spawn(async move {
            let mut was_busy = false;

            while let Ok((mut socket, _)) = listener.accept().await {
                let mut request = [0; 1024];
                let read = socket.read(&mut request).await.unwrap_or(0);
                let status = if request[..read].starts_with(b"GET /missing") {
                    "404 Not Found"
                } else if request[..read].starts_with(b"GET /busy") && !std::mem::replace(&mut was_busy, true) {
                    "503 Service Unavailable"
                } else {
                    "200 OK"
                };
                let response = format!("HTTP/1.1 {status}\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello");
                let _ = socket.write_all(response.as_bytes()).await;
            }
        });

        format!("http://{address}")
    }

    fn download(url: String, path: PathBuf) -> FileDownload {
        FileDownload { url, path, size: Some(5), sha1: Some(hex_digest::<Sha1>(b"hello")), ..Default::default() }
    }

    #[tokio::test]
    async fn missing_and_damaged_files_are_downloaded() {
        let server = serve().await;
        let folder = std::env::temp_dir().join(format!("kable-download-{}", uuid::Uuid::new_v4()));
        let (new, damaged, custom) = (folder.join("new"), folder.join("damaged"), folder.join("custom"));

        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(&damaged, "he").unwrap();
        std::fs::write(&custom, "modified").unwrap();

        let keep = FileDownload { keep_existing: true, ..download(format!("{server}/c"), custom.clone()) };
        ensure_files(vec![download(format!("{server}/a"), new.clone()), download(format!("{server}/b"), damaged.clone()), keep])
            .await
            .unwrap();

        assert_eq!(std::fs::read(&new).unwrap(), b"hello");
        assert_eq!(std::fs::read(&damaged).unwrap(), b"hello");
        assert_eq!(std::fs::read(&custom).unwrap(), b"modified");

        let _ = std::fs::remove_dir_all(folder);
    }

    #[tokio::test]
    async fn temporary_failures_are_retried() {
        let server = serve().await;
        let folder = tempfile::tempdir().expect("a temporary folder can be created");
        let path = folder.path().join("file");

        ensure_files(vec![download(format!("{server}/busy"), path.clone())]).await.unwrap();

        assert_eq!(std::fs::read(&path).unwrap(), b"hello");
    }

    #[tokio::test]
    async fn invalid_downloads_leave_no_file() {
        let server = serve().await;
        let folder = std::env::temp_dir().join(format!("kable-download-{}", uuid::Uuid::new_v4()));
        let path = folder.join("file");

        let wrong_hash = FileDownload { sha1: Some(hex_digest::<Sha1>(b"other")), ..download(format!("{server}/a"), path.clone()) };
        assert!(ensure_files(vec![wrong_hash]).await.unwrap_err().contains("expected"));

        let missing = download(format!("{server}/missing"), path.clone());
        assert!(ensure_files(vec![missing]).await.unwrap_err().contains("404"));

        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(folder);
    }
}
