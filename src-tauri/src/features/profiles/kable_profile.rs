use crate::constants::{KABLE_PROFILES_FILE, UNRESOLVABLE_LAUNCHER_PROFILES_FILE};
use crate::integrations::loaders::{get_versions, get_versions_of, repair_neoforge_version};
use crate::integrations::minecraft::profiles::parse_launcher_profiles;
use crate::system::cache::invalidate_no_args;
use crate::system::fs::{launcher_dir, read_str, write_str};
use crate::Logger;

use api_types::profiles::LauncherProfiles;
use api_types::profiles::{KableProfile, Projects};
use kable_macros::persistent_cache;

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const LATEST_VERSION_REFRESH_INTERVAL: Duration = Duration::from_secs(15 * 60);

static LAST_LATEST_VERSION_REFRESH: Mutex<Option<Instant>> = Mutex::new(None);

/// How long an official launcher profile with an unknown version is skipped before
/// the version catalog is consulted for it again. Matches the loader catalog cache TTL.
const UNRESOLVABLE_PROFILE_RETRY_SECS: i64 = 7 * 24 * 60 * 60;

/// An official launcher profile that could not be imported because its version is not
/// in any loader catalog (e.g. OptiFine or other custom versions).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct UnresolvableLauncherProfile {
    /// The profile's `lastVersionId` when it was checked; a change triggers a retry.
    last_version_id: Option<String>,
    /// Unix timestamp (seconds) of the last check.
    checked_at: i64,
}

type UnresolvableLauncherProfiles = HashMap<String, UnresolvableLauncherProfile>;

impl UnresolvableLauncherProfile {
    fn still_applies(&self, last_version_id: Option<&str>, now: i64) -> bool {
        self.last_version_id.as_deref() == last_version_id && now - self.checked_at < UNRESOLVABLE_PROFILE_RETRY_SECS
    }
}

async fn read_unresolvable_launcher_profiles() -> UnresolvableLauncherProfiles {
    let Ok(path) = launcher_dir().map(|dir| dir.join(UNRESOLVABLE_LAUNCHER_PROFILES_FILE)) else {
        return HashMap::new();
    };

    if !path.exists() {
        return HashMap::new();
    }

    match read_str(&path).await.map_err(|e| e.to_string()).and_then(|raw| serde_json::from_str(&raw).map_err(|e| e.to_string())) {
        Ok(entries) => entries,
        Err(error) => {
            Logger::debug_global(&format!("[profiles] Ignoring unreadable {}: {}", path.display(), error), None);
            HashMap::new()
        }
    }
}

async fn write_unresolvable_launcher_profiles(entries: &UnresolvableLauncherProfiles) -> Result<(), String> {
    let path = launcher_dir()?.join(UNRESOLVABLE_LAUNCHER_PROFILES_FILE);
    let content = serde_json::to_string_pretty(entries).map_err(|e| format!("Failed to serialize unresolvable launcher profiles: {e}"))?;

    write_str(&path, &content, false).await?;

    Ok(())
}

/// A way to convert an official launcher profile into a KableProfile,
/// which is the internal representation of a profile in Kable.
fn into(launcher_profiles: LauncherProfiles, all_versions: &[api_types::profiles::ProfileVersion]) -> Result<Vec<KableProfile>, String> {
    let mut kable_profiles = Vec::new();

    let latest_release = all_versions
        .iter()
        .filter(|v| v.loader == api_types::profiles::LoaderKind::Vanilla && v.stable == Some(true))
        .max_by(|a, b| a.release_time.cmp(&b.release_time));

    let latest_snapshot = all_versions
        .iter()
        .filter(|v| {
            v.loader == api_types::profiles::LoaderKind::Vanilla
                && v.version_type == Some(api_types::profiles::ProfileVersionType::Snapshot)
        })
        .max_by(|a, b| a.release_time.cmp(&b.release_time));

    for (id, profile) in launcher_profiles.profiles {
        let version_id = profile.last_version_id.as_deref();

        let version_data = match version_id {
            Some("latest-release") => latest_release,
            Some("latest-snapshot") => latest_snapshot,
            Some(version_id) => all_versions.iter().find(|v| v.id == version_id),
            None => None,
        };

        let Some(mut version_data) = version_data.cloned() else {
            continue;
        };

        // Preserve special aliases so they can be refreshed later.
        match version_id {
            Some("latest-release") => {
                version_data.id = "latest-release".to_string();
            }
            Some("latest-snapshot") => {
                version_data.id = "latest-snapshot".to_string();
            }
            _ => {}
        }

        let kable_profile = KableProfile {
            id,
            version: version_data,
            metadata: api_types::profiles::KableProfileMetadata {
                name: profile.name.filter(|name| !name.is_empty()).unwrap_or_else(|| match version_id {
                    Some("latest-release") => "latest-release".to_string(),
                    Some("latest-snapshot") => "latest-snapshot".to_string(),
                    _ => String::new(),
                }),
                icon: profile.icon,
                created: profile.created.unwrap_or_else(|| chrono::Utc::now().to_rfc3339()),
                last_used: profile.last_used.unwrap_or_else(|| chrono::Utc::now().to_rfc3339()),
                favorite: false,
                total_time_played_ms: 0,
                description: None,
                times_launched: 0,
            },
            settings: api_types::profiles::KableProfileSettings {
                launch_with_account: None,
                java_args: profile.java_args.map(|args| args.split_whitespace().map(|s| s.to_string()).collect()).unwrap_or_else(Vec::new),
                parameters_map: HashMap::new(),
                enable_pack_merging: true,
                pack_order: Vec::new(),
                merged_packs: Vec::new(),
                mods: Projects::default(),
                resourcepacks: Projects::default(),
                shaders: Projects::default(),
            },
        };

        kable_profiles.push(kable_profile);
    }

    Ok(kable_profiles)
}

