use std::{
    collections::{HashMap, HashSet},
    future::Future,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::Duration,
};

use ferinth::{
    structures::{
        project::ProjectType as FerinthProjectType,
        search::{Facet as FerinthFacet, Sort as FerinthSort},
        version::{
            AdditionalFileType as FerinthFileType, Dependency as FerinthDependency, DependencyType as FerinthDependencyType,
            LatestVersionBody, RequestedStatus as FerinthRequestedStatus, Status as FerinthStatus, Version as FerinthVersion,
            VersionFile as FerinthVersionFile, VersionType as FerinthVersionType,
        },
    },
    Ferinth,
};
use futures::{future::join_all, stream, StreamExt, TryStreamExt};
use kable_macros::persistent_cache;
use tokio::{
    sync::{Mutex, Semaphore},
    time::Instant,
};

use crate::{
    system::{download::FileDownload, net},
    Logger,
};
use api_types::projects::{
    ClientSide, DependencyType, Facet, FacetField, FacetGroup, FacetOperator, FileType, ModrinthResults, Project, ProjectSearch,
    ProjectType, ProjectVersion, SearchIndex, ServerSide, Status, VersionDependency, VersionFile, VersionFileHashes, VersionType,
};

/// Simultaneous requests to Modrinth.
pub const CONCURRENT_REQUESTS: usize = 8;

/// The most items to ask for in one request.
const BULK_SIZE: usize = 100;

/// How often a request is repeated after Modrinth asked to slow down.
const MAX_RATE_LIMIT_RETRIES: usize = 2;

/// The longest pause Modrinth can ask for, as its limit is per minute.
const MAX_RATE_LIMIT_PAUSE_SECS: u64 = 60;

/// The Modrinth library has no timeouts of its own.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// Shared by all requests, so that connections are reused.
static CLIENT: LazyLock<Ferinth<()>> =
    LazyLock::new(|| Ferinth::<()>::new("Kable", Some(env!("CARGO_PKG_VERSION")), Some("https://kable.kablan.nl")));

static REQUEST_SLOTS: Semaphore = Semaphore::const_new(CONCURRENT_REQUESTS);

/// When Modrinth accepts requests again.
static PAUSED_UNTIL: Mutex<Option<Instant>> = Mutex::const_new(None);

fn client() -> &'static Ferinth<()> {
    &CLIENT
}

/// Sends a request within the limits of the user and of Modrinth. Use it for every request.
async fn call<T, F>(request: impl Fn() -> F) -> ferinth::Result<T>
where
    F: Future<Output = ferinth::Result<T>>,
{
    let mut retries = 0;

    loop {
        let pause = *PAUSED_UNTIL.lock().await;

        if let Some(until) = pause {
            tokio::time::sleep_until(until).await;
        }

        let result = {
            let _slot = REQUEST_SLOTS.acquire().await.expect("the request slots are never closed");
            net::pace_request().await;

            request().await
        };

        match result {
            Err(ferinth::Error::RateLimitExceeded(seconds)) if retries < MAX_RATE_LIMIT_RETRIES => {
                let pause = Duration::from_secs((seconds as u64).clamp(1, MAX_RATE_LIMIT_PAUSE_SECS));

                Logger::debug_global(&format!("Modrinth asks to wait {} s", pause.as_secs()), None);
                *PAUSED_UNTIL.lock().await = Some(Instant::now() + pause);
                retries += 1;
            }
            result => return result,
        }
    }
}

/// Like [`call`], with an error message that says what failed.
async fn request<T, F>(what: impl std::fmt::Display, request: impl Fn() -> F) -> Result<T, String>
where
    F: Future<Output = ferinth::Result<T>>,
{
    let retry_time = Duration::from_secs(MAX_RATE_LIMIT_PAUSE_SECS * MAX_RATE_LIMIT_RETRIES as u64);

    match tokio::time::timeout(REQUEST_TIMEOUT + retry_time, call(request)).await {
        Ok(result) => result.map_err(|error| format!("Failed to get {what} from Modrinth: {error}")),
        Err(_) => Err(format!("Failed to get {what} from Modrinth: no answer")),
    }
}

