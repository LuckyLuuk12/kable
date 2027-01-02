/**
 * This file contains Microsoft Authentication backend logic using the minecraft-msa-auth crate.
 * @see https://github.com/minecraft-rs/minecraft-msa-auth/blob/826a6846d4e1109a7acfa1a989aa77533aa01fc9/examples/device_flow.rs
 * Here we handle the oauth / device code flow authentication with Microsoft/Xbox for getting Minecraft accounts, as well as token management and refreshing.
*/
use crate::constants::{
    DEFAULT_AZURE_CLIENT_ID, DEFAULT_AZURE_REDIRECT_URI, DEFAULT_OAUTH_PORT, DEVICE_CODE_URL, MSA_AUTHORIZE_URL, MSA_TOKEN_URL,
};
use crate::system::net::async_http_client;
use api_types::auth::{AccountProblem, DeviceCodeResponse, MicrosoftToken, MinecraftProfileResponse};
use api_types::Timestamp;
use chrono::{Duration, Utc};
use minecraft_msa_auth::MinecraftAuthorizationError;
use oauth2::{
    basic::{BasicClient, BasicErrorResponseType},
    AuthUrl, ClientId, DeviceAuthorizationUrl, DeviceCodeErrorResponse, DeviceCodeErrorResponseType, RequestTokenError, Scope,
    StandardDeviceAuthorizationResponse, TokenResponse, TokenUrl,
};
use once_cell::sync::Lazy;
use std::collections::HashMap;
use std::env::var;
use std::sync::{Arc, Mutex};
use tokio::sync::oneshot;

const MSA_SCOPE: &str = "XboxLive.signin offline_access";

/// ! Global state to store device authorization responses for polling
static DEVICE_AUTH_STORAGE: Lazy<Arc<Mutex<HashMap<String, StandardDeviceAuthorizationResponse>>>> =
    Lazy::new(|| Arc::new(Mutex::new(HashMap::new())));

/// Sign-ins that wait for the user. Dropping the sender stops waiting.
static WAITING: Mutex<Vec<(String, oneshot::Sender<()>)>> = Mutex::new(Vec::new());

/// Why a step of signing in or refreshing failed.
#[derive(Debug)]
pub struct AuthError {
    pub problem: AccountProblem,
    /// The server that caused it.
    pub host: Option<String>,
    message: String,
}

impl AuthError {
    pub fn new(problem: AccountProblem, message: impl Into<String>) -> Self {
        Self { problem, host: None, message: message.into() }
    }

    fn from_status(status: reqwest::StatusCode, host: Option<&str>, message: String) -> Self {
        let problem = match status.as_u16() {
            429 => AccountProblem::RateLimited,
            500.. => AccountProblem::ServersDown,
            _ => AccountProblem::Unknown,
        };

        Self { problem, host: host.map(str::to_string), message }
    }

    fn from_request(error: &reqwest::Error, message: String) -> Self {
        let host = error.url().and_then(|url| url.host_str());

        match error.status() {
            Some(status) => Self::from_status(status, host, message),
            // The answer was no valid JSON, or never arrived.
            None => Self { problem: AccountProblem::ServersDown, host: host.map(str::to_string), message },
        }
    }
}

impl std::fmt::Display for AuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for AuthError {}

impl From<AuthError> for String {
    fn from(error: AuthError) -> Self {
        error.message
    }
}

impl From<MinecraftAuthorizationError> for AuthError {
    fn from(error: MinecraftAuthorizationError) -> Self {
        let message = format!("Failed to exchange the Microsoft token for a Minecraft token: {error}");

        match error {
            MinecraftAuthorizationError::Reqwest(error) => Self::from_request(&error, message),
            MinecraftAuthorizationError::AddToFamily => Self::new(AccountProblem::ChildAccount, message),
            MinecraftAuthorizationError::NoXbox => Self::new(AccountProblem::NoXboxProfile, message),
            MinecraftAuthorizationError::MissingClaims => Self::new(AccountProblem::Unknown, message),
        }
    }
}

pub fn get_client_id() -> Result<String, String> {
    var("AZURE_CLIENT_ID")
        .or(var("CLIENT_ID"))
        .or(Ok(DEFAULT_AZURE_CLIENT_ID.to_string()))
        .map_err(|_: String| "AZURE_CLIENT_ID / CLIENT_ID not set and no fallback available".to_string())
}

pub fn get_redirect_uri() -> Result<String, String> {
    var("AZURE_REDIRECT_URI")
        .or(var("REDIRECT_URI"))
        .or(Ok(DEFAULT_AZURE_REDIRECT_URI.to_string()))
        .map_err(|_: String| "AZURE_REDIRECT_URI / REDIRECT_URI not set and no fallback available".to_string())
}

