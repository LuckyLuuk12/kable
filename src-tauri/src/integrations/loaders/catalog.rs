use crate::constants::{FABRIC_META_URL, FORGE_MAVEN_METADATA_URL, MINECRAFT_VERSION_MANIFEST_URL, NEOFORGE_VERSION_URL, QUILT_META_URL};
use crate::system::{activity, cache::invalidate_group, download};
use crate::Logger;
use api_types::profiles::{LoaderKind, ProfileVersion, Versions};
use futures::stream::FuturesUnordered;
use futures::stream::StreamExt;
use kable_macros::persistent_cache;
use serde_json::Value;

fn loader_manifest_url(loader: LoaderKind) -> Result<String, String> {
    match loader {
        // Fetch: https://launchermeta.mojang.com/mc/game/version_manifest.json
        LoaderKind::Vanilla => Ok(MINECRAFT_VERSION_MANIFEST_URL.to_string()),
        // Fetch: https://meta.fabricmc.net/v2/versions/loader
        LoaderKind::Fabric => Ok(format!("{}/v2/versions/loader", FABRIC_META_URL)),
        // IrisFabric is basically just fabric with IrisShaders mod installed, so we can use the same manifest as Fabric
        LoaderKind::IrisFabric => Ok(format!("{}/v2/versions/loader", FABRIC_META_URL)),
        // Fetch: https://meta.quiltmc.org/v3/versions/loader
        LoaderKind::Quilt => Ok(format!("{}/v3/versions/loader", QUILT_META_URL)),
        // Fetch: https://maven.minecraftforge.net/net/minecraftforge/forge/maven-metadata.xml
        LoaderKind::Forge => Ok(FORGE_MAVEN_METADATA_URL.to_string()),
        // Fetch: https://maven.neoforged.net/api/maven/versions/releases/net%2Fneoforged%2Fneoforge
        LoaderKind::NeoForge => Ok(NEOFORGE_VERSION_URL.to_string()),
    }
}

/// Return /v2/versions/game routes for supporting loaders
/// ```json
/// [
///  {
///    "version": "26.2-rc-2",
///    "stable": false
///  },
///  ...
/// ]
/// ```
fn game_manifest_url(loader: LoaderKind) -> Result<String, String> {
    match loader {
        LoaderKind::Fabric => Ok(format!("{}/v2/versions/game", FABRIC_META_URL)),
        LoaderKind::IrisFabric => Ok(format!("{}/v2/versions/game", FABRIC_META_URL)),
        LoaderKind::Quilt => Ok(format!("{}/v3/versions/game", QUILT_META_URL)),
        _ => Err("Unsupported loader".into()),
    }
}

/// Get all versions of all loaders merged
pub async fn get_versions() -> Result<Versions, String> {
    // 1. We fetch do all fetches in parallel and then merge the results, this is much faster than fetching them sequentially
    let loaders = vec![
        LoaderKind::Vanilla,
        LoaderKind::Fabric,
        LoaderKind::IrisFabric,
        LoaderKind::Quilt,
        LoaderKind::Forge,
        LoaderKind::NeoForge,
    ];

    activity::phase("Loading Minecraft and mod loader versions");
    activity::plan(loaders.len(), 0);

    let mut futures = FuturesUnordered::new();
    for loader in loaders {
        futures.push(async move { (loader, get_versions_of(loader).await) });
    }

    let mut all_versions = Vec::new();

    while let Some((loader, result)) = futures.next().await {
        activity::done();

        match result {
            Ok(v) => all_versions.extend(v.0),
            Err(error) => Logger::warn_global(&format!("Could not load the {loader} versions: {error}"), None),
        }
    }

    // TODO: we might want to "enrich" the data of non-vanilla versions with url, releaseTime, etc from the corresponding vanilla version if we can find it??
    Logger::info(format!("Fetched {} versions from all loaders", all_versions.len()).as_str(), None);
    Ok(Versions(all_versions))
}

/// Parse loader manifest as Versions (List of ProfileVersion), display name needs fancy / custom formatting per loader e.g., "iris-fabric-loader-0.18.4-1.21.11"
pub async fn get_versions_of(loader: LoaderKind) -> Result<Versions, String> {
    match loader {
        LoaderKind::Vanilla => get_vanilla_versions().await,
        LoaderKind::Fabric => get_meta_versions(LoaderKind::Fabric).await,
        LoaderKind::IrisFabric => get_meta_versions(LoaderKind::IrisFabric).await,
        LoaderKind::Quilt => get_meta_versions(LoaderKind::Quilt).await,
        LoaderKind::Forge => get_forge_versions().await,
        LoaderKind::NeoForge => get_neoforge_versions().await,
    }
}

