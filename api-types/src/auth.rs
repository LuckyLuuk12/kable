use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;

use crate::Timestamp;

#[derive(Serialize, Deserialize, Clone, specta::Type)]
pub struct DeviceCodeResponse {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u32,
    pub interval: u32,
}

#[derive(Serialize, Deserialize, Clone, specta::Type)]
pub struct MicrosoftToken {
    pub access_token: String,
    pub expires_at: Timestamp,
    /// Raw refresh token from device code flow. Should be encrypted if stored persistently!!
    pub refresh_token: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, specta::Type)]
pub struct KableAccount {
    pub access_token: String,
    pub access_token_expires_at: String,
    /// AES-encrypted refresh token for "persistent" accounts.
    pub encrypted_refresh_token: Option<String>,
    pub avatar: String,
    pub eligible_for_free_trials: bool,
    pub eligible_for_migration: bool,
    pub franchise_inventory_id: String,
    pub has_multiple_profiles: bool,
    pub in_forced_migration: bool,
    pub legacy: bool,
    pub license_product_ids: Vec<String>,
    /// This is usually the same as the user's UUID but for correctness use the Minecraft Profile's ID!
    pub local_id: String,
    pub minecraft_profile: KableMinecraftProfile,
    pub persistent: bool,
    pub remote_id: String,
    #[serde(rename = "type")]
    pub account_type: String,
    pub user_properties: Vec<()>,
    pub username: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "snake_case")]
pub struct KableMinecraftProfile {
    pub id: String,
    pub name: String,
    pub requires_profile_name_change: bool,
    pub requires_skin_change: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone, specta::Type)]
#[serde(rename_all = "snake_case")]
pub struct KableAccountsJson {
    pub accounts: HashMap<String, KableAccount>,
    pub active_account_local_id: String,
    pub mojang_client_token: String,
}

/// The outcome of refreshing an account on request.
#[derive(Debug, Serialize, Clone, specta::Type)]
pub struct AccountRefresh {
    pub account: KableAccount,
    /// Why the account could not be refreshed, or `None` when it was.
    pub problem: Option<AccountProblem>,
    /// The technical description of the problem.
    pub details: Option<String>,
    pub servers: Vec<AuthServer>,
}

/// Why an account could not be refreshed, as far as it matters for what the user can do about it.
#[derive(Debug, Serialize, Clone, Copy, PartialEq, Eq, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum AccountProblem {
    /// None of the servers can be reached.
    Offline,
    /// A server of Microsoft or Mojang fails or does not answer.
    ServersDown,
    /// Too many attempts in a short time.
    RateLimited,
    /// Microsoft no longer accepts the saved session, or there is none.
    SignInAgain,
    /// The Microsoft account has no Xbox profile.
    NoXboxProfile,
    /// The account of a child, that has to be added to a Microsoft family first.
    ChildAccount,
    /// The account has no Minecraft profile, for example because it does not own the game.
    NoMinecraftProfile,
    Unknown,
}

/// A server that is needed to sign in or to play online.
#[derive(Debug, Serialize, Clone, PartialEq, Eq, specta::Type)]
pub struct AuthServer {
    pub name: String,
    pub host: String,
    pub state: AuthServerState,
}

#[derive(Debug, Serialize, Clone, Copy, PartialEq, Eq, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum AuthServerState {
    Online,
    /// It answers, but with errors.
    Failing,
    Unreachable,
}

// Secrets must not end up in logs, so types with them only print what identifies them.

/// Printed instead of a secret.
const REDACTED: &str = "<redacted>";

impl fmt::Debug for DeviceCodeResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceCodeResponse")
            .field("device_code", &REDACTED)
            .field("user_code", &REDACTED)
            .field("verification_uri", &self.verification_uri)
            .field("expires_in", &self.expires_in)
            .field("interval", &self.interval)
            .finish()
    }
}

impl fmt::Debug for MicrosoftToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MicrosoftToken")
            .field("access_token", &REDACTED)
            .field("expires_at", &self.expires_at)
            .field("refresh_token", &self.refresh_token.as_ref().map(|_| REDACTED))
            .finish()
    }
}

