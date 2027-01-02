use crate::features::projects::smart::normalize_loader;
// Placeholder: mod browser backend - searching, next page, filtering, etc.
use crate::integrations::modrinth::ferinth_client::{search_mods, search_resourcepacks, search_shaderpacks};
use api_types::profiles::KableProfile;
use api_types::projects::{Facet, FacetField, FacetGroup, FacetOperator, ModrinthResults, ProjectSearch, ProjectType};
use kable_macros::persistent_cache;

/// Given an installation search for mods, apply version and loader filters and return the results
pub async fn browse(
    profile: KableProfile,
    search: ProjectSearch,
    smart_filter: bool,
    project_type: ProjectType,
) -> Result<ModrinthResults, String> {
    search_cached(search, project_type, smart_filter, profile.version.loader.to_string(), profile.version.minecraft_version).await
}

#[persistent_cache(parent = "project_searches", ttl_secs = 302400, offline_fallback)]
async fn search_cached(
    mut search: ProjectSearch,
    project_type: ProjectType,
    smart_filter: bool,
    loader: String,
    minecraft_version: Option<String>,
) -> Result<ModrinthResults, String> {
    if smart_filter {
        if project_type == ProjectType::Mod || project_type == ProjectType::Modpack {
            search.facets.push(FacetGroup {
                facets: vec![Facet { field: FacetField::Categories, operator: FacetOperator::Eq, value: normalize_loader(&loader) }],
            });
        }

        if let Some(minecraft_version) = minecraft_version {
            search.facets.push(FacetGroup {
                facets: vec![Facet { field: FacetField::Version, operator: FacetOperator::Eq, value: minecraft_version }],
            });
        }
    }

    match project_type {
        ProjectType::Mod => search_mods(search, false).await,
        ProjectType::Resourcepack => search_resourcepacks(search, false).await,
        ProjectType::Shader => search_shaderpacks(search, false).await,
        _ => Err("Unsupported project type for browsing".to_string()),
    }
}
