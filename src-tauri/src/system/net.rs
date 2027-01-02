//! The shared HTTP client, the user's network limits and the OAuth adapter.

use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, LazyLock, Mutex, RwLock,
    },
    time::Duration,
};

use api_types::settings::NetworkSettings;
use oauth2::http::{Error as HttpError, Response as RawResponse};
use oauth2::{HttpRequest, HttpResponse};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    time::Instant,
};

/// Simultaneous downloads until the settings are known.
const DEFAULT_DOWNLOADS: usize = 8;

/// The highest number of simultaneous downloads that the settings offer.
const MAX_DOWNLOADS: usize = 32;

/// Used for every request, so that connections are reused and none can hang forever.
///
/// There is no limit on the total time, because large downloads may take long
/// as long as data keeps arriving.
static HTTP: LazyLock<reqwest::Client> =
    LazyLock::new(|| client_builder().build().expect("the HTTP client configuration is static and valid"));

pub fn http() -> &'static reqwest::Client {
    &HTTP
}

/// A client builder with Kable's timeouts, for clients with special requirements.
pub fn client_builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder().connect_timeout(Duration::from_secs(15)).read_timeout(Duration::from_secs(30))
}

static DOWNLOADS: LazyLock<RwLock<(usize, Arc<Semaphore>)>> =
    LazyLock::new(|| RwLock::new((DEFAULT_DOWNLOADS, Arc::new(Semaphore::new(DEFAULT_DOWNLOADS)))));

static DOWNLOAD_BYTES: Pacer = Pacer::new();
static REQUESTS: Pacer = Pacer::new();

/// Uses the limits of the user from now on. Downloads that already run are not interrupted.
pub fn apply_settings(settings: &NetworkSettings) {
    let downloads = settings.max_download_threads.map_or(DEFAULT_DOWNLOADS, |threads| threads as usize).clamp(1, MAX_DOWNLOADS);
    let mut current = DOWNLOADS.write().expect("network limits lock poisoned");

    // A new semaphore only when needed, because the running downloads aren't counted by it.
    if current.0 != downloads {
        *current = (downloads, Arc::new(Semaphore::new(downloads)));
    }

    DOWNLOAD_BYTES.set_rate(settings.max_download_speed_kbps.map_or(0, |speed| u64::from(speed) * 1024));
    REQUESTS.set_rate(settings.max_requests_per_second.unwrap_or(0).into());
}

/// How many files may be downloaded at the same time.
pub fn max_downloads() -> usize {
    DOWNLOADS.read().expect("network limits lock poisoned").0
}

/// Waits until another file may be downloaded. Hold the result during the download.
pub async fn download_permit() -> OwnedSemaphorePermit {
    let semaphore = DOWNLOADS.read().expect("network limits lock poisoned").1.clone();

    semaphore.acquire_owned().await.expect("the download semaphore is never closed")
}

/// Waits as long as needed to keep the download speed below the limit.
pub async fn pace_download(bytes: usize) {
    DOWNLOAD_BYTES.wait(bytes as u64).await;
}

/// Waits as long as needed to keep the number of API requests per second below the limit.
pub async fn pace_request() {
    REQUESTS.wait(1).await;
}

/// Spreads something evenly over time.
struct Pacer {
    /// Zero means unlimited.
    per_second: AtomicU64,
    next: Mutex<Option<Instant>>,
}

impl Pacer {
    const fn new() -> Self {
        Self { per_second: AtomicU64::new(0), next: Mutex::new(None) }
    }

    fn set_rate(&self, per_second: u64) {
        // What is already planned at the old rate could otherwise take forever.
        if self.per_second.swap(per_second, Ordering::Relaxed) != per_second {
            *self.next.lock().expect("pacer lock poisoned") = None;
        }
    }