pub async fn get_version(id: String) -> Result<ProfileVersion, String> {
    let versions = get_versions().await?;

    versions.0.into_iter().find(|v| v.id == id).ok_or_else(|| format!("Version not found: {}", id))
}

pub async fn get_version_data(loader: LoaderKind, version_id: String, include_unstable: bool) -> Result<ProfileVersion, String> {
    let versions = get_versions_of(loader).await?;

    let version_data = versions.0.into_iter().find(|v| v.id == version_id && (include_unstable || v.stable.unwrap_or(false)));

    version_data.ok_or_else(|| format!("Version data not found for {:?} {}", loader, version_id))
}

/// Obviously we also want to know the vanilla versions, example:
/// `{"latest": {"release": "26.1.2", "snapshot": "26.2-rc-2"}, "versions": [{"id": "26.2-rc-2", "type": "snapshot", "url": "https://piston-meta.mojang.com/v1/packages/9c01b04a6ffd22f6ef4c1dfa8fab9850648fb9dd/26.2-rc-2.json", "time": "2026-06-12T11:41:39+00:00", "releaseTime": "2026-06-12T11:32:28+00:00"}`
#[persistent_cache(parent = "loader-versions", ttl_secs = 604800, offline_fallback)] // cache for 1 week
async fn get_vanilla_versions() -> Result<Versions, String> {
    let manifest = fetch_json(MINECRAFT_VERSION_MANIFEST_URL).await?;
    // Parse the json:
    let mut versions = Vec::new();
    if let Some(versions_arr) = manifest.get("versions").and_then(|v| v.as_array()) {
        for v in versions_arr {
            let id = v.get("id").and_then(|i| i.as_str()).unwrap_or_default().to_string();
            let release_type = v.get("type").and_then(|t| t.as_str()).unwrap_or_default();

            versions.push(ProfileVersion {
                id: id.clone(),
                display_name: id.clone(),
                loader: LoaderKind::Vanilla,
                minecraft_version: Some(id),
                loader_version: None,
                version_type: match release_type {
                    "release" => Some(api_types::profiles::ProfileVersionType::Release),
                    "snapshot" => Some(api_types::profiles::ProfileVersionType::Snapshot),
                    "old_beta" => Some(api_types::profiles::ProfileVersionType::OldBeta),
                    "old_alpha" => Some(api_types::profiles::ProfileVersionType::OldAlpha),
                    _ => None,
                },
                stable: Some(release_type == "release"),
                release_time: v.get("releaseTime").and_then(|t| t.as_str()).map(|s| s.to_string()),
                updated_time: v.get("updateTime").and_then(|t| t.as_str()).map(|s| s.to_string()),
                url: v.get("url").and_then(|u| u.as_str()).map(|s| s.to_string()),
                sha1: v.get("sha1").and_then(|s| s.as_str()).map(|s| s.to_string()),
                compliance_level: None,
                recommended: None,
            });
        }
    }

    non_empty(LoaderKind::Vanilla, versions)
}

/// Requests a URL that returns JSON. Errors are never cached, so a failed request is repeated next time.
async fn fetch_json(url: &str) -> Result<Value, String> {
    download::get(url).await?.json().await.map_err(|error| format!("Invalid response from {url}: {error}"))
}

/// Rejects an empty list, which would be cached just like a real one.
fn non_empty(loader: LoaderKind, versions: Vec<ProfileVersion>) -> Result<Versions, String> {
    if versions.is_empty() {
        return Err(format!("The list of {loader} versions is empty"));
    }

    Ok(Versions(versions))
}

