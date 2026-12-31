//! Changing the version of a profile's mod loader.
//!
//! Only the loader version can change: the loader itself and the Minecraft version stay the same,
//! as switching those would break the profile's mods and worlds.

use api_types::profiles::{KableProfile, LoaderKind, ProfileVersion};

use super::management;
use crate::{
    features::projects::compatibility::versions::compare_maven,
    integrations::loaders::{get_loader_versions, neoforge_minecraft_version, neoforge_version},
    Logger,
};

/// Lists the loader versions `profile` can switch to, newest first.
///
/// This includes the current version when it's still published, and is empty for vanilla profiles.
///
/// # Errors
/// Fails when the versions can't be fetched.
pub async fn list_loader_versions(profile: &KableProfile) -> Result<Vec<ProfileVersion>, String> {
    let current = &profile.version;

    if current.loader == LoaderKind::Vanilla {
        return Ok(Vec::new());
    }

    let minecraft = current.minecraft_version.clone().ok_or_else(|| format!("Missing Minecraft version for {}", current.id))?;
    let versions = get_loader_versions(current.loader, minecraft).await?.0;

    Ok(alternatives(current, versions))
}

/// Saves an edited profile, allowing its version to change only to another version of the same loader.
///
/// # Errors
/// Fails when the new version isn't one of [`list_loader_versions`], or the profile can't be saved.
pub async fn save_edited_profile(old: KableProfile, mut new: KableProfile) -> Result<KableProfile, String> {
    let current = management::get_profile(&old.id).await?;

    if new.version.id != current.version.id {
        // The listed version is used rather than the received one, so its fields always belong together.
        new.version = list_loader_versions(&current).await?.into_iter().find(|version| version.id == new.version.id).ok_or_else(|| {
            format!("Can't switch from {} to {}: only the loader version can be changed", current.version.id, new.version.id)
        })?;

        Logger::info(&format!("Changing profile {} from {} to {}", current.id, current.version.id, new.version.id), None);
    }

    management::modify_profile(old, new).await
}

/// The entries of `versions` for the same loader and Minecraft version as `current`, newest first.
fn alternatives(current: &ProfileVersion, versions: Vec<ProfileVersion>) -> Vec<ProfileVersion> {
    let minecraft = minecraft_version(current);
    let mut versions: Vec<ProfileVersion> = versions
        .into_iter()
        .filter(|version| version.loader == current.loader && minecraft_version(version) == minecraft)
        .collect();

    versions.sort_by(|a, b| compare_maven(loader_version(b), loader_version(a)));
    versions
}

fn minecraft_version(version: &ProfileVersion) -> Option<String> {
    neoforge_version(version).and_then(neoforge_minecraft_version).or_else(|| version.minecraft_version.clone())
}

fn loader_version(version: &ProfileVersion) -> &str {
    neoforge_version(version).or(version.loader_version.as_deref()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(loader: LoaderKind, id: &str, minecraft: &str, loader_version: &str) -> ProfileVersion {
        ProfileVersion {
            id: id.to_string(),
            display_name: id.to_string(),
            loader,
            minecraft_version: Some(minecraft.to_string()),
            loader_version: Some(loader_version.to_string()),
            version_type: None,
            stable: None,
            release_time: None,
            updated_time: None,
            url: None,
            sha1: None,
            compliance_level: None,
            recommended: None,
        }
    }

    fn fabric(minecraft: &str, loader_version: &str) -> ProfileVersion {
        version(LoaderKind::Fabric, &format!("fabric-loader-{loader_version}-{minecraft}"), minecraft, loader_version)
    }

    fn ids(versions: &[ProfileVersion]) -> Vec<&str> {
        versions.iter().map(|version| version.id.as_str()).collect()
    }

    #[test]
    fn keeps_loader_and_minecraft_version() {
        let versions = vec![
            fabric("26.3", "0.19.5"),
            fabric("26.4", "0.20.1"),
            fabric("26.3", "0.20.0"),
            fabric("26.3", "0.20.0-beta.9"),
            fabric("26.3", "0.20.0-beta.10"),
            version(LoaderKind::Quilt, "quilt-loader-0.30.0-26.3", "26.3", "0.30.0"),
        ];

        assert_eq!(
            ids(&alternatives(&fabric("26.3", "0.19.5"), versions)),
            [
                "fabric-loader-0.20.0-26.3",
                "fabric-loader-0.20.0-beta.10-26.3",
                "fabric-loader-0.20.0-beta.9-26.3",
                "fabric-loader-0.19.5-26.3"
            ]
        );
    }

    #[test]
    fn separates_neoforge_patch_releases() {
        // The catalog lists all of these as Minecraft 26.1.
        let neoforge = |build: &str| version(LoaderKind::NeoForge, &format!("neoforge-26.1.{build}"), "26.1", build);
        let versions = vec![neoforge("1.9"), neoforge("2.9"), neoforge("2.10"), neoforge("2.10-beta"), neoforge("0.5-beta")];

        assert_eq!(ids(&alternatives(&neoforge("2.9"), versions)), ["neoforge-26.1.2.10", "neoforge-26.1.2.10-beta", "neoforge-26.1.2.9"]);
    }
}
