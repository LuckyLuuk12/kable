use crate::features::projects::catalog::{self, restore_projects, Freshness, Requirements};
use crate::features::projects::smart::{is_version_compatible, resolve_version_id};
use crate::features::projects::updates::check_for_updates;
use crate::integrations::modrinth::ferinth_client::{download_project, CONCURRENT_REQUESTS};
use crate::system::{activity, fs, net};
use crate::Logger;

use api_types::profiles::{KableProfile, KableProfileSettings};
use api_types::projects::{KableProject, ProfileProjects, Project, ProjectType};

use futures::stream::{self, StreamExt, TryStreamExt};
use serde::{Deserialize, Serialize};

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

pub(super) const SUPPORTED_PROJECT_TYPES: [ProjectType; 3] = [ProjectType::Mod, ProjectType::Resourcepack, ProjectType::Shader];

/// Metadata files read at the same time.
const CONCURRENT_READS: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledProjectMetadata {
    pub project_id: String,
    pub project_type: ProjectType,
    pub version_id: String,
    pub filename: String,
}

#[derive(Debug, Clone, Deserialize)]
struct LegacyInstalledProjectMetadata {
    project: Project,
    version_id: String,
    filename: String,
}

impl From<LegacyInstalledProjectMetadata> for InstalledProjectMetadata {
    fn from(legacy: LegacyInstalledProjectMetadata) -> Self {
        Self {
            project_id: legacy.project.project_id,
            project_type: legacy.project.project_type,
            version_id: legacy.version_id,
            filename: legacy.filename,
        }
    }
}

pub async fn list_all_projects() -> Result<HashMap<ProjectType, Vec<KableProject>>, String> {
    let mut all_projects = HashMap::new();

    for project_type in SUPPORTED_PROJECT_TYPES {
        all_projects.insert(project_type, list_projects_for_type(project_type).await?);
    }

    Ok(all_projects)
}

pub(super) async fn folder_for_project_type(project_type: ProjectType) -> Result<std::path::PathBuf, String> {
    let projects_dir = fs::projects_dir()?;

    let type_folder_name = match project_type {
        ProjectType::Mod => crate::constants::MODS_DIR,
        ProjectType::Resourcepack => crate::constants::RESOURCEPACKS_DIR,
        ProjectType::Shader => crate::constants::SHADERPACKS_DIR,
        _ => {
            return Err(format!("Unsupported project type: {:?}", project_type));
        }
    };

    Ok(projects_dir.join(type_folder_name))
}

fn remove_project_from_settings(settings: &mut KableProfileSettings, project_type: ProjectType, filename: &str) {
    let mut projects = settings.projects(project_type);
    projects.enabled.remove(filename);
    projects.disabled.remove(filename);
    settings.set_projects(project_type, projects);
}

fn enable_project_in_settings(settings: &mut KableProfileSettings, project_type: ProjectType, filename: &str) {
    let mut projects = settings.projects(project_type);
    projects.enable(filename.to_string());
    settings.set_projects(project_type, projects);
}

async fn find_profile_project_filenames(
    profile: &KableProfile,
    project_type: ProjectType,
    project_id: &str,
) -> Result<Vec<String>, String> {
    let files = list_installed_files(profile, project_type).await?;

    Ok(files.into_iter().filter(|file| file.project_id == project_id).map(|file| file.filename).collect())
}

pub(super) async fn cleanup_unreferenced_project_files(project_type: ProjectType, filenames: &[String]) -> Result<(), String> {
    if filenames.is_empty() {
        return Ok(());
    }

    let all_profiles = crate::features::profiles::management::list_profiles(true).await?;

    let folder = folder_for_project_type(project_type).await?;

    for filename in filenames {
        let still_referenced = all_profiles.iter().any(|profile| {
            profile.settings.projects(project_type).enabled.contains(filename)
                || profile.settings.projects(project_type).disabled.contains(filename)
        });

        if still_referenced {
            continue;
        }

        let project_path = folder.join(filename);
        let metadata_path = project_path.with_extension("json");

        if metadata_path.exists() {
            fs::remove_file(&metadata_path).await?;
        }

        if project_path.exists() {
            fs::remove_file(&project_path).await?;
        }

        Logger::debug_global(format!("Deleted unreferenced project file: {}", filename).as_str(), None);
    }

    Ok(())
}

