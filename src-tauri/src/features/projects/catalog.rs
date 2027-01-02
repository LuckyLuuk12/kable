//! What Kable knows about projects on Modrinth.
//!
//! It's kept apart by how often it changes, so that lists need little data and no waiting:
//!
//! - **Details**, such as the title and icon, are shown from the disk right away and renewed in the background.
//! - **Installed versions** never change, so they are kept for good.
//! - **Lists of versions** are large and outdated soon, so they are only loaded where they are needed.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use api_types::profiles::KableProfile;
use api_types::projects::{ClientSide, KableProject, Project, ProjectType, ProjectVersion, ServerSide};
use futures::stream::{self, StreamExt};
use kable_macros::persistent_cache;
use tauri::Emitter;

use crate::features::projects::management::InstalledProjectMetadata;
use crate::features::projects::smart::normalize_loader;
use crate::integrations::modrinth::ferinth_client as modrinth;
use crate::system::cache::{self, StoredEntry};
use crate::Logger;

const DETAILS_NAMESPACE: &str = "project_details";
const VERSIONS_NAMESPACE: &str = "project_versions";

/// After this, details are renewed in the background.
const DETAILS_TTL_SECS: u64 = 24 * 60 * 60;

/// Pause before asking again for something Modrinth didn't have or that couldn't be renewed.
const RETRY_PAUSE: Duration = Duration::from_secs(10 * 60);

/// Cache files read at the same time.
const CONCURRENT_READS: usize = 32;

/// Tells the UI that details of installed or liked projects were renewed.
const PROJECTS_UPDATED_EVENT: &str = "projects-updated";

/// Caches of earlier versions of Kable for projects and search results. They had every version of every project in them.
const OLD_NAMESPACES: [&str; 2] = ["installed_projects", "projects"];

/// Project and version IDs that were asked for lately.
static ATTEMPTS: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freshness {
    /// Use what is known, and renew it in the background when it's old.
    Cached,
    /// Ask Modrinth again. What is known is only used when that fails.
    Latest,
}

impl From<bool> for Freshness {
    /// From the `force_refresh` of commands.
    fn from(force_refresh: bool) -> Self {
        if force_refresh {
            Self::Latest
        } else {
            Self::Cached
        }
    }
}

/// Gets the details of projects by their IDs, and why some may be missing.
///
/// Everything unknown is requested at once. The details have no versions.
pub async fn get_details(mut project_ids: Vec<String>, freshness: Freshness) -> (HashMap<String, Project>, Option<String>) {
    project_ids.sort();
    project_ids.dedup();

    let known: HashMap<String, StoredEntry<Project>> = read_entries(DETAILS_NAMESPACE, &project_ids).await;
    let wanted: Vec<String> = match freshness {
        Freshness::Latest => project_ids,
        Freshness::Cached => project_ids.into_iter().filter(|id| !known.contains_key(id) && !was_attempted(id)).collect(),
    };

    let (fetched, error) = match fetch_details(&wanted, &known).await {
        Ok(projects) => (projects, None),
        Err(error) => {
            Logger::warn_global(&error, None);
            (HashMap::new(), Some(error))
        }
    };

    if freshness == Freshness::Cached {
        renew_in_background(known.iter().filter(|(_, entry)| entry.is_expired).map(|(id, entry)| (id.clone(), entry.clone())).collect());
    }

    let mut details: HashMap<String, Project> = known.into_iter().map(|(id, entry)| (id, entry.value)).collect();
    details.extend(fetched);

    (details, error)
}

async fn read_entries<T: serde::de::DeserializeOwned + Send>(namespace: &'static str, ids: &[String]) -> HashMap<String, StoredEntry<T>> {
    // Collected first, because the compiler can't prove that a stream with a borrowing closure is `Send`.
    let reads: Vec<_> = ids
        .iter()
        .cloned()
        .map(|id| async move {
            let entry = cache::read_entry::<T>(namespace, namespace, &id).await?;
            Some((id, entry))
        })
        .collect();

    stream::iter(reads).buffer_unordered(CONCURRENT_READS).filter_map(|entry| async { entry }).collect().await
}

/// Requests and saves details. Projects that Modrinth no longer has keep the details in `known`.
async fn fetch_details(project_ids: &[String], known: &HashMap<String, StoredEntry<Project>>) -> Result<HashMap<String, Project>, String> {
    if project_ids.is_empty() {
        return Ok(HashMap::new());
    }

    let mut projects: HashMap<String, Project> =
        modrinth::get_projects(project_ids).await?.into_iter().map(|project| (project.project_id.clone(), project)).collect();

    for id in project_ids {
        if projects.contains_key(id) {
            continue;
        }

        match known.get(id) {
            Some(entry) => {
                projects.insert(id.clone(), entry.value.clone());
            }
            None => mark_attempted(id),
        }
    }

    for (id, project) in &projects {
        cache::store_entry(DETAILS_NAMESPACE, DETAILS_NAMESPACE, id, project, Some(DETAILS_TTL_SECS)).await;
    }

    remove_old_caches().await;

    Ok(projects)
}