fn convert_facet(facet: &Facet) -> Option<FerinthFacet> {
    let operation = match facet.operator {
        FacetOperator::Eq => ":",
        FacetOperator::NotEq => "!=",
        FacetOperator::Greater => ">",
        FacetOperator::GreaterEq => ">=",
        FacetOperator::Less => "<",
        FacetOperator::LessEq => "<=",
    };

    let field = match facet.field {
        FacetField::ProjectType => "project_type",
        FacetField::Categories => "categories",
        FacetField::Version => "versions",
        FacetField::OpenSource => "open_source",
        FacetField::License => "license",
        FacetField::ClientSide => "client_side",
        FacetField::ServerSide => "server_side",
        FacetField::Title => "title",
        FacetField::Author => "author",
        FacetField::Follows => "follows",
        FacetField::ProjectId => "project_id",
        FacetField::Downloads => "downloads",
        FacetField::Color => "color",
        FacetField::CreatedTimestamp => "created_timestamp",
        FacetField::ModifiedTimestamp => "modified_timestamp",
        FacetField::DateCreated => "date_created",
        FacetField::DateModified => "date_modified",
    };

    Some(FerinthFacet::Custom { _type: field.to_string(), operation: operation.to_string(), value: facet.value.clone() })
}

fn convert_facets(groups: &[FacetGroup]) -> Vec<Vec<FerinthFacet>> {
    groups
        .iter()
        .map(|group| group.facets.iter().filter_map(convert_facet).collect())
        .filter(|group: &Vec<FerinthFacet>| !group.is_empty())
        .collect()
}

fn convert_sort(index: SearchIndex) -> FerinthSort {
    match index {
        SearchIndex::Relevance => FerinthSort::Relevance,
        SearchIndex::Downloads => FerinthSort::Downloads,
        SearchIndex::Follows => FerinthSort::Follows,
        SearchIndex::Newest => FerinthSort::Newest,
        SearchIndex::Updated => FerinthSort::Updated,
    }
}

async fn search(project_type: Option<String>, project_search: ProjectSearch) -> Result<ModrinthResults, String> {
    let mut facet_groups = project_search.facets.clone();

    if let Some(project_type) = project_type.clone() {
        facet_groups.insert(
            0,
            FacetGroup { facets: vec![Facet { field: FacetField::ProjectType, operator: FacetOperator::Eq, value: project_type }] },
        );
    }

    let facets = convert_facets(&facet_groups);
    let query = project_search.query.clone().unwrap_or_default();
    let sort = convert_sort(project_search.index.unwrap_or_default());
    let offset = project_search.offset.unwrap_or(0);
    let limit = project_search.limit.unwrap_or(20);

    Logger::info(
        &format!("Searching on Modrinth for {project_type:?} with sort {sort:?}, limit {limit}, offset {offset}, facets: {facets:?}"),
        None,
    );
    println!("[Modrinth] Searching for {project_type:?} with sort {sort:?}, limit {limit}, offset {offset}, facets: {facets:?}");

    let (limit, offset) = (usize::try_from(limit).unwrap_or(20), usize::try_from(offset).unwrap_or(0));
    let response = request("search results", || client().search_paged(query.clone(), sort, limit, offset, facets.clone())).await?;

    Ok(ModrinthResults {
        hits: join_all(response.hits.into_iter().map(convert_search_hit)).await,
        offset: i32::try_from(response.offset).unwrap_or(0),
        limit: i32::try_from(response.limit).unwrap_or(20),
        total_hits: i32::try_from(response.total_hits).unwrap_or(0),
    })
}

/// Gets the details of projects, without their versions. Projects that Modrinth doesn't know are left out.
pub async fn get_projects(project_ids: &[String]) -> Result<Vec<Project>, String> {
    let chunks = project_ids.chunks(BULK_SIZE).map(|ids| async move {
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();

        request(format!("{} projects", ids.len()), || client().project_get_multiple(&ids)).await
    });
    let chunks: Vec<_> = stream::iter(chunks.collect::<Vec<_>>()).buffered(CONCURRENT_REQUESTS).try_collect().await?;

    Ok(chunks.into_iter().flatten().map(convert_project).collect())
}

