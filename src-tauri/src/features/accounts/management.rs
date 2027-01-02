use std::path::PathBuf;

use api_types::auth::{AccountProblem, AccountRefresh, AuthServer, AuthServerState, KableAccount, KableAccountsJson, MicrosoftToken};
use chrono::Utc;
use minecraft_msa_auth::MinecraftAuthorizationFlow;
use tauri::Emitter;

use crate::constants::KABLE_ACCOUNTS_FILE;
use crate::features::accounts::kable_account;
use crate::features::accounts::secure_token;
use crate::integrations::mojang_api::auth::{self, AuthError};
use crate::integrations::mojang_api::status;
use crate::system::fs::{create_dir, launcher_dir, read_str, write_str};
use crate::Logger;

/// Refresh the Minecraft access token before it is used when it expires within this window.
const TOKEN_REFRESH_WINDOW: chrono::Duration = chrono::Duration::minutes(5);

/// Refresh it in the background already when it expires within this window. Longer than the time
/// between two checks, so that a token does not expire while Kable is open.
const BACKGROUND_REFRESH_WINDOW: chrono::Duration = chrono::Duration::hours(1);

/// Time between two checks for tokens that are about to expire.
const BACKGROUND_REFRESH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(30 * 60);

/// Tells the UI that accounts were refreshed.
const ACCOUNTS_UPDATED_EVENT: &str = "accounts-updated";

/// Marks an access token in the accounts file as encrypted.
const ENCRYPTED_PREFIX: &str = "encrypted:";

/// Serializes every read-modify-write of the account store, so that simultaneous
/// refreshes cannot overwrite each other's rotated refresh tokens.
static ACCOUNTS_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Convert a Microsoft authentication token into a Kable account and add it
/// to the local account store.
pub async fn add_microsoft_account(token: MicrosoftToken) -> Result<KableAccount, String> {
    let account = kable_account::from_microsoft_token(token).await?;
    add_account(account.clone()).await?;
    Ok(account)
}

/// Add an already constructed Kable account to the local account store, or replace the one with the same ID.
pub async fn add_account(account: KableAccount) -> Result<(), String> {
    let _guard = ACCOUNTS_LOCK.lock().await;
    let mut accounts_json = ensure_accounts_file().await?;

    // Signing in again is how an account whose session can't be refreshed gets a new one.
    let local_id = account.local_id.clone();
    let should_activate = accounts_json.active_account_local_id.is_empty();

    accounts_json.accounts.insert(local_id.clone(), account);

    if should_activate {
        accounts_json.active_account_local_id = local_id;
    }

    write_accounts(&accounts_json).await
}

/// Remove an account from the local account store.
pub async fn remove_account(account: KableAccount) -> Result<Vec<KableAccount>, String> {
    let _guard = ACCOUNTS_LOCK.lock().await;
    let mut accounts_json = ensure_accounts_file().await?;

    if !accounts_json.accounts.contains_key(&account.local_id) {
        return Err(format!("Account ID {} does not exist", account.local_id));
    }

    accounts_json.accounts.remove(&account.local_id);

    if accounts_json.active_account_local_id == account.local_id {
        accounts_json.active_account_local_id = accounts_json.accounts.keys().next().cloned().unwrap_or_default();
    }

    write_accounts(&accounts_json).await?;

    Ok(accounts_json.accounts.values().cloned().collect())
}

/// Set the active account without refreshing credentials.
pub async fn set_active_account(account: KableAccount) -> Result<(), String> {
    let _guard = ACCOUNTS_LOCK.lock().await;
    let mut accounts_json = ensure_accounts_file().await?;

    if !accounts_json.accounts.contains_key(&account.local_id) {
        return Err(format!("Account ID {} does not exist", account.local_id));
    }

    accounts_json.active_account_local_id = account.local_id;

    write_accounts(&accounts_json).await
}

/// Return the active account without making network requests.
///
/// Use `get_active_account_for_launch` when preparing to launch Minecraft.
pub async fn get_active_account() -> Result<Option<KableAccount>, String> {
    let accounts_json = ensure_accounts_file().await?;
    Ok(accounts_json.accounts.get(&accounts_json.active_account_local_id).cloned())
}

