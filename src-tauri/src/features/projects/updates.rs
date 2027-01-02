//! Finds updates of installed projects, with as few requests as possible.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use api_types::profiles::KableProfile;
use api_types::projects::{KableProject, Project, ProjectType, ProjectVersion, UpdateMap};
use futures::stream::{self, StreamExt, TryStreamExt};

use crate::features::profiles::management::{get_profile, list_profiles};
use crate::features::projects::catalog::{self, Freshness, Requirements};
use crate::features::projects::management::{list_installed_files, InstalledProjectMetadata, SUPPORTED_PROJECT_TYPES};
use crate::features::projects::smart::latest_compatible_version;
use crate::integrations::modrinth::ferinth_client::{self as modrinth, CONCURRENT_REQUESTS};
use crate::system::activity;
use crate::Logger;

/// How long the result of a check is used again.
const CHECK_INTERVAL: Duration = Duration::from_secs(30 * 60);

/// Pause before the check at startup, in which Kable has more important things to load.
const STARTUP_DELAY: Duration = Duration::from_secs(5);

/// Recently played profiles that are checked at startup.
const STARTUP_PROFILES: usize = 3;

/// The last check of one project type in a profile.
struct Check {
    time: Instant,
    /// What was checked. Another Minecraft version or file makes the result useless.
    subject: (Requirements, Vec<InstalledProjectMetadata>),
    updates: Vec<UpdateMap>,
}

/// The lock of an entry is held during its check, so that others wait for that result instead of checking too.
type Checks = HashMap<(String, ProjectType), Arc<tokio::sync::Mutex<Option<Check>>>>;

static CHECKS: Mutex<Option<Checks>> = Mutex::new(None);

/// Finds updates of the enabled projects of one type.
pub async fn check_for_updates(profile: KableProfile, project_type: ProjectType, freshness: Freshness) -> Result<Vec<UpdateMap>, String> {
    let profile = get_profile(&profile.id).await?;
    let enabled = profile.settings.projects(project_type).enabled;

    let mut updates = find_updates(&profile, project_type, freshness).await?;
    updates.retain(|update| enabled.contains(&update.kable_project.filename));

    Logger::debug_global(&format!("Checked for updates: {} updates found", updates.len()), Some(&profile.id));

    Ok(updates)
}

/// Finds the update of one project, whether it's enabled or not.
pub async fn check_for_update(profile: KableProfile, project: KableProject) -> Result<Vec<UpdateMap>, String> {
    let profile = get_profile(&profile.id).await?;

    let mut updates = find_updates(&profile, project.project.project_type, Freshness::Cached).await?;
    updates.retain(|update| update.kable_project.filename == project.filename);

    Ok(updates)
}

/// Finds the newest version that a profile can use, if there is one.
pub async fn get_latest_compatible_version(
    profile: &KableProfile,
    project_id: &str,
    project_type: ProjectType,
) -> Result<Option<ProjectVersion>, String> {
    let project = catalog::get_project_for(project_id, &Requirements::of(profile, project_type)).await?;

    Ok(latest_compatible_version(profile, &project).cloned())
}

/// Checks the profiles that are likely to be opened next, so that their updates are known by then.
pub async fn check_recent_profiles() {
    tokio::time::sleep(STARTUP_DELAY).await;

    let mut profiles = match list_profiles(false).await {
        Ok(profiles) => profiles,
        Err(error) => return Logger::warn_global(&format!("Failed to check for project updates: {error}"), None),
    };
    profiles.sort_by(|a, b| b.metadata.last_used.cmp(&a.metadata.last_used));

    for profile in profiles.iter().take(STARTUP_PROFILES) {
        for project_type in SUPPORTED_PROJECT_TYPES {
            if let Err(error) = find_updates(profile, project_type, Freshness::Cached).await {
                // Without a connection the others fail as well.
                return Logger::debug_global(&format!("Stopped checking for project updates: {error}"), Some(&profile.id));
            }
        }
    }
}

