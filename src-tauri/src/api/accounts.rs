//! Commands for signing in and managing accounts.
//!
//! Tokens never leave the backend: accounts are returned without them.

use crate::features::accounts::{kable_account, management};
use crate::integrations::mojang_api::auth;
use crate::system::activity;

use api_types::auth::{AccountRefresh, DeviceCodeResponse, KableAccount};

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

    activity::run("Signing in", kable_account::authenticate(token)).await.map(without_tokens)
}

/// Stops waiting for the user to confirm a code.
#[tauri::command]
#[specta::specta]
pub async fn cancel_authentication(device_code: String) -> Result<(), String> {
    auth::cancel_authentication(&device_code);
    Ok(())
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

/// Refreshes an account now, and checks the servers of Microsoft and Mojang.
///
/// That refreshing failed is part of the result, because the state of the servers explains it.
#[tauri::command]
#[specta::specta]
pub async fn refresh_account(local_id: String) -> Result<AccountRefresh, String> {
    let refresh = activity::run("Refreshing account", management::refresh_account(&local_id)).await?;

    Ok(AccountRefresh { account: without_tokens(refresh.account), ..refresh })
}

fn without_tokens(account: KableAccount) -> KableAccount {
    KableAccount { access_token: String::new(), encrypted_refresh_token: None, ..account }
}
