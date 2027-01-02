use std::collections::{HashMap, HashSet};

use crate::integrations::modrinth::ferinth_client::CONCURRENT_REQUESTS;
use crate::Logger;

use api_types::profiles::KableProfile;
use api_types::projects::{DependencyType, KableProject, Project, ProjectType, ResolvedDependency, VersionDependency};
use futures::stream::{self, StreamExt};

use crate::features::projects::catalog::{self, Requirements};
use crate::features::projects::management::list_installed_files;
use crate::features::projects::smart::resolve_version_id;

/// A project and the version that is required of it, if any.
type Requested = (String, Option<String>);

/// The non-empty ID in an optional field of Modrinth.
fn id_of(field: &Option<Option<String>>) -> Option<String> {
    field.as_ref().and_then(|value| value.as_deref()).filter(|id| !id.trim().is_empty()).map(str::to_owned)
}

fn is_installable(dependency: &VersionDependency) -> bool {
    !matches!(dependency.dependency_type, DependencyType::Incompatible | DependencyType::Embedded)
}

/// Loads the projects that a version depends on, all at the same time.
async fn load_dependencies(profile: &KableProfile, requested: Vec<Requested>, loaded: &mut HashMap<Requested, Result<Project, String>>) {
    let mut missing: Vec<Requested> = requested.into_iter().filter(|key| !loaded.contains_key(key)).collect();
    missing.sort();
    missing.dedup();

    // One request for everything that can be asked for at once.
    tokio::join!(
        catalog::get_details(missing.iter().map(|(project_id, _)| project_id.clone()).collect(), catalog::Freshness::Cached),
        catalog::get_versions(missing.iter().filter_map(|(_, version_id)| version_id.clone()).collect()),
    );

    // Dependencies are mods for mods; nothing else has any that Kable can install.
    let requirements = &Requirements::of(profile, ProjectType::Mod);
    let requests: Vec<_> = missing
        .into_iter()
        .map(|(project_id, version_id)| async move {
            let project = match &version_id {
                Some(version_id) => catalog::get_project_with_version(&project_id, version_id).await,
                None => catalog::get_project_for(&project_id, requirements).await,
            };

            ((project_id, version_id), project)
        })
        .collect();

    loaded.extend(stream::iter(requests).buffer_unordered(CONCURRENT_REQUESTS).collect::<Vec<_>>().await);
}