/// Parses installed project metadata in the current or the legacy format, and
/// returns whether it was the legacy one.
pub(crate) fn parse_installed_project_metadata(json: &[u8]) -> Result<(InstalledProjectMetadata, bool), String> {
    match serde_json::from_slice::<InstalledProjectMetadata>(json) {
        Ok(metadata) => Ok((metadata, false)),
        Err(new_format_error) => serde_json::from_slice::<LegacyInstalledProjectMetadata>(json)
            .map(|legacy| (legacy.into(), true))
            .map_err(|legacy_error| format!("New format: {new_format_error}. Legacy format: {legacy_error}")),
    }
}

pub(crate) async fn read_installed_project_metadata(metadata_path: &Path) -> Result<Option<InstalledProjectMetadata>, String> {
    if !metadata_path.exists() {
        return Ok(None);
    }

    let serialized_metadata = fs::read_str(metadata_path).await?;

    match parse_installed_project_metadata(serialized_metadata.as_bytes())
        .map_err(|error| format!("Failed to parse installed project metadata {}. {error}", metadata_path.display()))?
    {
        (metadata, false) => Ok(Some(metadata)),
        (metadata, true) => {
            let serialized_metadata = serde_json::to_string(&metadata).map_err(|error| error.to_string())?;

            fs::write_str(metadata_path, &serialized_metadata, false).await?;

            Logger::debug_global(format!("Migrated installed project metadata: {}", metadata_path.display()).as_str(), None);

            Ok(Some(metadata))
        }
    }
}

/// Lists the installed files of a profile from local data only.
pub async fn list_profile_project_files(
    profile: &KableProfile,
    enabled: bool,
) -> Result<HashMap<ProjectType, Vec<InstalledProjectMetadata>>, String> {
    let mut result = HashMap::new();

    for project_type in SUPPORTED_PROJECT_TYPES {
        let projects = profile.settings.projects(project_type);
        let filenames = if enabled { projects.enabled } else { projects.disabled };

        result.insert(project_type, read_installed_files(profile, project_type, filenames).await?);
    }

    Ok(result)
}

/// Lists the enabled and disabled files of one project type in a profile, from local data only.
pub(super) async fn list_installed_files(
    profile: &KableProfile,
    project_type: ProjectType,
) -> Result<Vec<InstalledProjectMetadata>, String> {
    let projects = profile.settings.projects(project_type);
    let filenames = projects.enabled.into_iter().chain(projects.disabled).collect();

    read_installed_files(profile, project_type, filenames).await
}

/// Reads the metadata of files in the order of their names, so that errors and the resulting links are deterministic.
async fn read_installed_files(
    profile: &KableProfile,
    project_type: ProjectType,
    filenames: BTreeSet<String>,
) -> Result<Vec<InstalledProjectMetadata>, String> {
    let folder = folder_for_project_type(project_type).await?;

    // Collected first, because the compiler can't prove that a stream with a borrowing closure is `Send`.
    let reads: Vec<_> = filenames
        .into_iter()
        .map(|filename| {
            let path = folder.join(&filename).with_extension("json");
            async move { Ok::<_, String>((read_installed_project_metadata(&path).await?, filename)) }
        })
        .collect();
    let files: Vec<(Option<InstalledProjectMetadata>, String)> = stream::iter(reads).buffered(CONCURRENT_READS).try_collect().await?;

    Ok(files
        .into_iter()
        .filter_map(|(metadata, filename)| {
            // Files such as `a.jar` and `a.zip` share one metadata file.
            let metadata = metadata.filter(|metadata| metadata.filename == filename);

            if metadata.is_none() {
                Logger::warn(&format!("Profile {} refers to {filename}, which is not installed", profile.metadata.name), None);
            }

            metadata
        })
        .collect())
}

/// Reads what is known locally about an installed file.
pub async fn get_installed_file(project_type: ProjectType, filename: &str) -> Result<Option<InstalledProjectMetadata>, String> {
    let type_dir = folder_for_project_type(project_type).await?;

    read_installed_project_metadata(&type_dir.join(filename).with_extension("json")).await
}