/// Reads the saved profiles, without those of the official launcher.
pub(super) async fn parse_kable_profiles() -> Result<Vec<KableProfile>, String> {
    let launcher_dir = launcher_dir()?;
    let profiles_file = launcher_dir.join(KABLE_PROFILES_FILE);

    if !profiles_file.exists() {
        return Ok(Vec::new());
    }

    let content = read_str(&profiles_file).await?;

    let mut kable_profiles: Vec<KableProfile> =
        serde_json::from_str(&content).map_err(|e| format!("Failed to parse kable profiles: {e}"))?;

    for profile in &mut kable_profiles {
        repair_neoforge_version(&mut profile.version);
    }

    Ok(kable_profiles)
}

/// Merge official launcher profiles with Kable profiles.
///
/// Kable profiles take precedence when profile IDs overlap.
/// Version data is fetched only when new official launcher profiles need importing.
async fn merge_profiles(launcher_profiles: LauncherProfiles, kable_profiles: Vec<KableProfile>) -> Result<Vec<KableProfile>, String> {
    let kable_profile_ids: HashSet<&str> = kable_profiles.iter().map(|profile| profile.id.as_str()).collect();

    let candidates: HashMap<_, _> =
        launcher_profiles.profiles.into_iter().filter(|(id, _)| !kable_profile_ids.contains(id.as_str())).collect();

    if candidates.is_empty() {
        return Ok(kable_profiles);
    }

    // Skip profiles we already know cannot be resolved, so app start doesn't block on
    // fetching every loader catalog just to skip them again.
    let now = chrono::Utc::now().timestamp();
    let mut unresolvable = read_unresolvable_launcher_profiles().await;

    let new_launcher_profiles: HashMap<_, _> = candidates
        .into_iter()
        .filter(|(id, profile)| unresolvable.get(id).is_none_or(|entry| !entry.still_applies(profile.last_version_id.as_deref(), now)))
        .collect();

    if new_launcher_profiles.is_empty() {
        return Ok(kable_profiles);
    }

    let new_ids: Vec<(String, Option<String>)> =
        new_launcher_profiles.iter().map(|(id, profile)| (id.clone(), profile.last_version_id.clone())).collect();

    let all_versions = get_versions().await?.0;

    let mut merged_profiles = into(LauncherProfiles { profiles: new_launcher_profiles, ..launcher_profiles }, &all_versions)?;

    // Profiles whose version is unknown to every loader are skipped by `into` and never
    // persisted. Remember them on disk so neither later reloads nor app restarts fetch
    // the full version catalog again just to skip them again.
    {
        let imported: HashSet<&str> = merged_profiles.iter().map(|profile| profile.id.as_str()).collect();

        for (id, last_version_id) in new_ids {
            if imported.contains(id.as_str()) {
                unresolvable.remove(&id);
                continue;
            }

            Logger::debug_global(&format!("[profiles] Skipping official launcher profile {id}: unknown version {last_version_id:?}"), None);
            unresolvable.insert(id, UnresolvableLauncherProfile { last_version_id, checked_at: now });
        }

        if let Err(error) = write_unresolvable_launcher_profiles(&unresolvable).await {
            Logger::debug_global(&format!("[profiles] Failed to persist unresolvable launcher profiles: {error}"), None);
        }
    }

    merged_profiles.extend(kable_profiles);

    Ok(merged_profiles)
}