/// Gets every version of a project.
pub async fn get_project_versions(project_id: &str) -> Result<Vec<ProjectVersion>, String> {
    let versions = request(format!("the versions of {project_id}"), || client().version_list(project_id)).await?;

    Ok(versions.into_iter().map(convert_version).collect())
}

/// Gets the versions of a project for any of the loaders and for one Minecraft version. Without loaders, all of them match.
pub async fn get_matching_versions(
    project_id: &str,
    loaders: &[String],
    minecraft_version: Option<&str>,
) -> Result<Vec<ProjectVersion>, String> {
    let loaders: Vec<&str> = loaders.iter().map(String::as_str).collect();
    let loaders = Some(loaders.as_slice()).filter(|loaders| !loaders.is_empty());
    let minecraft_version = minecraft_version.as_slice();
    let game_versions = Some(minecraft_version).filter(|versions| !versions.is_empty());

    let versions =
        request(format!("the versions of {project_id}"), || client().version_list_filtered(project_id, loaders, game_versions, None))
            .await?;

    Ok(versions.into_iter().map(convert_version).collect())
}

/// Gets the newest version for each file, given by its SHA-1 hash. Files without any matching version are left out.
pub async fn get_latest_versions(
    hashes: &[String],
    loaders: &[String],
    minecraft_version: Option<&str>,
) -> Result<HashMap<String, ProjectVersion>, String> {
    let filters =
        LatestVersionBody { loaders: loaders.to_vec(), game_versions: minecraft_version.map(str::to_string).into_iter().collect() };
    let filters = &filters;

    let chunks = hashes.chunks(BULK_SIZE).map(|hashes| async move {
        request(format!("the latest versions of {} files", hashes.len()), || {
            client().version_get_latest_from_multiple_hashes(hashes.to_vec(), filters.clone())
        })
        .await
    });
    let chunks: Vec<HashMap<_, _>> = stream::iter(chunks.collect::<Vec<_>>()).buffered(CONCURRENT_REQUESTS).try_collect().await?;

    Ok(chunks.into_iter().flatten().map(|(hash, version)| (hash, convert_version(version))).collect())
}

/// Gets versions by their IDs. Versions that Modrinth doesn't know are left out.
pub async fn get_version_data(version_ids: Vec<String>) -> Result<Vec<ProjectVersion>, String> {
    let chunks = version_ids.chunks(BULK_SIZE).map(|ids| async move {
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();

        request(format!("{} versions", ids.len()), || client().version_get_multiple(&ids)).await
    });
    let chunks: Vec<_> = stream::iter(chunks.collect::<Vec<_>>()).buffered(CONCURRENT_REQUESTS).try_collect().await?;

    Ok(chunks.into_iter().flatten().map(convert_version).collect())
}

async fn convert_search_hit(value: ferinth::structures::search::SearchHit) -> Project {
    Project {
        slug: value.slug.unwrap_or_default(),
        title: value.title,
        description: value.description,
        loaders: value.categories.clone(),
        game_versions: value.game_versions,
        categories: Some(value.categories),
        client_side: convert_client_side(value.client_side),
        server_side: convert_server_side(value.server_side),
        project_type: convert_project_type(value.project_type),
        downloads: u32::try_from(value.downloads).unwrap_or(u32::MAX),
        icon_url: Some(value.icon_url.map(|c| c.to_string())),
        color: Some(value.color.map(|c| i32::try_from(c).unwrap_or(0))),
        thread_id: None,
        monetization_status: None,
        project_id: value.project_id,
        author: value.author,
        display_categories: Some(value.display_categories),
        versions: Vec::new(),
        follows: u32::try_from(value.follows).unwrap_or(u32::MAX),
        date_created: value.date_created.to_string(),
        date_modified: value.date_modified.to_string(),
        latest_version: Some(value.latest_version),
        license: value.license,
        gallery: value.gallery,
        featured_gallery: value.featured_gallery,
    }
}