/// Return the active account, with a fresh Minecraft access token if possible.
///
/// When refreshing fails (for example offline), the account is returned with its
/// expired token.
///
/// This should be called once at the beginning of a launch, not for every
/// individual argument or placeholder.
pub async fn get_active_account_for_launch(override_id: Option<String>) -> Result<Option<KableAccount>, String> {
    let _guard = ACCOUNTS_LOCK.lock().await;
    let mut accounts_json = ensure_accounts_file().await?;

    let active_id = override_id.unwrap_or_else(|| accounts_json.active_account_local_id.clone());

    if active_id.is_empty() {
        return Ok(None);
    }

    let Some(account) = accounts_json.accounts.get_mut(&active_id) else {
        return Err(format!("Active account ID {} does not exist in the account store", active_id));
    };

    if !minecraft_token_needs_refresh(account, TOKEN_REFRESH_WINDOW) {
        return Ok(Some(account.clone()));
    }

    // Save any rotated refresh token even if the subsequent Minecraft
    // token exchange fails.
    let refresh_result = refresh_tokens(account).await;

    write_accounts(&accounts_json).await?;
    notify_accounts_updated();

    // Keep offline play possible: the game accepts an expired token, it only
    // cannot join servers that verify the session.
    if let Err(error) = refresh_result {
        Logger::warn(format!("The session of an account has expired and could not be refreshed: {error}").as_str(), None);
    }

    Ok(accounts_json.accounts.get(&active_id).cloned())
}

/// Like [`get_active_account_for_launch`], for requests that Minecraft's servers only accept with a valid session.
///
/// # Errors
///
/// Fails if there is no such account, or if its session has expired and can't be refreshed.
pub async fn get_signed_in_account(override_id: Option<String>) -> Result<KableAccount, String> {
    let account = get_active_account_for_launch(override_id).await?.ok_or_else(|| "No Minecraft account is selected".to_string())?;

    if account.access_token.is_empty() || minecraft_token_needs_refresh(&account, chrono::Duration::zero()) {
        return Err(format!(
            "The session of {} has expired and could not be refreshed. Use the refresh button on the account page to see why, or sign in again.",
            account.username
        ));
    }

    Ok(account)
}

/// List stored accounts without refreshing them.
pub async fn list_accounts() -> Result<Vec<KableAccount>, String> {
    let accounts_json = ensure_accounts_file().await?;

    Logger::info(format!("Listing {} accounts", accounts_json.accounts.len()).as_str(), None);

    Ok(accounts_json.accounts.values().cloned().collect())
}

/**********************************************************************************
 * Filesystem utilities
 **********************************************************************************/

async fn get_kable_accounts_path() -> Result<PathBuf, String> {
    let launcher_dir = launcher_dir()?;
    let accounts_path = launcher_dir.join(KABLE_ACCOUNTS_FILE);

    if !accounts_path.exists() {
        if let Some(parent_dir) = accounts_path.parent() {
            create_dir(parent_dir).await.map_err(|e| format!("Failed to create Kable launcher directory: {}", e))?;
        }

        let empty = serde_json::json!({
            "accounts": {},
            "active_account_local_id": "",
            "mojang_client_token": ""
        });

        let content = serde_json::to_string_pretty(&empty).map_err(|e| format!("Failed to serialize empty accounts: {}", e))?;

        write_str(&accounts_path, &content, false).await?;
    }

    Ok(accounts_path)
}

/// Load stored accounts without making network requests.
///
/// Invalid JSON is reported rather than silently treating the account store
/// as empty and potentially overwriting the user's saved accounts.
async fn ensure_accounts_file() -> Result<KableAccountsJson, String> {
    let accounts_path = get_kable_accounts_path().await?;
    let content = read_str(&accounts_path).await?;

    let mut accounts_json: KableAccountsJson =
        serde_json::from_str(&content).map_err(|e| format!("Failed to parse accounts file: {}", e))?;

    for account in accounts_json.accounts.values_mut() {
        // Tokens without the prefix were saved by an older version, and get encrypted at the next write.
        let Some(encrypted) = account.access_token.strip_prefix(ENCRYPTED_PREFIX) else {
            continue;
        };

        match secure_token::decrypt_token(encrypted).await {
            Ok(token) => account.access_token = token,
            Err(error) => {
                Logger::warn(&format!("The session of {} can't be read and has to be refreshed: {error}", account.username), None);
                account.access_token.clear();
                account.access_token_expires_at.clear();
            }
        }
    }

    Ok(accounts_json)
}