/// Schedule a background refresh for latest-release and latest-snapshot profiles.
///
/// Refreshes are throttled to avoid repeatedly requesting the Vanilla version
/// manifest whenever profiles are loaded.
fn schedule_latest_version_refresh() {
    let should_schedule = {
        let mut last_refresh = LAST_LATEST_VERSION_REFRESH.lock().expect("latest version refresh lock poisoned");

        let now = Instant::now();

        match *last_refresh {
            Some(previous) if now.duration_since(previous) < LATEST_VERSION_REFRESH_INTERVAL => false,
            _ => {
                *last_refresh = Some(now);
                true
            }
        }
    };

    if !should_schedule {
        return;
    }

    tokio::spawn(async {
        if let Err(error) = refresh_latest_version_profiles().await {
            Logger::debug_global(&format!("[profiles] Failed to refresh latest Minecraft versions: {}", error), None);

            // Allow another attempt after a failed refresh.
            let mut last_refresh = LAST_LATEST_VERSION_REFRESH.lock().expect("latest version refresh lock poisoned");

            *last_refresh = None;
        }
    });
}

/// Fetch the latest Vanilla versions and update persisted alias profiles.
///
/// The network request happens before acquiring the profile file lock.
/// Once the lock is acquired, profiles are reloaded from disk to ensure
/// concurrent profile mutations are not overwritten.
async fn refresh_latest_version_profiles() -> Result<(), String> {
    let vanilla_versions = get_versions_of(api_types::profiles::LoaderKind::Vanilla).await?.0;

    crate::system::fs::with_file_lock(KABLE_PROFILES_FILE, || async move {
        let mut profiles = parse_kable_profiles().await?;

        let updated = update_latest_version_profiles(&mut profiles, &vanilla_versions);

        if !updated {
            return Ok(());
        }

        save_profiles(&profiles).await
    })
    .await
}

/// Load profiles from the official launcher and Kable.
///
/// Existing profiles are returned without waiting for the Vanilla version
/// manifest. Special latest-version aliases are refreshed asynchronously.
#[persistent_cache(parent = "kable_profiles")]
pub async fn load_profiles() -> Result<Vec<KableProfile>, String> {
    let launcher_profiles_future = parse_launcher_profiles();
    let kable_profiles_future = parse_kable_profiles();

    let (launcher_profiles_result, kable_profiles_result) = tokio::join!(launcher_profiles_future, kable_profiles_future);

    let launcher_profiles = launcher_profiles_result?;
    let kable_profiles = kable_profiles_result?;

    let mut profiles = merge_profiles(launcher_profiles, kable_profiles).await?;

    let has_latest_profile = profiles.iter().any(|profile| matches!(profile.version.id.as_str(), "latest-release" | "latest-snapshot"));

    if has_latest_profile {
        schedule_latest_version_refresh();
    }

    profiles.sort_by(|a, b| b.metadata.last_used.cmp(&a.metadata.last_used));

    Ok(profiles)
}

/// Persist Kable profiles.
///
/// Profiles are sorted by last_used before saving.
pub async fn save_profiles(profiles: &[KableProfile]) -> Result<(), String> {
    let launcher_dir = launcher_dir()?;
    let profiles_file = launcher_dir.join(KABLE_PROFILES_FILE);

    let mut profiles = profiles.to_vec();

    profiles.sort_by(|a, b| b.metadata.last_used.cmp(&a.metadata.last_used));

    let content = serde_json::to_string_pretty(&profiles).map_err(|e| format!("Failed to serialize profiles: {e}"))?;
    write_str(&profiles_file, &content, false).await?;

    // Invalidate after writing: a load in between would cache the old file again.
    invalidate_no_args("kable_profiles", "load_profiles").await?;

    Logger::info(format!("Saved profiles to {}", profiles_file.display()).as_str(), None);

    Ok(())
}

/// Update profiles that use latest-release or latest-snapshot.
///
/// Returns true if at least one profile was updated.
fn update_latest_version_profiles(profiles: &mut [KableProfile], all_versions: &[api_types::profiles::ProfileVersion]) -> bool {
    let latest_release = all_versions
        .iter()
        .filter(|v| v.loader == api_types::profiles::LoaderKind::Vanilla && v.stable == Some(true))
        .max_by(|a, b| a.release_time.cmp(&b.release_time));

    let latest_snapshot = all_versions
        .iter()
        .filter(|v| {
            v.loader == api_types::profiles::LoaderKind::Vanilla
                && v.version_type == Some(api_types::profiles::ProfileVersionType::Snapshot)
        })
        .max_by(|a, b| a.release_time.cmp(&b.release_time));

    let mut updated = false;

    for profile in profiles {
        match profile.version.id.as_str() {
            "latest-release" => {
                if let Some(version) = latest_release {
                    profile.version = version.clone();
                    profile.version.id = "latest-release".to_string();
                    updated = true;
                }
            }
            "latest-snapshot" => {
                if let Some(version) = latest_snapshot {
                    profile.version = version.clone();
                    profile.version.id = "latest-snapshot".to_string();
                    updated = true;
                }
            }
            _ => {}
        }
    }

    updated
}