fn extract_facet_values(search: &ProjectSearch, field: FacetField) -> Vec<String> {
    search
        .facets
        .iter()
        .flat_map(|group| group.facets.iter())
        .filter(|facet| facet.field == field)
        .map(|facet| facet.value.clone())
        .collect()
}

async fn add_version_data(projects: Vec<Project>, project_search: ProjectSearch) -> Result<Vec<Project>, String> {
    let loaders = extract_facet_values(&project_search, FacetField::Categories);
    let game_versions = extract_facet_values(&project_search, FacetField::Version);

    let loader_refs: Vec<&str> = loaders.iter().map(String::as_str).collect();
    let game_version_refs: Vec<&str> = game_versions.iter().map(String::as_str).collect();

    let loaders = if loader_refs.is_empty() { None } else { Some(loader_refs.as_slice()) };

    let game_versions = if game_version_refs.is_empty() { None } else { Some(game_version_refs.as_slice()) };

    let requests = projects.into_iter().map(|mut project| async move {
        let versions = request(format!("the versions of {}", project.project_id), || {
            client().version_list_filtered(&project.project_id, loaders, game_versions, None)
        })
        .await?;

        project.versions = versions.into_iter().map(convert_version).collect();

        Ok::<_, String>(project)
    });

    let results: Vec<Project> = stream::iter(requests).buffered(CONCURRENT_REQUESTS).try_collect().await?;

    Logger::debug(&format!("Added version data for {} projects", results.len()), None);

    Ok(results)
}

pub async fn search_mods(project_search: ProjectSearch, with_version_data: bool) -> Result<ModrinthResults, String> {
    search_typed("mod", project_search, with_version_data).await
}

pub async fn search_resourcepacks(project_search: ProjectSearch, with_version_data: bool) -> Result<ModrinthResults, String> {
    search_typed("resourcepack", project_search, with_version_data).await
}

pub async fn search_shaderpacks(project_search: ProjectSearch, with_version_data: bool) -> Result<ModrinthResults, String> {
    search_typed("shader", project_search, with_version_data).await
}

pub async fn search_modpacks(project_search: ProjectSearch, with_version_data: bool) -> Result<ModrinthResults, String> {
    search_typed("modpack", project_search, with_version_data).await
}

async fn search_typed(project_type: &str, project_search: ProjectSearch, with_version_data: bool) -> Result<ModrinthResults, String> {
    let results = search(Some(project_type.to_string()), project_search.clone()).await?;

    if !with_version_data {
        return Ok(results);
    }

    let hits = add_version_data(results.hits, project_search).await?;

    Ok(ModrinthResults { hits, ..results })
}

fn convert_project(value: ferinth::structures::project::Project) -> Project {
    Project {
        slug: value.slug,
        title: value.title,
        description: value.description,
        categories: Some(value.categories),
        client_side: convert_client_side(value.client_side),
        server_side: convert_server_side(value.server_side),
        project_type: convert_project_type(value.project_type),
        downloads: u32::try_from(value.downloads).unwrap_or(u32::MAX),
        icon_url: Some(value.icon_url.map(|url| url.to_string())),
        color: Some(value.color.map(|color| i32::try_from(color).unwrap_or(0))),
        thread_id: Some(value.thread_id.to_string()),
        monetization_status: None,
        project_id: value.id.to_string(),
        author: value.team.to_string(),
        display_categories: Some(value.additional_categories),
        versions: Vec::new(),
        game_versions: value.game_versions,
        loaders: value.loaders,
        follows: u32::try_from(value.followers).unwrap_or(u32::MAX),
        date_created: value.published.to_string(),
        date_modified: value.updated.to_string(),
        latest_version: None,
        license: value.license.id,
        gallery: value.gallery.into_iter().map(|gi| gi.url).collect(),
        featured_gallery: None,
    }
}

fn convert_project_type(value: FerinthProjectType) -> ProjectType {
    match value {
        FerinthProjectType::Mod => ProjectType::Mod,
        FerinthProjectType::Modpack => ProjectType::Modpack,
        FerinthProjectType::Resourcepack => ProjectType::Resourcepack,
        FerinthProjectType::Shader => ProjectType::Shader,
        FerinthProjectType::Plugin => ProjectType::Plugin,
        FerinthProjectType::Datapack => ProjectType::Datapack,
        FerinthProjectType::MinecraftJavaServer => ProjectType::MinecraftJavaServer,
        FerinthProjectType::Other => ProjectType::Other,
    }
}