impl fmt::Debug for KableAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KableAccount")
            .field("local_id", &self.local_id)
            .field("username", &self.username)
            .field("access_token", &REDACTED)
            .field("access_token_expires_at", &self.access_token_expires_at)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for LauncherAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LauncherAccount")
            .field("local_id", &self.local_id)
            .field("username", &self.username)
            .field("access_token", &REDACTED)
            .field("access_token_expires_at", &self.access_token_expires_at)
            .finish_non_exhaustive()
    }
}

// ? Official launcher types:

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LauncherAccountsJson {
    pub accounts: HashMap<String, LauncherAccount>,
    pub mojang_client_token: String,
}

#[derive(Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct LauncherAccount {
    pub access_token: String,
    pub access_token_expires_at: String,
    pub avatar: String,
    pub eligible_for_free_trials: bool,
    pub eligible_for_migration: bool,
    pub franchise_inventory_id: String,
    pub has_multiple_profiles: bool,
    pub in_forced_migration: bool,
    pub legacy: bool,
    pub license_product_ids: Vec<Option<String>>,
    pub local_id: String,
    pub minecraft_profile: MinecraftProfile,
    pub persistent: bool,
    pub remote_id: String,
    #[serde(rename = "type")]
    pub account_type: String,
    /// Spelled like this by the official launcher.
    pub user_properites: Vec<Option<String>>,
    pub username: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MinecraftProfile {
    pub id: String,
    pub name: String,
    pub requires_profile_name_change: bool,
    pub requires_skin_change: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct MinecraftProfileResponse {
    pub id: String,
    pub name: String,
}

// ? Impl launcher account json into kable account json
impl From<LauncherAccount> for KableAccount {
    fn from(launcher_account: LauncherAccount) -> Self {
        KableAccount {
            access_token: launcher_account.access_token,
            access_token_expires_at: launcher_account.access_token_expires_at,
            encrypted_refresh_token: None, // LauncherAccount does not have a refresh token
            avatar: launcher_account.avatar,
            eligible_for_free_trials: launcher_account.eligible_for_free_trials,
            eligible_for_migration: launcher_account.eligible_for_migration,
            franchise_inventory_id: launcher_account.franchise_inventory_id,
            has_multiple_profiles: launcher_account.has_multiple_profiles,
            in_forced_migration: launcher_account.in_forced_migration,
            legacy: launcher_account.legacy,
            license_product_ids: launcher_account.license_product_ids.into_iter().map(|opt| opt.unwrap_or_default()).collect(),
            local_id: launcher_account.local_id,
            minecraft_profile: KableMinecraftProfile {
                id: launcher_account.minecraft_profile.id,
                name: launcher_account.minecraft_profile.name,
                requires_profile_name_change: launcher_account.minecraft_profile.requires_profile_name_change,
                requires_skin_change: launcher_account.minecraft_profile.requires_skin_change,
            },
            persistent: launcher_account.persistent,
            remote_id: launcher_account.remote_id,
            account_type: launcher_account.account_type,
            user_properties: vec![], // LauncherAccount does not have user properties
            username: launcher_account.username,
        }
    }
}

impl From<LauncherAccountsJson> for KableAccountsJson {
    fn from(launcher_accounts_json: LauncherAccountsJson) -> Self {
        // Find the active account by looking at what token expires last, if there are multiple accounts with the same expiration, just pick the first one. If there are no accounts, set active_account_local_id to empty string.
        let active_account_local_id = launcher_accounts_json
            .accounts
            .values()
            .max_by_key(|account| DateTime::parse_from_rfc3339(&account.access_token_expires_at).unwrap_or_else(|_| Utc::now().into()))
            .map(|account| account.local_id.clone())
            .unwrap_or_else(String::new);

        KableAccountsJson {
            accounts: launcher_accounts_json.accounts.into_iter().map(|(k, v)| (k, v.into())).collect(),
            active_account_local_id,
            mojang_client_token: launcher_accounts_json.mojang_client_token,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_has_no_secrets() {
        let token = MicrosoftToken {
            access_token: "secret-access".to_string(),
            expires_at: Timestamp(Utc::now()),
            refresh_token: Some("secret-refresh".to_string()),
        };

        assert!(!format!("{token:?}").contains("secret"));
    }
}