/// Lists the projects of a type that are installed in any profile.
async fn list_projects_for_type(project_type: ProjectType) -> Result<Vec<KableProject>, String> {
    let type_dir = folder_for_project_type(project_type).await?;

    if !type_dir.exists() {
        return Ok(Vec::new());
    }

    let mut files = Vec::new();

    for path in fs::read_dir(&type_dir).await? {
        if path.extension().is_some_and(|extension| extension == "json") {
            files.extend(read_installed_project_metadata(&path).await?);
        }
    }

    Ok(restore_projects(files, Freshness::Cached).await)
}

/// Retrieve all enabled and disabled projects using an already-loaded profile.
///
/// The details of all project types are loaded together, so that they need as few requests as possible.
async fn list_profile_projects_with_profile(current_profile: &KableProfile, freshness: Freshness) -> Result<ProfileProjects, String> {
    let mut files = Vec::new();

    for project_type in SUPPORTED_PROJECT_TYPES {
        files.push(list_installed_files(current_profile, project_type).await?);
    }

    let lengths: Vec<usize> = files.iter().map(Vec::len).collect();
    let mut projects = restore_projects(files.into_iter().flatten().collect(), freshness).await.into_iter();
    let mut result = ProfileProjects::default();

    for (project_type, length) in SUPPORTED_PROJECT_TYPES.into_iter().zip(lengths) {
        let enabled_filenames = current_profile.settings.projects(project_type).enabled;
        let (enabled, disabled) = projects.by_ref().take(length).partition(|project| enabled_filenames.contains(&project.filename));

        result.enabled.insert(project_type, enabled);
        result.disabled.insert(project_type, disabled);
    }

    Ok(result)
}

/// Retrieve enabled and disabled projects for a specific profile.
///
/// This is the preferred entry point for loading installed projects in the
/// frontend. It loads the persisted profile once and returns both states.
pub async fn list_profile_projects_with_status(profile: KableProfile, force_refresh: bool) -> Result<ProfileProjects, String> {
    let current_profile = crate::features::profiles::management::get_profile(&profile.id).await?;

    list_profile_projects_with_profile(&current_profile, force_refresh.into()).await
}

/// Retrieve projects using an already-loaded profile.
///
/// Retained for internal callers that need only one enabled state.
async fn list_profile_projects_from_profile(
    current_profile: &KableProfile,
    enabled: bool,
    force_refresh: bool,
) -> Result<HashMap<ProjectType, Vec<KableProject>>, String> {
    let all_projects = list_profile_projects_with_profile(current_profile, force_refresh.into()).await?;

    Ok(if enabled { all_projects.enabled } else { all_projects.disabled })
}

/// List installed projects for a profile.
///
/// Set `force_refresh` to get the project details from Modrinth again.
pub async fn list_profile_projects(
    profile: KableProfile,
    enabled: bool,
    force_refresh: bool,
) -> Result<HashMap<ProjectType, Vec<KableProject>>, String> {
    let current_profile = crate::features::profiles::management::get_profile(&profile.id).await?;

    list_profile_projects_from_profile(&current_profile, enabled, force_refresh).await
}

/// Gets a project from Modrinth with the requested version, or with all versions that a profile can use.
async fn get_project_to_install(
    profile: &KableProfile,
    project_id: &str,
    project_type: ProjectType,
    version_id: Option<&str>,
) -> Result<Project, String> {
    match version_id {
        Some(version_id) => catalog::get_project_with_version(project_id, version_id).await,
        None => catalog::get_project_for(project_id, &Requirements::of(profile, project_type)).await,
    }
}

pub async fn add_project_to_profile(profile: KableProfile, project: Project, version_id: Option<&str>) -> Result<KableProject, String> {
    let current_profile = crate::features::profiles::management::get_profile(&profile.id).await?;
    let project = get_project_to_install(&current_profile, &project.project_id, project.project_type, version_id).await?;

    let resolved_version_id = resolve_version_id(&current_profile, &project, version_id)?.to_string();

    let kable_project = add_project(project, Some(&resolved_version_id)).await?;

    crate::features::profiles::management::modify_current_profile(&current_profile.id, |profile| {
        enable_project_in_settings(&mut profile.settings, kable_project.project.project_type, &kable_project.filename);
    })
    .await?;

    Ok(kable_project)
}