    async fn wait(&self, amount: u64) {
        let per_second = self.per_second.load(Ordering::Relaxed);

        if per_second == 0 {
            return;
        }

        let start = {
            let now = Instant::now();
            let mut next = self.next.lock().expect("pacer lock poisoned");
            let start = next.map_or(now, |next| next.max(now));

            *next = Some(start + Duration::from_secs_f64(amount as f64 / per_second as f64));

            start
        };

        tokio::time::sleep_until(start).await;
    }
}

/// Concrete error type for the OAuth HTTP adapter.
/// We need a sized, concrete error type so oauth2's generic bounds are satisfied.
#[derive(Debug)]
pub enum OAuthRequestError {
    Reqwest(reqwest::Error),
    Http(HttpError),
}

impl std::fmt::Display for OAuthRequestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OAuthRequestError::Reqwest(e) => write!(f, "reqwest error: {}", e),
            OAuthRequestError::Http(e) => write!(f, "http error: {}", e),
        }
    }
}

impl std::error::Error for OAuthRequestError {}

/// Small adapter that sends oauth2 HttpRequest using reqwest and returns oauth2 HttpResponse.
/// Returns a concrete error type so it satisfies oauth2's request_async expected bounds.
pub async fn async_http_client(request: HttpRequest) -> Result<HttpResponse, OAuthRequestError> {
    // Build reqwest request using the http::Request accessors
    let method = request.method().clone();
    let uri = request.uri().to_string();
    let mut req_builder = http().request(method, uri);

    // body() returns &Vec<u8>
    let body = request.body().clone();
    if !body.is_empty() {
        req_builder = req_builder.body(body);
    }

    for (name, value) in request.headers().iter() {
        req_builder = req_builder.header(name.as_str(), value.to_str().unwrap_or_default());
    }

    let resp = req_builder.send().await.map_err(OAuthRequestError::Reqwest)?;
    let status = resp.status().as_u16();
    let bytes = resp.bytes().await.map_err(OAuthRequestError::Reqwest)?;

    // Build an http::Response<Vec<u8>>
    let http_resp = RawResponse::builder().status(status).body(bytes.to_vec()).map_err(OAuthRequestError::Http)?;

    Ok(http_resp)
}

pub fn open_url(url: String) -> Result<(), String> {
    // #[cfg(target_os = "windows")]
    // {
    //     std::process::Command::new("cmd")
    //         .args(["/C", "start", "", &url])
    //         .spawn()
    //         .map_err(|e| format!("Failed to open URL on Windows: {}", e))?;
    // }

    // #[cfg(target_os = "macos")]
    // {
    //     std::process::Command::new("open").arg(&url).spawn().map_err(|e| format!("Failed to open URL on macOS: {}", e))?;
    // }

    // #[cfg(target_os = "linux")]
    // {
    //     std::process::Command::new("xdg-open").arg(&url).spawn().map_err(|e| format!("Failed to open URL on Linux: {}", e))?;
    // }

    // Ok(())
    use tauri_plugin_opener::OpenerExt;

    let parsed_url = url::Url::parse(&url).map_err(|e| format!("Invalid URL: {}", e))?;

    match parsed_url.scheme() {
        "http" | "https" | "mailto" | "tel" => {}
        scheme => {
            return Err(format!("Unsupported URL scheme: {}", scheme));
        }
    }

    crate::app_handle()?.opener().open_url(url, None::<&str>).map_err(|e| format!("Failed to open URL: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn pacer_spreads_requests() {
        let pacer = Pacer::new();
        let started = Instant::now();

        for _ in 0..100 {
            pacer.wait(1).await;
        }

        assert!(started.elapsed() < Duration::from_millis(50), "unlimited by default");

        pacer.set_rate(50);
        let started = Instant::now();

        futures::future::join_all((0..11).map(|_| pacer.wait(1))).await;

        // The first one starts right away, the others follow every 20 ms.
        assert!(started.elapsed() >= Duration::from_millis(195), "took {:?}", started.elapsed());
    }
}
