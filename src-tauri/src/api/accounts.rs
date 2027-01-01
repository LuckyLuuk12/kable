//! Commands for signing in and managing accounts.
//!
//! Tokens never leave the backend: accounts are returned without them.

use crate::features::accounts::{kable_account, management};
use crate::integrations::mojang_api::auth;

use api_types::auth::{DeviceCodeResponse, KableAccount};

#[tauri::command]
#[specta::specta]
pub async fn start_authentication() -> Result<DeviceCodeResponse, String> {
    auth::start_authentication().await
}

/// Waits until the user has confirmed the code in their browser, and adds their account.
#[tauri::command]
#[specta::specta]
pub async fn complete_authentication(device_code: String) -> Result<KableAccount, String> {
    let token = auth::poll_authentication(device_code).await?;

    kable_account::authenticate(token).await.map(without_tokens)
}

#[tauri::command]
#[specta::specta]
pub async fn list_accounts() -> Result<Vec<KableAccount>, String> {
    management::list_accounts().await.map(|accounts| accounts.into_iter().map(without_tokens).collect())
}

/// Adds an account that is not from this API: those come without the tokens that have to be saved.
#[tauri::command]
#[specta::specta]
pub async fn add_account(account: KableAccount) -> Result<(), String> {
    if account.access_token.is_empty() {
        return Err(format!("Account {} has no access token", account.local_id));
    }

    management::add_account(account).await
}

#[tauri::command]
#[specta::specta]
pub async fn remove_account(account: KableAccount) -> Result<Vec<KableAccount>, String> {
    management::remove_account(account).await.map(|accounts| accounts.into_iter().map(without_tokens).collect())
}

#[tauri::command]
#[specta::specta]
pub async fn set_active_account(account: KableAccount) -> Result<(), String> {
    management::set_active_account(account).await
}

#[tauri::command]
#[specta::specta]
pub async fn get_active_account() -> Result<Option<KableAccount>, String> {
    management::get_active_account().await.map(|account| account.map(without_tokens))
}

fn without_tokens(account: KableAccount) -> KableAccount {
    KableAccount { access_token: String::new(), encrypted_refresh_token: None, ..account }
}