pub fn get_oauth_port() -> u16 {
    var("OAUTH_PORT").ok().and_then(|v| v.parse().ok()).unwrap_or(DEFAULT_OAUTH_PORT)
}

/**
 * Start the device code flow authentication process.
 * This function initiates the device code flow by requesting a device code from the Microsoft OAuth2 endpoint.
 * Returns A `DeviceCodeResponse` containing the device code, user code, verification URI, expiration time, and polling interval.
 */
pub async fn start_authentication() -> Result<DeviceCodeResponse, String> {
    // Load client ID from environment
    let client_id = get_client_id()?;
    let client = BasicClient::new(ClientId::new(client_id))
        .set_auth_uri(AuthUrl::new(MSA_AUTHORIZE_URL.to_string()).expect("the sign-in addresses are valid"))
        .set_token_uri(TokenUrl::new(MSA_TOKEN_URL.to_string()).expect("the sign-in addresses are valid"))
        .set_device_authorization_url(DeviceAuthorizationUrl::new(DEVICE_CODE_URL.to_string()).expect("the sign-in addresses are valid"));
    let details: StandardDeviceAuthorizationResponse = client
        .exchange_device_code()
        .add_scope(Scope::new(MSA_SCOPE.to_string()))
        .request_async(&async_http_client)
        .await
        .map_err(|error| format!("Could not reach Microsoft to sign in: {error}"))?;

    let response = DeviceCodeResponse {
        device_code: details.device_code().secret().to_string(),
        user_code: details.user_code().secret().to_string(),
        verification_uri: details.verification_uri().to_string(),
        expires_in: details.expires_in().as_secs() as u32,
        interval: details.interval().as_secs() as u32,
    };
    DEVICE_AUTH_STORAGE.lock().expect("device code lock poisoned").insert(response.device_code.clone(), details);

    Ok(response)
}

/// Waits until the user has signed in with the code, or until [`cancel_authentication`] is called.
///
/// # Errors
///
/// Fails if the user declines or cancels, if the code expires, or if Microsoft can't be reached.
pub async fn poll_authentication(device_code: String) -> Result<MicrosoftToken, String> {
    let (sender, cancelled) = oneshot::channel();
    WAITING.lock().expect("waiting sign-ins lock poisoned").push((device_code.clone(), sender));

    let result = tokio::select! {
        result = wait_for_token(&device_code) => result,
        _ = cancelled => Err("Signing in was cancelled".to_string()),
    };

    cancel_authentication(&device_code);

    result
}

/// Stops waiting for the user to sign in with the code. Without this, it would go on until the code expires.
pub fn cancel_authentication(device_code: &str) {
    DEVICE_AUTH_STORAGE.lock().expect("device code lock poisoned").remove(device_code);
    WAITING.lock().expect("waiting sign-ins lock poisoned").retain(|(code, _)| code != device_code);
}

fn describe_device_error<E: std::error::Error>(error: RequestTokenError<E, DeviceCodeErrorResponse>) -> String {
    let RequestTokenError::ServerResponse(response) = &error else {
        return format!("Could not reach Microsoft to sign in: {error}");
    };

    match response.error() {
        DeviceCodeErrorResponseType::ExpiredToken => "The code has expired, because signing in took too long.".to_string(),
        DeviceCodeErrorResponseType::AccessDenied => "Signing in was declined in the browser.".to_string(),
        // Microsoft has its own name for this.
        DeviceCodeErrorResponseType::Basic(BasicErrorResponseType::Extension(code)) if code == "authorization_declined" => {
            "Signing in was declined in the browser.".to_string()
        }
        _ => format!("Microsoft did not accept the sign-in: {error}"),
    }
}

async fn wait_for_token(device_code: &str) -> Result<MicrosoftToken, String> {
    // Retrieve the stored device authorization response
    let device_auth_response = DEVICE_AUTH_STORAGE.lock().expect("device code lock poisoned").remove(device_code);

    if let Some(details) = device_auth_response {
        let client_id = get_client_id()?;
        let token = BasicClient::new(ClientId::new(client_id))
            .set_auth_uri(AuthUrl::new(MSA_AUTHORIZE_URL.to_string()).expect("the sign-in addresses are valid"))
            .set_token_uri(TokenUrl::new(MSA_TOKEN_URL.to_string()).expect("the sign-in addresses are valid"))
            .set_device_authorization_url(
                DeviceAuthorizationUrl::new(DEVICE_CODE_URL.to_string()).expect("the sign-in addresses are valid"),
            )
            .exchange_device_access_token(&details)
            .request_async(&async_http_client, tokio::time::sleep, None)
            .await
            .map_err(describe_device_error)?;
        let expires_in_secs = token.expires_in().map_or(3600, |d| d.as_secs() as i64);
        let expires_at = Utc::now() + Duration::seconds(expires_in_secs);
        return Ok(MicrosoftToken {
            access_token: token.access_token().secret().to_string(),
            expires_at: Timestamp(expires_at),
            refresh_token: token.refresh_token().map(|rt| rt.secret().to_string()),
        });
    }
    Err("No device authorization found for the provided device code".to_string())
}