pub fn convert_client_side(value: ferinth::structures::project::ProjectSupportRange) -> ClientSide {
    match value {
        ferinth::structures::project::ProjectSupportRange::Required => ClientSide::Required,
        ferinth::structures::project::ProjectSupportRange::Optional => ClientSide::Optional,
        ferinth::structures::project::ProjectSupportRange::Unsupported => ClientSide::Unsupported,
        ferinth::structures::project::SideType::Unknown => ClientSide::Optional,
    }
}

pub fn convert_server_side(value: ferinth::structures::project::ProjectSupportRange) -> ServerSide {
    match value {
        ferinth::structures::project::ProjectSupportRange::Required => ServerSide::Required,
        ferinth::structures::project::ProjectSupportRange::Optional => ServerSide::Optional,
        ferinth::structures::project::ProjectSupportRange::Unsupported => ServerSide::Unsupported,
        ferinth::structures::project::SideType::Unknown => ServerSide::Optional,
    }
}

fn convert_version_type(value: FerinthVersionType) -> VersionType {
    match value {
        FerinthVersionType::Release => VersionType::Release,
        FerinthVersionType::Beta => VersionType::Beta,
        FerinthVersionType::Alpha => VersionType::Alpha,
    }
}

fn convert_dependency_type(value: FerinthDependencyType) -> DependencyType {
    match value {
        FerinthDependencyType::Required => DependencyType::Required,
        FerinthDependencyType::Optional => DependencyType::Optional,
        FerinthDependencyType::Incompatible => DependencyType::Incompatible,
        FerinthDependencyType::Embedded => DependencyType::Embedded,
        FerinthDependencyType::Other => DependencyType::Other,
    }
}

fn convert_status(value: FerinthStatus) -> Status {
    match value {
        FerinthStatus::Listed => Status::Listed,
        FerinthStatus::Archived => Status::Archived,
        FerinthStatus::Draft => Status::Draft,
        FerinthStatus::Unlisted => Status::Unlisted,
        FerinthStatus::Scheduled => Status::Scheduled,
        FerinthStatus::Unknown => Status::Unknown,
    }
}

fn convert_requested_status(value: FerinthRequestedStatus) -> api_types::projects::RequestedStatus {
    match value {
        FerinthRequestedStatus::Listed => api_types::projects::RequestedStatus::Listed,
        FerinthRequestedStatus::Archived => api_types::projects::RequestedStatus::Archived,
        FerinthRequestedStatus::Draft => api_types::projects::RequestedStatus::Draft,
        FerinthRequestedStatus::Unlisted => api_types::projects::RequestedStatus::Unlisted,
        FerinthRequestedStatus::Other => api_types::projects::RequestedStatus::Other,
    }
}

fn convert_file_type(value: FerinthFileType) -> FileType {
    match value {
        FerinthFileType::RequiredResourcePack => FileType::RequiredResourcePack,
        FerinthFileType::OptionalResourcePack => FileType::OptionalResourcePack,
        FerinthFileType::SourcesJar => FileType::SourcesJar,
        FerinthFileType::DevJar => FileType::DevJar,
        FerinthFileType::JavadocJar => FileType::JavadocJar,
        FerinthFileType::Signature => FileType::Signature,
        FerinthFileType::Unknown => FileType::Unknown,
    }
}

fn convert_version(value: FerinthVersion) -> ProjectVersion {
    ProjectVersion {
        name: value.name,
        version_number: value.version_number,
        changelog: value.changelog.map(Some),
        dependencies: Some(value.dependencies.into_iter().map(convert_dependency).collect()),
        game_versions: value.game_versions,
        version_type: convert_version_type(value.version_type),
        loaders: value.loaders,
        featured: value.featured,
        status: value.status.map(convert_status),
        requested_status: Some(value.requested_status.map(convert_requested_status)),
        id: value.id,
        project_id: value.project_id,
        author_id: value.author_id,
        date_published: value.date_published.to_string(),
        downloads: u32::try_from(value.downloads).unwrap_or(u32::MAX),
        changelog_url: None,
        files: value.files.into_iter().map(convert_version_file).collect(),
    }
}