pub async fn add_project(project: Project, version_id: Option<&str>) -> Result<KableProject, String> {
    let folder = folder_for_project_type(project.project_type).await?;

    let filenames = download_project(&project, version_id, folder.clone()).await?;

    let filename = filenames.first().ok_or_else(|| "No files downloaded".to_string())?.to_string();

    let resolved_version_id = version_id
        .or(project.latest_version.as_deref())
        .ok_or_else(|| format!("No version id was associated with project {}", project.project_id))?;

    let metadata = InstalledProjectMetadata {
        project_id: project.project_id.clone(),
        project_type: project.project_type,
        version_id: resolved_version_id.to_string(),
        filename,
    };

    let metadata_path = folder.join(&metadata.filename).with_extension("json");

    let serialized_metadata = serde_json::to_string(&metadata).map_err(|error| error.to_string())?;

    fs::write_str(&metadata_path, &serialized_metadata, false).await?;

    Logger::debug_global(format!("Added project: {}", metadata.filename).as_str(), None);

    Ok(KableProject { project, version_id: metadata.version_id, filename: metadata.filename })
}

pub async fn ensure_profile_projects(profile: KableProfile) -> Result<(), String> {
    for project_type in SUPPORTED_PROJECT_TYPES {
        let current_profile = crate::features::profiles::management::get_profile(&profile.id).await?;

        let enabled_filenames = current_profile.settings.projects(project_type).enabled;

        for filename in enabled_filenames {
            if get_installed_file(project_type, &filename).await?.is_some() {
                continue;
            }

            let project_search = api_types::projects::ProjectSearch { query: Some(filename.clone()), ..Default::default() };

            let results = crate::features::projects::browser::browse(current_profile.clone(), project_search, true, project_type).await?;

            let project =
                results.hits.into_iter().next().ok_or_else(|| format!("No project found for missing installed file {}", filename))?;

            add_project_to_profile(current_profile.clone(), project, None).await?;
        }
    }

    Ok(())
}

pub async fn remove_project(profile: KableProfile, kable_project: KableProject) -> Result<KableProject, String> {
    let current_profile = crate::features::profiles::management::get_profile(&profile.id).await?;

    let project_type = kable_project.project.project_type;
    let project_id = kable_project.project.project_id.clone();

    let mut filenames = find_profile_project_filenames(&current_profile, project_type, &project_id).await?;

    if !filenames.contains(&kable_project.filename) {
        filenames.push(kable_project.filename.clone());
    }

    crate::features::profiles::management::modify_current_profile(&current_profile.id, |profile| {
        for filename in &filenames {
            remove_project_from_settings(&mut profile.settings, project_type, filename);
        }
    })
    .await?;

    cleanup_unreferenced_project_files(project_type, &filenames).await?;

    Logger::debug_global(format!("Removed project {} and {} profile reference(s)", project_id, filenames.len()).as_str(), None);

    Ok(kable_project)
}

pub async fn update_project(profile: KableProfile, kable_project: KableProject, version_id: Option<&str>) -> Result<KableProject, String> {
    let current_profile = crate::features::profiles::management::get_profile(&profile.id).await?;

    Logger::debug_global(
        format!("Updating project: {} to version {:?}", kable_project.filename, version_id).as_str(),
        Some(current_profile.id.as_str()),
    );

    let project =
        get_project_to_install(&current_profile, &kable_project.project.project_id, kable_project.project.project_type, version_id).await?;

    let selected_version_id = resolve_version_id(&current_profile, &project, version_id)?.to_string();

    if selected_version_id == kable_project.version_id {
        return Err(format!("Project {} is already using version {}", kable_project.filename, selected_version_id));
    }

    let project_type = project.project_type;
    let project_id = project.project_id.clone();

    let mut old_filenames = find_profile_project_filenames(&current_profile, project_type, &project_id).await?;

    if !old_filenames.contains(&kable_project.filename) {
        old_filenames.push(kable_project.filename.clone());
    }

    let updated_project = add_project(project, Some(&selected_version_id)).await?;

    let new_filename = updated_project.filename.clone();

    crate::features::profiles::management::modify_current_profile(&current_profile.id, |profile| {
        for old_filename in &old_filenames {
            remove_project_from_settings(&mut profile.settings, project_type, old_filename);
        }

        enable_project_in_settings(&mut profile.settings, project_type, &new_filename);
    })
    .await?;

    let files_to_cleanup = old_filenames.into_iter().filter(|filename| filename != &new_filename).collect::<Vec<_>>();

    cleanup_unreferenced_project_files(project_type, &files_to_cleanup).await?;

    Logger::debug_global(format!("Updated project {} to {}", project_id, new_filename).as_str(), Some(current_profile.id.as_str()));

    Ok(updated_project)
}