async fn find_updates(profile: &KableProfile, project_type: ProjectType, freshness: Freshness) -> Result<Vec<UpdateMap>, String> {
    let files = list_installed_files(profile, project_type).await?;

    if files.is_empty() {
        return Ok(Vec::new());
    }

    let requirements = Requirements::of(profile, project_type);
    let check = {
        let mut checks = CHECKS.lock().expect("update checks lock poisoned");
        checks.get_or_insert_default().entry((profile.id.clone(), project_type)).or_default().clone()
    };
    let mut check = check.lock().await;
    let subject = (requirements, files);

    if let Some(check) = check.as_ref() {
        if freshness == Freshness::Cached && check.time.elapsed() < CHECK_INTERVAL && check.subject == subject {
            return Ok(check.updates.clone());
        }
    }

    let (requirements, files) = &subject;
    let projects = catalog::restore_projects(files.clone(), Freshness::Cached).await;
    let updates = request_updates(profile, requirements, projects).await?;

    *check = Some(Check { time: Instant::now(), subject, updates: updates.clone() });

    Ok(updates)
}

/// Modrinth's newest version is the one published last, which may not be the one with the highest version number.
/// So it only tells for which projects to look at the versions.
async fn request_updates(
    profile: &KableProfile,
    requirements: &Requirements,
    projects: Vec<KableProject>,
) -> Result<Vec<UpdateMap>, String> {
    let mut by_hash: HashMap<String, KableProject> = HashMap::new();
    let mut without_hash = Vec::new();

    for project in projects {
        match installed_hash(&project) {
            Some(hash) => {
                by_hash.insert(hash, project);
            }
            None => without_hash.push(project),
        }
    }

    activity::phase("Checking for updates");

    let hashes: Vec<String> = by_hash.keys().cloned().collect();
    let latest = modrinth::get_latest_versions(&hashes, &requirements.loaders, requirements.minecraft_version.as_deref()).await?;

    let changed: Vec<_> = by_hash
        .into_iter()
        .filter_map(|(hash, project)| {
            let latest = latest.get(&hash).filter(|latest| latest.id != project.version_id)?;
            Some((project, latest.id.clone()))
        })
        .map(|(project, latest)| async move {
            let details = catalog::get_project_with_update(&project.project.project_id, requirements, &latest).await?;
            activity::done();
            Ok::<_, String>(update_of(profile, project, details))
        })
        .collect();

    // Modrinth has removed these versions. That's no reason to fail, as the project may be gone as well.
    let unknown: Vec<_> = without_hash
        .into_iter()
        .map(|project| async move {
            let details = catalog::get_project_for(&project.project.project_id, requirements).await;
            activity::done();

            match details {
                Ok(details) => update_of(profile, project, details),
                Err(error) => {
                    Logger::debug_global(&format!("Could not check {} for updates: {error}", project.filename), None);
                    None
                }
            }
        })
        .collect();

    activity::plan(changed.len() + unknown.len(), 0);

    let changed: Vec<Option<UpdateMap>> = stream::iter(changed).buffered(CONCURRENT_REQUESTS).try_collect().await?;
    let unknown: Vec<Option<UpdateMap>> = stream::iter(unknown).buffered(CONCURRENT_REQUESTS).collect().await;
    let mut updates: Vec<UpdateMap> = changed.into_iter().chain(unknown).flatten().collect();

    updates.sort_by(|a, b| a.kable_project.filename.cmp(&b.kable_project.filename));

    Ok(updates)
}

fn installed_hash(project: &KableProject) -> Option<String> {
    let files = &project.project.versions.iter().find(|version| version.id == project.version_id)?.files;
    let file = files.iter().find(|file| file.filename == project.filename).or_else(|| files.iter().find(|file| file.primary))?;

    file.hashes.sha1.clone()
}

/// The update, whose project has only the new version, if there is one.
fn update_of(profile: &KableProfile, kable_project: KableProject, project: Project) -> Option<UpdateMap> {
    let latest = latest_compatible_version(profile, &project)?.clone();

    if latest.id == kable_project.version_id {
        return None;
    }

    Some(UpdateMap { kable_project, update: Some(Project { versions: vec![latest], ..project }) })
}