/// Fabric & Quilt use what they call their "meta api" which provides various routes to get the info we need
///
/// Every loader version works with every supported Minecraft version, so the list of each is enough:
/// asking per Minecraft version returns the same loader versions every time.
#[persistent_cache(parent = "loader-versions", ttl_secs = 604800, offline_fallback)] // cache for 1 week
async fn get_meta_versions(loader: LoaderKind) -> Result<Versions, String> {
    let (games_url, loaders_url) = (game_manifest_url(loader)?, loader_manifest_url(loader)?);
    let (games, loaders) = tokio::try_join!(fetch_json(&games_url), fetch_json(&loaders_url))?;

    let games = games.as_array().into_iter().flatten().filter_map(|game| game.get("version").and_then(Value::as_str));
    let loaders = loaders.as_array().map(Vec::as_slice).unwrap_or_default();

    let versions = games.flat_map(|game| loaders.iter().filter_map(move |data| meta_version(loader, data, game))).collect();

    non_empty(loader, versions)
}

/// All versions of a loader with a "meta api" for one Minecraft version.
async fn fetch_meta_loader_versions(loader: LoaderKind, mc_version: &str) -> Result<Vec<ProfileVersion>, String> {
    let manifest = fetch_json(&format!("{}/{}", loader_manifest_url(loader)?, mc_version)).await?;
    let entries = manifest.as_array().into_iter().flatten().filter_map(|entry| entry.get("loader"));

    Ok(entries.filter_map(|data| meta_version(loader, data, mc_version)).collect())
}

/// The manifests don't exactly match the ProfileVersion struct so we do some custom parsing here
fn meta_version(loader: LoaderKind, loader_data: &Value, mc_version: &str) -> Option<ProfileVersion> {
    let loader_ver = loader_data.get("version")?.as_str()?;
    let stable = loader_data.get("stable").and_then(|v| v.as_bool()).unwrap_or(false);

    Some(ProfileVersion {
        id: format!(
            "{}-loader-{}-{}",
            match loader {
                LoaderKind::Fabric => "fabric",
                LoaderKind::IrisFabric => "iris-fabric",
                LoaderKind::Quilt => "quilt",
                _ => "unknown",
            },
            loader_ver,
            mc_version
        ),
        display_name: format!(
            "{} {} for Minecraft {}",
            match loader {
                LoaderKind::Fabric => "Fabric",
                LoaderKind::IrisFabric => "Iris Fabric",
                LoaderKind::Quilt => "Quilt",
                _ => "Unknown",
            },
            loader_ver,
            mc_version
        ),
        loader,
        minecraft_version: Some(mc_version.to_string()),
        loader_version: Some(loader_ver.to_string()),
        version_type: None,
        stable: Some(stable),
        release_time: None,
        updated_time: None,
        url: None,
        sha1: if loader == LoaderKind::Quilt {
            loader_data.get("hashes").and_then(|h| h.get("sha1")).and_then(|s| s.as_str()).map(|s| s.to_string())
        } else {
            None
        },
        compliance_level: None,
        recommended: None,
    })
}

/// here, https://files.minecraftforge.net/net/minecraftforge/forge/maven-metadata.json, forge has a
/// json object, with key being minecraft versions and then for each key a list of forge versiosn formatted as
/// mcversion-forgeversion, e.g. 1.19.2-43.2.0, we want to parse this into a list of ProfileVersion with loader = Forge and minecraft_version and loader_version set accordingly, display name can be like "Forge 43.2.0 for Minecraft 1.19.2"
async fn fetch_forge_versions() -> Result<Versions, String> {
    let manifest = fetch_json(&loader_manifest_url(LoaderKind::Forge)?).await?;

    // The top level maps Minecraft versions directly to their Forge artifact versions,
    // e.g. {"1.16.5": ["1.16.5-36.2.35", ...]}. There is no "versions" wrapper.
    let mc_versions = manifest.as_object().ok_or_else(|| "Forge maven metadata is not a JSON object".to_string())?;

    let mut versions = Vec::new();
    for (mc_version, forge_versions) in mc_versions {
        if let Some(forge_versions) = forge_versions.as_array() {
            for forge_version in forge_versions {
                if let Some(artifact_version) = forge_version.as_str() {
                    // Artifact versions are prefixed with the Minecraft version; the loader
                    // version is the remainder (the installer URL re-adds the prefix).
                    let forge_version_str = artifact_version
                        .strip_prefix(mc_version.as_str())
                        .and_then(|rest| rest.strip_prefix('-'))
                        .unwrap_or(artifact_version);

                    versions.push(ProfileVersion {
                        id: format!("{}-forge-{}", mc_version, forge_version_str),
                        display_name: format!("Forge {} for Minecraft {}", forge_version_str, mc_version),
                        loader: LoaderKind::Forge,
                        minecraft_version: Some(mc_version.to_string()),
                        loader_version: Some(forge_version_str.to_string()),
                        version_type: None,
                        stable: None,
                        release_time: None,
                        updated_time: None,
                        url: None,
                        sha1: None,
                        compliance_level: None,
                        // I don't recommend forge nor neoforge so we just default to false here..
                        recommended: Some(false),
                    });
                }
            }
        }
    }

    non_empty(LoaderKind::Forge, versions)
}