async fn write_accounts(accounts_json: &KableAccountsJson) -> Result<(), String> {
    let accounts_path = get_kable_accounts_path().await?;

    let mut stored = accounts_json.clone();

    for account in stored.accounts.values_mut().filter(|account| !account.access_token.is_empty()) {
        account.access_token = format!("{ENCRYPTED_PREFIX}{}", secure_token::encrypt_token(&account.access_token).await?);
    }

    let content = serde_json::to_string_pretty(&stored).map_err(|e| format!("Failed to serialize accounts: {}", e))?;

    write_str(&accounts_path, &content, false).await?;
    Ok(())
}

/// Determine whether the stored Minecraft access token is expired, close to
/// expiry, or has an unreadable expiry timestamp.
fn minecraft_token_needs_refresh(account: &KableAccount, window: chrono::Duration) -> bool {
    let expires_at = match chrono::DateTime::parse_from_rfc3339(&account.access_token_expires_at) {
        Ok(timestamp) => timestamp.with_timezone(&Utc),
        Err(_) => return true,
    };

    expires_at <= Utc::now() + window
}

/// Refresh Microsoft credentials and exchange the Microsoft access token for
/// a Minecraft access token.
///
/// `account.access_token` must always contain the Minecraft access token,
/// never the Microsoft OAuth access token.
async fn refresh_tokens(account: &mut KableAccount) -> Result<(), AuthError> {
    let encrypted_refresh_token = account.encrypted_refresh_token.as_ref().ok_or_else(|| {
        AuthError::new(AccountProblem::SignInAgain, format!("Account {} has no saved Microsoft session", account.local_id))
    })?;

    // Without the key it was encrypted with, the session is lost.
    let refresh_token = secure_token::decrypt_token(encrypted_refresh_token)
        .await
        .map_err(|error| AuthError::new(AccountProblem::SignInAgain, format!("Failed to decrypt the Microsoft refresh token: {error}")))?;

    let microsoft_token = auth::refresh_microsoft_token(refresh_token).await?;

    // Store a rotated refresh token immediately in the in-memory account.
    // The caller persists the account even if the following exchange fails.
    if let Some(refresh_token) = microsoft_token.refresh_token.as_ref() {
        account.encrypted_refresh_token = Some(secure_token::encrypt_token(refresh_token).await.map_err(|error| {
            AuthError::new(AccountProblem::Unknown, format!("Failed to encrypt the refreshed Microsoft token: {error}"))
        })?);
    }

    let minecraft_token = MinecraftAuthorizationFlow::new(crate::system::net::http().clone())
        .exchange_microsoft_token(&microsoft_token.access_token)
        .await?;

    // Update the Minecraft credentials only after the exchange succeeds.
    account.access_token = minecraft_token.access_token().as_ref().to_string();
    account.access_token_expires_at = (Utc::now() + chrono::Duration::seconds(i64::from(minecraft_token.expires_in()))).to_rfc3339();

    Ok(())
}

/// Refreshes an account even if its token is still valid, and checks the servers that this needs.
///
/// Also picks up a changed player name.
pub async fn refresh_account(local_id: &str) -> Result<AccountRefresh, String> {
    let (refreshed, servers) = tokio::join!(force_refresh(local_id), status::check_servers());
    let (account, result) = refreshed?;

    let Err(error) = result else {
        return Ok(AccountRefresh { account, problem: None, details: None, servers });
    };

    Logger::warn(&format!("Could not refresh account {local_id}: {error}"), None);

    let (problem, servers) = explain_problem(&error, servers);

    Ok(AccountRefresh { account, problem: Some(problem), details: Some(error.to_string()), servers })
}

async fn force_refresh(local_id: &str) -> Result<(KableAccount, Result<(), AuthError>), String> {
    let _guard = ACCOUNTS_LOCK.lock().await;
    let mut accounts_json = ensure_accounts_file().await?;
    let account = accounts_json.accounts.get_mut(local_id).ok_or_else(|| format!("Account ID {local_id} does not exist"))?;

    let result = match refresh_tokens(account).await {
        Ok(()) => update_profile(account).await,
        Err(error) => Err(error),
    };
    let account = account.clone();

    // Also after a failure: the refresh token may have been replaced.
    write_accounts(&accounts_json).await?;
    notify_accounts_updated();

    Ok((account, result))
}