/// Resolve a project's dependencies recursively without installing anything.
///
/// The root version is already an explicit user selection, so compatibility
/// metadata must not prevent dependency resolution for that version.
///
/// Dependencies with an exact version ID use that exact version. Dependencies
/// without an exact version ID select the latest version compatible with the
/// profile.
///
/// Dependencies that already exist in the profile are excluded regardless
/// of whether they are enabled or disabled. Project identity is determined
/// by `(ProjectType, project_id)`, never by filename or version.
pub async fn resolve_project_dependencies(
    profile: KableProfile,
    project: Project,
    version_id: &str,
) -> Result<Vec<ResolvedDependency>, String> {
    let current_profile = crate::features::profiles::management::get_profile(&profile.id).await?;

    let project = catalog::get_project_with_version(&project.project_id, version_id).await?;

    type VersionKey = (String, String);

    struct DependencyNode {
        project: KableProject,
        dependency_type: DependencyType,
        children: Vec<usize>,
    }

    struct WorkItem {
        project: Project,
        version_id: String,
        parent_node: Option<usize>,
        ancestry: HashSet<VersionKey>,
    }

    // Build a set of all projects already referenced by this profile.
    // Include disabled projects so they are not offered as new dependencies.
    let mut existing_projects: HashSet<String> = HashSet::new();

    for project_type in [ProjectType::Mod, ProjectType::Resourcepack, ProjectType::Shader] {
        let files = list_installed_files(&current_profile, project_type).await?;
        existing_projects.extend(files.into_iter().map(|file| file.project_id));
    }

    let root_key = (project.project_id.clone(), version_id.to_string());
    let mut root_ancestry = HashSet::new();
    root_ancestry.insert(root_key);

    let mut pending =
        vec![WorkItem { project: project.clone(), version_id: version_id.to_string(), parent_node: None, ancestry: root_ancestry }];

    let mut loaded: HashMap<Requested, Result<Project, String>> = HashMap::new();

    let mut selected_versions: HashMap<String, String> = HashMap::new();
    selected_versions.insert(project.project_id.clone(), version_id.to_string());

    let mut nodes: Vec<DependencyNode> = Vec::new();
    let mut root_nodes: Vec<usize> = Vec::new();

    while let Some(work) = pending.pop() {
        let parent_version = work.project.versions.iter().find(|version| version.id == work.version_id).ok_or_else(|| {
            format!("Version {} was not found while resolving dependencies for {}", work.version_id, work.project.project_id)
        })?;

        let dependencies: Vec<VersionDependency> =
            parent_version.dependencies.iter().flatten().filter(|dependency| is_installable(dependency)).cloned().collect();

        // Some dependencies specify only a version ID. Resolve its
        // project ID before checking whether the profile already has it.
        let bare_versions: Vec<String> = dependencies
            .iter()
            .filter(|dependency| id_of(&dependency.project_id).is_none())
            .filter_map(|dependency| id_of(&dependency.version_id))
            .collect();
        let (versions, error) = catalog::get_versions(bare_versions.clone()).await;

        if let Some(missing) = bare_versions.iter().find(|id| !versions.contains_key(*id)) {
            return Err(error.unwrap_or_else(|| {
                format!("Dependency version {} required by {} was not found on Modrinth", missing, work.project.title)
            }));
        }

        // An existing project satisfies the dependency regardless of
        // enabled state or installed version.
        let dependencies: Vec<(DependencyType, String, Option<String>)> = dependencies
            .into_iter()
            .filter_map(|dependency| {
                let version_id = id_of(&dependency.version_id);
                let project_id = id_of(&dependency.project_id).or_else(|| Some(versions.get(version_id.as_ref()?)?.project_id.clone()))?;

                Some((dependency.dependency_type, project_id, version_id))
            })
            .filter(|(_, project_id, _)| !existing_projects.contains(project_id))
            .collect();

        let requested = dependencies.iter().map(|(_, project_id, version_id)| (project_id.clone(), version_id.clone())).collect();
        load_dependencies(&current_profile, requested, &mut loaded).await;

        for (dependency_type, dependency_project_id, dependency_version_id) in dependencies {
            let dependency_project = match &loaded[&(dependency_project_id.clone(), dependency_version_id.clone())] {
                Ok(project) => project.clone(),
                Err(error) => {
                    return Err(format!(
                        "Failed to fetch dependency project {} required by {}: {}",
                        dependency_project_id, work.project.title, error
                    ));
                }
            };

            // Exact dependency versions are explicit requirements from the
            // parent version. Dependencies without an exact version ID use
            // the latest compatible version through resolve_version_id().
            let selected_version_id = match resolve_version_id(&current_profile, &dependency_project, dependency_version_id.as_deref()) {
                Ok(version_id) => version_id.to_string(),

                Err(err) if dependency_type == DependencyType::Optional => {
                    Logger::debug_global(
                        &format!(
                            "Skipping unavailable optional dependency {} ({}) required by {}: {}",
                            dependency_project.title, dependency_project.project_id, work.project.title, err,
                        ),
                        Some(current_profile.id.as_str()),
                    );

                    continue;
                }

                Err(err) => {
                    return Err(format!(
                        "Failed to resolve {} dependency {} required by {}: {}",
                        match dependency_type {
                            DependencyType::Required => "required",
                            DependencyType::Other => "unknown-type",
                            _ => "other",
                        },
                        dependency_project.title,
                        work.project.title,
                        err,
                    ));
                }
            };

            // Reject conflicting version requirements reached through
            // different dependency branches.
            if let Some(existing_version_id) = selected_versions.get(&dependency_project_id) {
                if existing_version_id != &selected_version_id {
                    return Err(format!(
                        "Conflicting dependency versions for project {}: {} and {}",
                        dependency_project.title, existing_version_id, selected_version_id
                    ));
                }
            } else {
                selected_versions.insert(dependency_project_id.clone(), selected_version_id.clone());
            }

            let selected_version =
                dependency_project.versions.iter().find(|version| version.id == selected_version_id).ok_or_else(|| {
                    format!("Selected version {} was not found for dependency {}", selected_version_id, dependency_project.title)
                })?;

            let primary_files: Vec<_> = selected_version.files.iter().filter(|file| file.primary).collect();

            if primary_files.len() != 1 {
                return Err(format!(
                    "Version {} of dependency {} must have exactly one primary file; found {}",
                    selected_version.version_number,
                    dependency_project.title,
                    primary_files.len()
                ));
            }

            let candidate = KableProject {
                project: dependency_project.clone(),
                version_id: selected_version_id.clone(),
                filename: primary_files[0].filename.clone(),
            };

            let node_index = nodes.len();

            nodes.push(DependencyNode { project: candidate, dependency_type, children: Vec::new() });

            if let Some(parent_index) = work.parent_node {
                nodes[parent_index].children.push(node_index);
            } else {
                root_nodes.push(node_index);
            }

            let child_key = (dependency_project_id, selected_version_id.clone());

            if work.ancestry.contains(&child_key) {
                Logger::debug_global(
                    &format!(
                        "Detected dependency cycle at {} version {}; stopping expansion of this branch",
                        dependency_project.title, selected_version_id
                    ),
                    Some(current_profile.id.as_str()),
                );

                continue;
            }

            let mut child_ancestry = work.ancestry.clone();
            child_ancestry.insert(child_key);

            pending.push(WorkItem {
                project: dependency_project,
                version_id: selected_version_id,
                parent_node: Some(node_index),
                ancestry: child_ancestry,
            });
        }
    }

    fn build_tree(index: usize, nodes: &[DependencyNode]) -> ResolvedDependency {
        let node = &nodes[index];

        ResolvedDependency {
            project: node.project.clone(),
            dependency_type: node.dependency_type,
            dependencies: node.children.iter().map(|&child_index| build_tree(child_index, nodes)).collect(),
        }
    }

    let resolved_projects = root_nodes.iter().map(|&index| build_tree(index, &nodes)).collect::<Vec<_>>();

    Logger::debug_global(
        &format!(
            "Resolved {} top-level dependencies ({} dependency occurrences) for project {} version {}",
            resolved_projects.len(),
            nodes.len(),
            project.title,
            version_id
        ),
        Some(current_profile.id.as_str()),
    );

    Ok(resolved_projects)
}