/// Removes the caches of earlier versions of Kable, once there is something to replace them.
async fn remove_old_caches() {
    static REMOVED: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();

    REMOVED
        .get_or_init(|| async {
            for namespace in OLD_NAMESPACES {
                if let Err(error) = cache::invalidate_group(namespace).await {
                    Logger::warn_global(&format!("Failed to remove the old cache {namespace}: {error}"), None);
                }
            }
        })
        .await;
}

fn renew_in_background(mut outdated: HashMap<String, StoredEntry<Project>>) {
    outdated.retain(|id, _| !was_attempted(id));

    if outdated.is_empty() {
        return;
    }

    // Also prevents renewing the same details twice at the same time.
    outdated.keys().for_each(|id| mark_attempted(id));

    tokio::spawn(async move {
        let ids: Vec<String> = outdated.keys().cloned().collect();

        match fetch_details(&ids, &outdated).await {
            Ok(projects) => {
                let has_changes = projects.iter().any(|(id, project)| outdated.get(id).is_none_or(|entry| entry.value != *project));

                if let (true, Ok(app)) = (has_changes, crate::app_handle()) {
                    let _ = app.emit(PROJECTS_UPDATED_EVENT, ());
                }
            }
            Err(error) => Logger::debug_global(&format!("Kept the known project details: {error}"), None),
        }
    });
}

fn was_attempted(id: &str) -> bool {
    let attempts = ATTEMPTS.lock().expect("attempts lock poisoned");

    attempts.as_ref().and_then(|attempts| attempts.get(id)).is_some_and(|attempt| attempt.elapsed() < RETRY_PAUSE)
}

fn mark_attempted(id: &str) {
    ATTEMPTS.lock().expect("attempts lock poisoned").get_or_insert_default().insert(id.to_string(), Instant::now());
}

/// Gets versions by their IDs, without changelogs, and why some may be missing.
pub async fn get_versions(mut version_ids: Vec<String>) -> (HashMap<String, ProjectVersion>, Option<String>) {
    version_ids.sort();
    version_ids.dedup();

    let known: HashMap<String, StoredEntry<ProjectVersion>> = read_entries(VERSIONS_NAMESPACE, &version_ids).await;
    let mut versions: HashMap<String, ProjectVersion> = known.into_iter().map(|(id, entry)| (id, entry.value)).collect();
    let missing: Vec<String> = version_ids.into_iter().filter(|id| !versions.contains_key(id) && !was_attempted(id)).collect();

    if missing.is_empty() {
        return (versions, None);
    }

    let fetched = match modrinth::get_version_data(missing.clone()).await {
        Ok(fetched) => without_changelogs(fetched),
        Err(error) => {
            Logger::warn_global(&error, None);
            return (versions, Some(error));
        }
    };

    for version in fetched {
        cache::store_entry(VERSIONS_NAMESPACE, VERSIONS_NAMESPACE, &version.id, &version, None).await;
        versions.insert(version.id.clone(), version);
    }

    missing.iter().filter(|id| !versions.contains_key(*id)).for_each(|id| mark_attempted(id));

    (versions, None)
}

fn without_changelogs(mut versions: Vec<ProjectVersion>) -> Vec<ProjectVersion> {
    versions.iter_mut().for_each(|version| version.changelog = None);
    versions
}

/// Gets every version of a project, for views that show them all.
#[persistent_cache(parent = "project_versions", ttl_secs = 3600, offline_fallback)]
pub async fn get_all_versions(project_id: String) -> Result<Vec<ProjectVersion>, String> {
    modrinth::get_project_versions(&project_id).await
}

#[persistent_cache(parent = "project_versions", ttl_secs = 3600, offline_fallback)]
async fn get_matching_versions(
    project_id: String,
    loaders: Vec<String>,
    minecraft_version: Option<String>,
) -> Result<Vec<ProjectVersion>, String> {
    modrinth::get_matching_versions(&project_id, &loaders, minecraft_version.as_deref()).await.map(without_changelogs)
}

/// What a version has to support to be usable in a profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Requirements {
    /// Any of these. Empty when the loader doesn't matter.
    pub loaders: Vec<String>,
    pub minecraft_version: Option<String>,
}