/// now neoforge is a pain in the a$$, they have an api at https://maven.neoforged.net/api/maven/versions/releases/net%2Fneoforged%2Fneoforge
/// which returns a json object with "isSnapshot" and "versions" fields, the versions field is just a list of all versions neoforge has which
/// are formatted like: a.b.c[-add] with a being the minecraft version after the the first dot (so 1.21.1 -> 21), b being after the second dot
/// (so 1.21.4 -> 4) and c being the neoforge version which increments, and sometimes there is a dash with additional info like beta, alpha.1+snapshot+1, etc...
/// THIS STOPS after minecraft 26.x, minecraft dropped their 1.b.c semver and now neoforge uses just the <full mc version>.c[-add] format.
async fn fetch_neoforge_versions() -> Result<Versions, String> {
    let manifest = fetch_json(&loader_manifest_url(LoaderKind::NeoForge)?).await?;

    let all_snapshots = manifest.get("isSnapshot").and_then(Value::as_bool).unwrap_or(false);
    let versions = manifest.get("versions").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);

    non_empty(LoaderKind::NeoForge, versions.filter_map(|version| neoforge_profile_version(version, all_snapshots)).collect())
}

/// Describes a complete NeoForge version such as `21.8.15`, or `None` when it has an unknown format.
fn neoforge_profile_version(version: &str, all_snapshots: bool) -> Option<ProfileVersion> {
    use api_types::profiles::ProfileVersionType;

    let mc_version = neoforge_minecraft_version(version)?;
    let is_snapshot = all_snapshots || version.contains("snapshot");
    let looks_unstable = is_snapshot || version.contains("beta") || version.contains("alpha");

    Some(ProfileVersion {
        id: format!("neoforge-{version}"),
        display_name: format!("NeoForge {version} for Minecraft {mc_version}"),
        loader: LoaderKind::NeoForge,
        minecraft_version: Some(mc_version),
        loader_version: Some(version.to_string()),
        version_type: Some(match (is_snapshot, looks_unstable) {
            (true, _) => ProfileVersionType::Snapshot,
            (false, true) => ProfileVersionType::OldBeta,
            (false, false) => ProfileVersionType::Release,
        }),
        stable: Some(!looks_unstable),
        release_time: None,
        updated_time: None,
        url: None,
        sha1: None,
        compliance_level: None,
        recommended: Some(false),
    })
}

/// Corrects a NeoForge version saved by an older Kable.
///
/// Those have `21.8` as Minecraft version and only the last part (`15`) as loader version.
pub fn repair_neoforge_version(version: &mut ProfileVersion) {
    let Some(repaired) = neoforge_version(version).and_then(|complete| neoforge_profile_version(complete, false)) else {
        return;
    };

    if version.minecraft_version != repaired.minecraft_version || version.loader_version != repaired.loader_version {
        version.minecraft_version = repaired.minecraft_version;
        version.loader_version = repaired.loader_version;
        version.display_name = repaired.display_name;
    }
}

#[persistent_cache(parent = "loader-versions", ttl_secs = 604800, offline_fallback)] // cache for 1 week
async fn get_forge_versions() -> Result<Versions, String> {
    fetch_forge_versions().await
}

#[persistent_cache(parent = "loader-versions", ttl_secs = 604800, offline_fallback)] // cache for 1 week
async fn get_neoforge_versions() -> Result<Versions, String> {
    fetch_neoforge_versions().await
}