/// Refreshes the Microsoft access token using the provided refresh token, still needs to be stored securely if you want to use it!
pub async fn refresh_microsoft_token(refresh_token: String) -> Result<MicrosoftToken, AuthError> {
    let client_id = get_client_id().map_err(|error| AuthError::new(AccountProblem::Unknown, error))?;
    let client = BasicClient::new(ClientId::new(client_id))
        .set_auth_uri(AuthUrl::new(MSA_AUTHORIZE_URL.to_string()).expect("the sign-in addresses are valid"))
        .set_token_uri(TokenUrl::new(MSA_TOKEN_URL.to_string()).expect("the sign-in addresses are valid"));

    let token_result = client
        .exchange_refresh_token(&oauth2::RefreshToken::new(refresh_token))
        .add_scope(Scope::new(MSA_SCOPE.to_string()))
        .request_async(&async_http_client)
        .await
        .map_err(|error| {
            let problem = match &error {
                RequestTokenError::ServerResponse(response) => match response.error() {
                    // Expired, revoked, or the password was changed.
                    BasicErrorResponseType::InvalidGrant => AccountProblem::SignInAgain,
                    BasicErrorResponseType::Extension(code) if code == "interaction_required" => AccountProblem::SignInAgain,
                    BasicErrorResponseType::Extension(code) if code == "temporarily_unavailable" || code == "server_error" => {
                        AccountProblem::ServersDown
                    }
                    _ => AccountProblem::Unknown,
                },
                // No answer, or an error page instead of one.
                RequestTokenError::Request(_) | RequestTokenError::Parse(..) => AccountProblem::ServersDown,
                RequestTokenError::Other(_) => AccountProblem::Unknown,
            };
            let host = url::Url::parse(MSA_TOKEN_URL).ok().and_then(|url| url.host_str().map(str::to_string));

            AuthError { problem, host, message: format!("Failed to refresh the Microsoft token: {error}") }
        })?;

    let new_expires_at = Utc::now() + chrono::Duration::seconds(token_result.expires_in().map(|d| d.as_secs() as i64).unwrap_or(3600));

    Ok(MicrosoftToken {
        access_token: token_result.access_token().secret().to_string(),
        expires_at: Timestamp(new_expires_at),
        refresh_token: token_result.refresh_token().map(|rt| rt.secret().to_string()),
    })
}

pub async fn fetch_minecraft_profile(access_token: &str) -> Result<MinecraftProfileResponse, AuthError> {
    let describe = |error: reqwest::Error| {
        let message = format!("Failed to fetch the Minecraft profile: {error}");
        AuthError::from_request(&error, message)
    };

    let response = crate::system::net::http()
        .get("https://api.minecraftservices.com/minecraft/profile")
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(describe)?;
    let status = response.status();

    if status == reqwest::StatusCode::NOT_FOUND {
        return Err(AuthError::new(AccountProblem::NoMinecraftProfile, "The account has no Minecraft profile"));
    }

    if !status.is_success() {
        let host = response.url().host_str().map(str::to_string);
        let body = response.text().await.unwrap_or_default();

        return Err(AuthError::from_status(status, host.as_deref(), format!("Minecraft profile API returned {status}: {body}")));
    }

    response.json().await.map_err(describe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn waiting_for_the_user_can_be_cancelled() {
        let details = serde_json::json!({
            "device_code": "cancel-test",
            "user_code": "ABCD",
            "verification_uri": "https://example.test",
            "expires_in": 900,
            // Waits this long before the first request, so that the test never makes one.
            "interval": 600,
        });
        let details = serde_json::from_value(details).expect("the response is valid");
        DEVICE_AUTH_STORAGE.lock().expect("device code lock poisoned").insert("cancel-test".to_string(), details);

        let waiting = tokio::spawn(poll_authentication("cancel-test".to_string()));
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(!waiting.is_finished());

        cancel_authentication("cancel-test");

        let result = tokio::time::timeout(std::time::Duration::from_secs(1), waiting).await.expect("it stops").expect("it doesn't panic");
        assert_eq!(result.err().as_deref(), Some("Signing in was cancelled"));
    }
}