impl Requirements {
    pub fn of(profile: &KableProfile, project_type: ProjectType) -> Self {
        let needs_loader = matches!(project_type, ProjectType::Mod | ProjectType::Modpack);

        Self {
            loaders: needs_loader.then(|| normalize_loader(&profile.version.loader.to_string())).into_iter().collect(),
            minecraft_version: profile.version.minecraft_version.clone(),
        }
    }
}

/// Gets a project with only the versions that meet the requirements.
pub async fn get_project_for(project_id: &str, requirements: &Requirements) -> Result<Project, String> {
    let (project, versions) = tokio::join!(
        get_project_details(project_id),
        get_matching_versions(project_id.to_string(), requirements.loaders.clone(), requirements.minecraft_version.clone())
    );

    Ok(Project { versions: versions?, ..project? })
}

/// Like [`get_project_for`], but asks again when the known versions don't have `version_id` yet.
pub async fn get_project_with_update(project_id: &str, requirements: &Requirements, version_id: &str) -> Result<Project, String> {
    let project = get_project_for(project_id, requirements).await?;

    if project.versions.iter().any(|version| version.id == version_id) {
        return Ok(project);
    }

    let args = (project_id.to_string(), requirements.loaders.clone(), requirements.minecraft_version.clone());
    cache::invalidate("project_versions", "get_matching_versions", &args).await?;

    get_project_for(project_id, requirements).await
}

/// Gets a project with only the given version.
pub async fn get_project_with_version(project_id: &str, version_id: &str) -> Result<Project, String> {
    let (project, (mut versions, error)) = tokio::join!(get_project_details(project_id), get_versions(vec![version_id.to_string()]));
    let project = project?;
    let version = versions
        .remove(version_id)
        .filter(|version| version.project_id == project.project_id)
        .ok_or_else(|| error.unwrap_or_else(|| format!("Version {version_id} of {} was not found on Modrinth", project.title)))?;

    Ok(Project { versions: vec![version], ..project })
}

async fn get_project_details(project_id: &str) -> Result<Project, String> {
    let (mut details, error) = get_details(vec![project_id.to_string()], Freshness::Cached).await;

    details
        .remove(project_id)
        .ok_or_else(|| error.unwrap_or_else(|| format!("Project {project_id} was not found on Modrinth")))
}

/// Restores the projects of installed files, each with only its installed version.
///
/// When Modrinth can't provide a project (offline, or it was removed), the
/// installed file is still listed, with the little that is known locally.
pub async fn restore_projects(files: Vec<InstalledProjectMetadata>, freshness: Freshness) -> Vec<KableProject> {
    let project_ids = files.iter().map(|file| file.project_id.clone()).collect();
    let version_ids = files.iter().map(|file| file.version_id.clone()).collect();
    let ((details, _), (versions, _)) = tokio::join!(get_details(project_ids, freshness), get_versions(version_ids));

    files
        .into_iter()
        .map(|file| {
            let mut project = details
                .get(&file.project_id)
                .cloned()
                .unwrap_or_else(|| unavailable_project(&file.project_id, file.project_type, &file.filename));
            project.versions = versions.get(&file.version_id).cloned().into_iter().collect();

            KableProject { project, version_id: file.version_id, filename: file.filename }
        })
        .collect()
}

/// A project without details.
pub fn unavailable_project(project_id: &str, project_type: ProjectType, title: &str) -> Project {
    Project {
        slug: project_id.to_string(),
        title: title.to_string(),
        description: "Project details are currently unavailable".to_string(),
        categories: None,
        client_side: ClientSide::Optional,
        server_side: ServerSide::Optional,
        project_type,
        downloads: 0,
        icon_url: None,
        color: None,
        thread_id: None,
        monetization_status: None,
        project_id: project_id.to_string(),
        game_versions: Vec::new(),
        loaders: Vec::new(),
        author: String::new(),
        display_categories: None,
        versions: Vec::new(),
        follows: 0,
        date_created: String::new(),
        date_modified: String::new(),
        latest_version: None,
        license: String::new(),
        gallery: Vec::new(),
        featured_gallery: None,
    }
}

#[cfg(test)]
mod tests {
    use api_types::profiles::LoaderKind;

    use super::*;
    use crate::tests::test_profile;

    #[test]
    fn only_mods_and_modpacks_need_the_loader() {
        let mut profile = test_profile("requirements");
        profile.version.loader = LoaderKind::IrisFabric;
        profile.version.minecraft_version = Some("1.21.1".to_string());

        let mods = Requirements::of(&profile, ProjectType::Mod);
        let shaders = Requirements::of(&profile, ProjectType::Shader);

        assert_eq!(mods.loaders, ["fabric"]);
        assert!(shaders.loaders.is_empty());
        assert_eq!(shaders.minecraft_version.as_deref(), Some("1.21.1"));
    }
}