fn convert_dependency(value: FerinthDependency) -> VersionDependency {
    VersionDependency {
        version_id: Some(value.version_id),
        project_id: Some(value.project_id),
        file_name: Some(value.file_name),
        dependency_type: convert_dependency_type(value.dependency_type),
    }
}

fn convert_version_file(value: FerinthVersionFile) -> VersionFile {
    VersionFile {
        hashes: VersionFileHashes { sha512: Some(value.hashes.sha512), sha1: Some(value.hashes.sha1) },
        url: value.url.to_string(),
        filename: value.filename,
        primary: value.primary,
        size: u64::try_from(value.size).unwrap_or(0),
        file_type: Some(value.file_type.map(convert_file_type)),
    }
}

/// Downloads one exact Modrinth version. Returns the primary artifact first,
/// followed by any additional artifacts belonging to that version.
pub async fn download_project(project: &Project, version_id: Option<&str>, parent_folder: PathBuf) -> Result<Vec<String>, String> {
    let version_id = version_id.ok_or_else(|| format!("No version ID supplied for project {}", project.project_id))?;

    let version = project.versions.iter().find(|version| version.id == version_id).ok_or_else(|| {
        format!("Version ID {} not found in project {} ({} versions supplied)", version_id, project.project_id, project.versions.len())
    })?;

    if version.files.is_empty() {
        return Err(format!("Modrinth version {} ({}) has no downloadable files", version.version_number, version_id));
    }

    let primary_indices: Vec<usize> = version.files.iter().enumerate().filter_map(|(index, file)| file.primary.then_some(index)).collect();

    if primary_indices.len() != 1 {
        return Err(format!(
            "Modrinth version {} ({}) must have exactly one primary file; found {}",
            version.version_number,
            version_id,
            primary_indices.len()
        ));
    }

    let mut seen_names = HashSet::new();

    for file in &version.files {
        let filename = Path::new(&file.filename);

        if file.filename.trim().is_empty()
            || filename.components().count() != 1
            || filename.file_name().and_then(|name| name.to_str()) != Some(file.filename.as_str())
        {
            return Err(format!("Unsafe or invalid filename {:?} in Modrinth version {}", file.filename, version_id));
        }

        if !seen_names.insert(file.filename.to_lowercase()) {
            return Err(format!("Duplicate artifact filename {:?} in Modrinth version {}", file.filename, version_id));
        }
    }

    // Preserve primary-first ordering for callers that use filenames.first().
    let mut ordered_indices = vec![primary_indices[0]];
    ordered_indices.extend((0..version.files.len()).filter(|index| *index != primary_indices[0]));

    tokio::fs::create_dir_all(&parent_folder)
        .await
        .map_err(|error| format!("Failed to create download directory {}: {}", parent_folder.display(), error))?;

    let mut staged: Vec<(PathBuf, PathBuf, String)> = Vec::with_capacity(ordered_indices.len());
    let mut committed: Vec<PathBuf> = Vec::new();

    let result: Result<Vec<String>, String> = async {
        for (ordinal, index) in ordered_indices.iter().copied().enumerate() {
            let file = &version.files[index];
            let target = parent_folder.join(&file.filename);

            // Existing artifacts are retained rather than downloaded again.
            if tokio::fs::try_exists(&target)
                .await
                .map_err(|error| format!("Failed to check whether {} exists: {}", target.display(), error))?
            {
                Logger::warn_global(
                    &format!("Skipping existing artifact {} for project {} version {}", target.display(), project.project_id, version_id),
                    None,
                );
                continue;
            }

            let temp = parent_folder.join(format!(".{}.kable-download-{}-{}.tmp", file.filename, version_id, ordinal));

            let download = FileDownload {
                url: file.url.clone(),
                path: target.clone(),
                size: Some(file.size).filter(|size| *size > 0),
                sha1: file.hashes.sha1.clone(),
                ..Default::default()
            };
            let bytes = download.bytes().await?;

            tokio::fs::write(&temp, &bytes).await.map_err(|error| format!("Failed to stage {}: {}", file.filename, error))?;

            staged.push((temp, target, file.filename.clone()));
        }

        // Install staged artifacts without replacing existing files.
        // A hard link provides a no-overwrite operation on the same filesystem.
        for (temp, target, filename) in &staged {
            match tokio::fs::hard_link(temp, target).await {
                Ok(()) => {
                    committed.push(target.clone());

                    tokio::fs::remove_file(temp).await.map_err(|error| {
                        format!("Installed {}, but failed to remove temporary file {}: {}", filename, temp.display(), error)
                    })?;
                }
                Err(error) if tokio::fs::try_exists(target).await.unwrap_or(false) => {
                    Logger::warn_global(
                        &format!(
                            "Skipping existing artifact {} for project {} version {}: {}",
                            target.display(),
                            project.project_id,
                            version_id,
                            error
                        ),
                        None,
                    );

                    tokio::fs::remove_file(temp)
                        .await
                        .map_err(|cleanup_error| format!("Failed to remove temporary file {}: {}", temp.display(), cleanup_error))?;
                }
                Err(error) => {
                    return Err(format!("Failed to install {}: {}", filename, error));
                }
            }
        }

        // Return all version filenames in primary-first order, including
        // artifacts that were already present and therefore skipped.
        Ok(ordered_indices.iter().map(|index| version.files[*index].filename.clone()).collect())
    }
    .await;

    match result {
        Ok(filenames) => {
            Logger::debug_global(
                &format!(
                    "Processed {} files for project {} version {} ({})",
                    filenames.len(),
                    project.title,
                    version.version_number,
                    version_id
                ),
                None,
            );

            Ok(filenames)
        }
        Err(error) => {
            for (temp, _, _) in &staged {
                let _ = tokio::fs::remove_file(temp).await;
            }

            for path in &committed {
                let _ = tokio::fs::remove_file(path).await;
            }

            Err(error)
        }
    }
}

