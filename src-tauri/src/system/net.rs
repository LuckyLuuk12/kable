//! The shared HTTP client and the OAuth adapter.

use std::{sync::LazyLock, time::Duration};

use oauth2::http::{Error as HttpError, Response as RawResponse};
use oauth2::{HttpRequest, HttpResponse};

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