pub async fn update_all_projects(profile: KableProfile, project_type: ProjectType) -> Result<Vec<KableProject>, String> {
    let current_profile = crate::features::profiles::management::get_profile(&profile.id).await?;

    activity::phase("Checking for updates");

    let updates = check_for_updates(current_profile.clone(), project_type, Freshness::Cached).await?;

    activity::phase("Installing updates");
    activity::plan(updates.len(), 0);

    let installs: Vec<_> = updates
        .into_iter()
        .map(|update| {
            let profile = current_profile.clone();
            let version_id = update.update.and_then(|project| Some(project.versions.first()?.id.clone()));

            async move { update_project(profile, update.kable_project, version_id.as_deref()).await }
        })
        .collect();

    // Runs all of them, because stopping at the first failure would interrupt others halfway.
    let results: Vec<Result<KableProject, String>> = stream::iter(installs).buffered(net::max_downloads()).collect().await;

    results.into_iter().collect()
}

pub async fn check_incompatible_projects(profile: KableProfile, auto_disable: bool) -> Result<Vec<KableProject>, String> {
    let current_profile = crate::features::profiles::management::get_profile(&profile.id).await?;

    let minecraft_version = current_profile
        .version
        .minecraft_version
        .clone()
        .ok_or_else(|| "Profile version is empty, cannot check for incompatible projects".to_string())?;

    let enabled_projects = list_profile_projects_from_profile(&current_profile, true, false).await?;

    let checks: Vec<_> = enabled_projects
        .into_iter()
        .flat_map(|(project_type, projects)| projects.into_iter().map(move |project| (project_type, project)))
        .map(|(project_type, kable_project)| {
            let profile = &current_profile;

            async move {
                let is_compatible =
                    |project: &Project| project.versions.iter().any(|version| is_version_compatible(profile, version, project_type));

                // The installed version often tells enough.
                if is_compatible(&kable_project.project) {
                    return None;
                }

                match catalog::get_project_for(&kable_project.project.project_id, &Requirements::of(profile, project_type)).await {
                    Ok(project) => Some(kable_project).filter(|_| !is_compatible(&project)),
                    Err(error) => {
                        Logger::warn(&format!("Skipped the compatibility check of {}: {error}", kable_project.filename), None);
                        None
                    }
                }
            }
        })
        .collect();

    let incompatible_projects: Vec<KableProject> =
        stream::iter(checks).buffered(CONCURRENT_REQUESTS).filter_map(|project| async { project }).collect().await;

    if auto_disable {
        for project in &incompatible_projects {
            crate::features::profiles::management::set_project_enabled(&current_profile.id, project.clone(), false).await?;
        }
    }

    Logger::debug_global(
        format!("Checked incompatible projects for Minecraft {}: {} incompatible", minecraft_version, incompatible_projects.len()).as_str(),
        Some(current_profile.id.as_str()),
    );

    Ok(incompatible_projects)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_current_and_legacy_metadata() {
        let metadata = InstalledProjectMetadata {
            project_id: "AANobbMI".to_string(),
            project_type: ProjectType::Mod,
            version_id: "v1".to_string(),
            filename: "sodium.jar".to_string(),
        };
        let legacy = KableProject {
            project: catalog::unavailable_project(&metadata.project_id, metadata.project_type, "Sodium"),
            version_id: metadata.version_id.clone(),
            filename: metadata.filename.clone(),
        };

        for (json, is_legacy) in [(serde_json::to_vec(&metadata).unwrap(), false), (serde_json::to_vec(&legacy).unwrap(), true)] {
            let (parsed, parsed_as_legacy) = parse_installed_project_metadata(&json).unwrap();

            assert_eq!(parsed_as_legacy, is_legacy);
            assert_eq!(serde_json::to_vec(&parsed).unwrap(), serde_json::to_vec(&metadata).unwrap());
        }

        assert!(parse_installed_project_metadata(b"{}").is_err());
    }
}