#[persistent_cache(parent = "modrinth", ttl_secs = 1209600, offline_fallback)]
pub async fn get_categories() -> Result<Vec<String>, String> {
    request("the categories", || client().tag_list_categories())
        .await
        .map(|categories| categories.into_iter().map(|category| category.name).collect())
}

#[persistent_cache(parent = "modrinth", ttl_secs = 1209600, offline_fallback)]
pub async fn get_loaders() -> Result<Vec<String>, String> {
    request("the loaders", || client().tag_list_loaders())
        .await
        .map(|loaders| loaders.into_iter().map(|loader| loader.name).collect())
}

#[persistent_cache(parent = "modrinth", ttl_secs = 1209600, offline_fallback)]
pub async fn get_game_versions() -> Result<Vec<String>, String> {
    request("the game versions", || client().tag_list_game_versions())
        .await
        .map(|versions| versions.into_iter().map(|version| version.version).collect())
}

#[persistent_cache(parent = "modrinth", ttl_secs = 1209600, offline_fallback)]
pub async fn get_project_types() -> Result<Vec<String>, String> {
    request("the project types", || client().tag_list_project_types()).await
}

#[persistent_cache(parent = "modrinth", ttl_secs = 1209600, offline_fallback)]
pub async fn get_side_types() -> Result<Vec<String>, String> {
    request("the side types", || client().tag_list_side_types()).await.map(|types| types.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_rate_limited_request_is_repeated() {
        let attempts = std::sync::atomic::AtomicUsize::new(0);
        let started = Instant::now();

        let result = call(|| async {
            match attempts.fetch_add(1, std::sync::atomic::Ordering::Relaxed) {
                0 => Err(ferinth::Error::RateLimitExceeded(1)),
                _ => Ok("answer"),
            }
        })
        .await;

        assert_eq!(result.expect("the second attempt succeeds"), "answer");
        assert!(started.elapsed() >= Duration::from_secs(1), "waited {:?}", started.elapsed());
    }
}