async fn update_profile(account: &mut KableAccount) -> Result<(), AuthError> {
    let profile = auth::fetch_minecraft_profile(&account.access_token).await?;

    account.username.clone_from(&profile.name);
    account.minecraft_profile.name = profile.name;

    Ok(())
}

/// Combines why refreshing failed with the state of the servers.
fn explain_problem(error: &AuthError, mut servers: Vec<AuthServer>) -> (AccountProblem, Vec<AuthServer>) {
    if error.problem != AccountProblem::ServersDown {
        return (error.problem, servers);
    }

    if servers.iter().all(|server| server.state == AuthServerState::Unreachable) {
        return (AccountProblem::Offline, servers);
    }

    // A server can answer the check while signing in fails.
    if let Some(server) =
        servers.iter_mut().find(|server| server.state == AuthServerState::Online && Some(&server.host) == error.host.as_ref())
    {
        server.state = AuthServerState::Failing;
    }

    (AccountProblem::ServersDown, servers)
}

/// Keeps all accounts signed in for as long as Kable runs.
pub async fn keep_accounts_fresh() {
    loop {
        if let Err(error) = refresh_expiring_accounts().await {
            Logger::warn(&format!("Failed to refresh accounts: {error}"), None);
        }

        tokio::time::sleep(BACKGROUND_REFRESH_INTERVAL).await;
    }
}

async fn refresh_expiring_accounts() -> Result<(), String> {
    let _guard = ACCOUNTS_LOCK.lock().await;
    let mut accounts_json = ensure_accounts_file().await?;
    let mut has_changes = false;

    for account in accounts_json.accounts.values_mut() {
        if !minecraft_token_needs_refresh(account, BACKGROUND_REFRESH_WINDOW) {
            continue;
        }

        Logger::info(&format!("Refreshing account {}", account.local_id), None);
        has_changes = true;

        // One unusable account must not prevent the others from being refreshed
        // and saved.
        if let Err(error) = refresh_tokens(account).await {
            Logger::warn(&format!("Could not refresh account {}: {error}", account.local_id), None);
        }
    }

    write_accounts(&accounts_json).await?;

    if has_changes {
        notify_accounts_updated();
    }

    Ok(())
}

/// The UI keeps its own copy of the accounts, which would keep showing the old expiry date.
fn notify_accounts_updated() {
    // There is no UI to tell when a profile is launched from the command line.
    if let Ok(app) = crate::app_handle() {
        let _ = app.emit(ACCOUNTS_UPDATED_EVENT, ());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn servers(states: [AuthServerState; 2]) -> Vec<AuthServer> {
        ["a.test", "b.test"]
            .into_iter()
            .zip(states)
            .map(|(host, state)| AuthServer { name: host.to_string(), host: host.to_string(), state })
            .collect()
    }

    fn server_error(host: &str) -> AuthError {
        let mut error = AuthError::new(AccountProblem::ServersDown, "no answer");
        error.host = Some(host.to_string());
        error
    }

    #[test]
    fn no_reachable_server_means_offline() {
        let (problem, _) = explain_problem(&server_error("a.test"), servers([AuthServerState::Unreachable; 2]));

        assert_eq!(problem, AccountProblem::Offline);
    }

    #[test]
    fn server_that_fails_during_sign_in_is_not_shown_as_online() {
        let (problem, servers) = explain_problem(&server_error("b.test"), servers([AuthServerState::Online; 2]));

        assert_eq!(problem, AccountProblem::ServersDown);
        assert_eq!(servers[0].state, AuthServerState::Online);
        assert_eq!(servers[1].state, AuthServerState::Failing);
    }

    #[test]
    fn rejected_session_is_not_blamed_on_the_servers() {
        let error = AuthError::new(AccountProblem::SignInAgain, "revoked");
        let (problem, _) = explain_problem(&error, servers([AuthServerState::Online, AuthServerState::Failing]));

        assert_eq!(problem, AccountProblem::SignInAgain);
    }
}
