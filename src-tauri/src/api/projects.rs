use std::collections::HashMap;
use std::future::Future;

use api_types::{
    profiles::KableProfile,
    projects::{
        CompatibilityChange, CompatibilityReport, KableProject, ModrinthResults, ProfileProjects, Project, ProjectSearch, ProjectType,
        ProjectVersion, ResolvedDependency, UpdateMap,
    },
};

use crate::features::projects::{browser, catalog, compatibility, dependencies, liked, management, updates};
use crate::system::activity;

#[tauri::command]
#[specta::specta]
pub async fn browse(
    profile: KableProfile,
    search: ProjectSearch,
    smart_filter: bool,
    project_type: ProjectType,
) -> Result<ModrinthResults, String> {
    browser::browse(profile, search, smart_filter, project_type).await
}

#[tauri::command]
#[specta::specta]
pub async fn list_profile_projects(
    profile: KableProfile,
    enabled: bool,
    force_refresh: bool,
) -> Result<HashMap<ProjectType, Vec<KableProject>>, String> {
    management::list_profile_projects(profile, enabled, force_refresh).await
}

#[tauri::command]
#[specta::specta]
pub async fn remove_project(profile: KableProfile, kable_project: KableProject) -> Result<KableProject, String> {
    management::remove_project(profile, kable_project).await
}

#[tauri::command]
#[specta::specta]
pub async fn add_project_to_profile(profile: KableProfile, project: Project, version_id: Option<&str>) -> Result<KableProject, String> {
    let title = format!("Installing {}", project.title);
    activity::run(title, management::add_project_to_profile(profile, project, version_id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn check_for_update(kable_profile: KableProfile, kable_project: KableProject) -> Result<Vec<UpdateMap>, String> {
    updates::check_for_update(kable_profile, kable_project).await
}

#[tauri::command]
#[specta::specta]
pub async fn check_for_updates(profile: KableProfile, project_type: ProjectType, force_refresh: bool) -> Result<Vec<UpdateMap>, String> {
    let title = format!("Checking {} for updates", profile.metadata.name);
    let check = updates::check_for_updates(profile, project_type, force_refresh.into());

    run_if(force_refresh, title, check).await
}

/// Gets every version of a project, newest first. Projects in lists have only their installed version.
#[tauri::command]
#[specta::specta]
pub async fn get_project_versions(project_id: String) -> Result<Vec<ProjectVersion>, String> {
    catalog::get_all_versions(project_id).await
}

/// Finds the newest version of a project that a profile can use.
#[tauri::command]
#[specta::specta]
pub async fn get_latest_compatible_version(
    profile: KableProfile,
    project_id: String,
    project_type: ProjectType,
) -> Result<Option<ProjectVersion>, String> {
    updates::get_latest_compatible_version(&profile, &project_id, project_type).await
}

#[tauri::command]
#[specta::specta]
pub async fn update_project(profile: KableProfile, kable_project: KableProject, version_id: Option<&str>) -> Result<KableProject, String> {
    let title = format!("Updating {}", kable_project.project.title);
    activity::run(title, management::update_project(profile, kable_project, version_id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn update_all_projects(profile: KableProfile, project_type: ProjectType) -> Result<Vec<KableProject>, String> {
    let title = format!("Updating projects of {}", profile.metadata.name);
    activity::run(title, management::update_all_projects(profile, project_type)).await
}

#[tauri::command]
#[specta::specta]
pub async fn check_mod_compatibility(profile: KableProfile) -> Result<CompatibilityReport, String> {
    let title = format!("Validating mods of {}", profile.metadata.name);
    activity::run(title, compatibility::check_compatibility(profile)).await
}

#[tauri::command]
#[specta::specta]
pub async fn apply_compatibility_changes(profile: KableProfile, changes: Vec<CompatibilityChange>) -> Result<(), String> {
    let title = format!("Fixing mods of {}", profile.metadata.name);
    activity::run(title, compatibility::apply_compatibility_changes(profile, changes)).await
}

#[tauri::command]
#[specta::specta]
pub async fn get_modrinth_categories() -> Result<Vec<String>, String> {
    crate::integrations::modrinth::ferinth_client::get_categories().await
}

#[tauri::command]
#[specta::specta]
pub async fn get_modrinth_loaders() -> Result<Vec<String>, String> {
    crate::integrations::modrinth::ferinth_client::get_loaders().await
}

#[tauri::command]
#[specta::specta]
pub async fn get_modrinth_game_versions() -> Result<Vec<String>, String> {
    crate::integrations::modrinth::ferinth_client::get_game_versions().await
}

#[tauri::command]
#[specta::specta]
pub async fn get_modrinth_project_types() -> Result<Vec<String>, String> {
    crate::integrations::modrinth::ferinth_client::get_project_types().await
}

#[tauri::command]
#[specta::specta]
pub async fn get_modrinth_side_types() -> Result<Vec<String>, String> {
    crate::integrations::modrinth::ferinth_client::get_side_types().await
}

#[tauri::command]
#[specta::specta]
pub async fn resolve_project_dependencies(
    profile: KableProfile,
    project: Project,
    version_id: &str,
) -> Result<Vec<ResolvedDependency>, String> {
    let title = format!("Looking up what {} needs", project.title);
    activity::run(title, dependencies::resolve_project_dependencies(profile, project, version_id)).await
}

#[tauri::command]
#[specta::specta]
pub async fn list_profile_projects_with_status(profile: KableProfile, force_refresh: bool) -> Result<ProfileProjects, String> {
    let title = format!("Refreshing projects of {}", profile.metadata.name);

    run_if(force_refresh, title, management::list_profile_projects_with_status(profile, force_refresh)).await
}

#[tauri::command]
#[specta::specta]
pub async fn list_liked_projects() -> Result<Vec<Project>, String> {
    liked::list_liked_projects().await
}

#[tauri::command(async)]
#[specta::specta]
pub fn like_project(project_id: String, project_type: ProjectType) -> Result<bool, String> {
    liked::like_project(project_id, project_type)
}

#[tauri::command(async)]
#[specta::specta]
pub fn unlike_project(project_id: String, project_type: ProjectType) -> Result<bool, String> {
    liked::unlike_project(&project_id, project_type)
}

#[tauri::command(async)]
#[specta::specta]
pub fn toggle_like(project_id: String, project_type: ProjectType) -> Result<bool, String> {
    liked::toggle_like(project_id, project_type)
}

/// Shows an operation as an activity if the user asked for it. Kable also does these by itself, in the background.
async fn run_if<T>(is_requested: bool, title: String, operation: impl Future<Output = Result<T, String>>) -> Result<T, String> {
    if is_requested {
        activity::run(title, operation).await
    } else {
        operation.await
    }
}