/// The versions of `loader` for one Minecraft version, as it's written in [`ProfileVersion`].
///
/// Unlike [`get_versions_of`] this needs a single request, so it's refreshed often enough to find new releases.
#[persistent_cache(parent = "loader-versions", ttl_secs = 3600, offline_fallback)] // cache for 1 hour
pub async fn get_loader_versions(loader: LoaderKind, minecraft_version: String) -> Result<Versions, String> {
    let mut versions = match loader {
        LoaderKind::Vanilla => Vec::new(),
        LoaderKind::Fabric | LoaderKind::IrisFabric | LoaderKind::Quilt => fetch_meta_loader_versions(loader, &minecraft_version).await?,
        LoaderKind::Forge => fetch_forge_versions().await?.0,
        LoaderKind::NeoForge => fetch_neoforge_versions().await?.0,
    };

    versions.retain(|version| version.minecraft_version.as_ref() == Some(&minecraft_version));

    // Errors are not cached; an empty list would be.
    if versions.is_empty() && loader != LoaderKind::Vanilla {
        return Err(format!("No {loader} versions found for Minecraft {minecraft_version}"));
    }

    Ok(Versions(versions))
}

/// The complete NeoForge version, e.g. `21.8.15`, taken from the version ID.
pub fn neoforge_version(version: &ProfileVersion) -> Option<&str> {
    version.id.strip_prefix("neoforge-").filter(|_| version.loader == LoaderKind::NeoForge)
}

/// The Minecraft version a complete NeoForge version is for, as Mojang writes it.
///
/// `21.8.15` is for `1.21.8`, `26.1.2.81` for `26.1.2` and `26.1.0.0-alpha.1+snapshot-1` for `26.1-snapshot-1`.
pub fn neoforge_minecraft_version(neoforge_version: &str) -> Option<String> {
    let (version, snapshot) = match neoforge_version.split_once('+') {
        Some((version, snapshot)) => (version, format!("-{snapshot}")),
        None => (neoforge_version, String::new()),
    };
    let parts: Vec<&str> = version.split('.').collect();
    let (major, minor) = (parts.first()?, parts.get(1)?);

    // April fools' versions, such as 0.25w14craftmine.3-beta.
    if *major == "0" {
        return Some(minor.to_string());
    }

    let (mut minecraft, patch) = if major.parse::<u32>().ok()? < 26 {
        (format!("1.{major}"), minor)
    } else {
        (format!("{major}.{minor}"), parts.get(2)?)
    };

    if *patch != "0" {
        minecraft = format!("{minecraft}.{patch}");
    }

    Some(minecraft + &snapshot)
}

pub async fn refresh_versions() -> Result<Versions, String> {
    invalidate_group("loader-versions").await?;
    get_versions().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neoforge_minecraft_versions() {
        for (neoforge, minecraft) in [
            ("21.8.15", "1.21.8"),
            ("21.0.1-beta", "1.21"),
            ("26.1.0.5-beta", "26.1"),
            ("26.1.2.81", "26.1.2"),
            ("26.1.0.0-alpha.1+snapshot-1", "26.1-snapshot-1"),
            ("0.25w14craftmine.3-beta", "25w14craftmine"),
        ] {
            assert_eq!(neoforge_minecraft_version(neoforge).as_deref(), Some(minecraft), "{neoforge}");
        }
    }

    #[test]
    fn neoforge_versions_are_complete() {
        let version = neoforge_profile_version("21.8.15", false).expect("the format is known");

        assert_eq!(version.id, "neoforge-21.8.15");
        assert_eq!(version.minecraft_version.as_deref(), Some("1.21.8"));
        assert_eq!(version.loader_version.as_deref(), Some("21.8.15"));
        assert_eq!(version.stable, Some(true));
        assert_eq!(neoforge_profile_version("21.8.1-beta", false).and_then(|version| version.stable), Some(false));
    }

    #[test]
    fn repairs_saved_neoforge_versions() {
        let correct = neoforge_profile_version("21.8.15", false).expect("the format is known");
        let mut saved = ProfileVersion { minecraft_version: Some("21.8".into()), loader_version: Some("15".into()), ..correct.clone() };

        repair_neoforge_version(&mut saved);

        assert_eq!(saved.minecraft_version, correct.minecraft_version);
        assert_eq!(saved.loader_version, correct.loader_version);
    }

    #[test]
    fn meta_versions_are_named_per_loader() {
        let data = serde_json::json!({ "version": "0.19.5", "stable": true });
        let version = meta_version(LoaderKind::IrisFabric, &data, "26.3").expect("the entry has a version");

        assert_eq!(version.id, "iris-fabric-loader-0.19.5-26.3");
        assert_eq!(version.minecraft_version.as_deref(), Some("26.3"));
        assert_eq!(version.stable, Some(true));
        assert!(meta_version(LoaderKind::Fabric, &serde_json::json!({}), "26.3").is_none());
    }
}
