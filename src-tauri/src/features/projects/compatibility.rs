//! Checks whether the mods of a profile work together and finds the best set that does.
//!
//! The rules come from the mod jars themselves, as those are what the loader enforces; Modrinth
//! only knows which game versions and projects belong together. Jars of versions that aren't
//! installed are read lazily: the solver first assumes an unread version fits, and is run again
//! with the actual rules of every version it picked until nothing it picks is unread.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use api_types::profiles::{KableProfile, LoaderKind};
use api_types::projects::{
    CompatibilityAction, CompatibilityChange, CompatibilityHold, CompatibilityIssue, CompatibilityReport, CompatibilitySeverity,
    DependencyType, KableProject, Project, ProjectType, ProjectVersion, VersionDependency,
};
use futures::stream::{self, StreamExt, TryStreamExt};

use crate::features::profiles::management::{get_profile, modify_current_profile};
use crate::features::projects::catalog::{self, Requirements};
use crate::features::projects::management::{
    add_project, cleanup_unreferenced_project_files, folder_for_project_type, get_installed_file, list_installed_files,
    InstalledProjectMetadata,
};
use crate::features::projects::smart::{normalize_loader, sort_newest_first};
use crate::integrations::modrinth::ferinth_client::CONCURRENT_REQUESTS;
use crate::system::{activity, net};
use crate::Logger;

mod metadata;
mod solver;
pub(crate) mod versions;

use metadata::{ModMetadata, Rule, RuleKind};
use solver::{CandidateRef, PackageSpec, Problem};
use versions::matches_any;

/// How often newly read versions may change the outcome. After this, only versions that have been
/// read are considered, so the suggestion is always valid but might not be the newest possible.
const MAX_ROUNDS: usize = 50;

/// Checks the enabled mods of a profile and suggests the best compatible set.
///
/// # Errors
///
/// Fails if the profile has no mod loader or its projects can't be loaded.
pub async fn check_compatibility(profile: KableProfile) -> Result<CompatibilityReport, String> {
    let started = Instant::now();
    let profile = get_profile(&profile.id).await?;

    if profile.version.loader == LoaderKind::Vanilla {
        return Err("This profile has no mod loader".to_string());
    }

    let mut resolver = Resolver::load(&profile).await?;
    let solution = resolver.solve().await?;
    let report = resolver.report(&solution);

    Logger::info_global(
        &format!(
            "Checked the compatibility of {} mods in {} ms: {} issues, {} suggested changes",
            report.checked,
            started.elapsed().as_millis(),
            report.issues.len(),
            report.changes.len()
        ),
        Some(&profile.id),
    );

    Ok(report)
}

/// Applies the changes suggested by [`check_compatibility`].
///
/// Everything is downloaded before the profile is touched, so a failed download changes nothing.
///
/// # Errors
///
/// Fails if a download fails, or if the profile's mods changed since the check.
pub async fn apply_compatibility_changes(profile: KableProfile, changes: Vec<CompatibilityChange>) -> Result<(), String> {
    let profile = get_profile(&profile.id).await?;
    let is_stale = |change: &CompatibilityChange| {
        let mods = &profile.settings.mods;

        change.filename.as_ref().is_some_and(|filename| match change.action {
            CompatibilityAction::Enable => !mods.disabled.contains(filename),
            _ => !mods.enabled.contains(filename),
        })
    };

    if changes.iter().any(is_stale) {
        return Err("The mods in this profile have changed, validate them again first".to_string());
    }

    let downloads: Vec<(String, String)> =
        changes.iter().filter_map(|change| change.project_id.clone().zip(change.target_version_id.clone())).collect();

    activity::phase("Downloading mods");
    activity::plan(downloads.len(), 0);

    let results: Vec<Result<KableProject, String>> = stream::iter(downloads)
        .map(|(project_id, version_id)| async move {
            add_project(catalog::get_project_with_version(&project_id, &version_id).await?, Some(&version_id)).await
        })
        .buffer_unordered(net::max_downloads())
        .collect()
        .await;

    let mut downloaded = HashMap::new();
    let mut failure = None;

    for result in results {
        match result {
            Ok(project) => {
                downloaded.insert(project.version_id, project.filename);
            }
            Err(error) => failure = Some(error),
        }
    }

    if let Some(error) = failure {
        let unused: Vec<String> = downloaded.into_values().collect();

        if let Err(error) = cleanup_unreferenced_project_files(ProjectType::Mod, &unused).await {
            Logger::warn_global(&format!("Failed to delete unused downloads: {error}"), Some(&profile.id));
        }

        return Err(error);
    }

    let mut replaced = Vec::new();
    let mut removed = Vec::new();
    let mut enabled = Vec::new();

    for change in changes {
        let new_filename = change.target_version_id.and_then(|version_id| downloaded.get(&version_id).cloned());

        match (change.action, change.filename, new_filename) {
            (CompatibilityAction::Disable, Some(filename), _) => removed.push(filename),
            (_, current, Some(new_filename)) => {
                replaced.extend(current.filter(|current| *current != new_filename));
                enabled.push(new_filename);
            }
            (CompatibilityAction::Enable, Some(filename), None) => enabled.push(filename),
            _ => {}
        }
    }

    modify_current_profile(&profile.id, |profile| {
        let mods = &mut profile.settings.mods;

        for filename in &replaced {
            mods.enabled.remove(filename);
            mods.disabled.remove(filename);
        }

        for filename in removed {
            mods.disable(filename);
        }

        for filename in enabled {
            mods.enable(filename);
        }
    })
    .await?;

    // The new set is in place by now, so leftover files are no reason to report a failure.
    if let Err(error) = cleanup_unreferenced_project_files(ProjectType::Mod, &replaced).await {
        Logger::warn_global(&format!("Failed to delete replaced mods: {error}"), Some(&profile.id));
    }

    Ok(())
}

/// The parts of a profile that mods can depend on.
#[derive(Debug)]
struct Environment {
    loader: LoaderKind,
    loader_name: &'static str,
    /// As used by Modrinth.
    minecraft: Option<String>,
    loader_version: Option<String>,
}

impl Environment {
    fn new(profile: &KableProfile) -> Self {
        let version = &profile.version;
        let loader_name = match version.loader {
            LoaderKind::Vanilla => "Vanilla",
            LoaderKind::Fabric | LoaderKind::IrisFabric => "Fabric",
            LoaderKind::Forge => "Forge",
            LoaderKind::NeoForge => "NeoForge",
            LoaderKind::Quilt => "Quilt",
        };

        Self {
            loader: version.loader,
            loader_name,
            minecraft: version.minecraft_version.clone(),
            loader_version: version.loader_version.clone(),
        }
    }

    /// The version of something the game or loader itself provides, if `id` is that.
    ///
    /// The version is empty when it's unknown, which makes every range undetermined.
    fn builtin(&self, id: &str) -> Option<&str> {
        match id {
            // Loaders rename snapshots in ways that differ per loader, so only releases are compared.
            "minecraft" => Some(self.minecraft.as_deref().filter(|version| is_release(version)).unwrap_or_default()),
            "fabricloader" | "fabric-loader" if normalize_loader(&self.loader.to_string()) == "fabric" => {
                Some(self.loader_version.as_deref().unwrap_or_default())
            }
            "quilt_loader" if self.loader == LoaderKind::Quilt => Some(self.loader_version.as_deref().unwrap_or_default()),
            "neoforge" if self.loader == LoaderKind::NeoForge => Some(self.loader_version.as_deref().unwrap_or_default()),
            "forge" if self.loader == LoaderKind::Forge => Some(self.loader_version.as_deref().unwrap_or_default()),
            "fabricloader" | "fabric-loader" if self.loader == LoaderKind::Quilt => Some(""),
            "java" | "mixinextras" | "javafml" | "lowcodefml" => Some(""),
            _ => None,
        }
    }

    /// The same as [`Self::supports`], for asking Modrinth.
    fn requirements(&self) -> Requirements {
        let own = normalize_loader(&self.loader.to_string());
        let also = match own.as_str() {
            "quilt" => Some("fabric"),
            "neoforge" if self.minecraft.as_deref() == Some("1.20.1") => Some("forge"),
            _ => None,
        };

        Requirements { loaders: std::iter::once(own).chain(also.map(str::to_string)).collect(), minecraft_version: self.minecraft.clone() }
    }

    /// Whether Modrinth lists `version` for this game version and loader.
    fn supports(&self, version: &ProjectVersion) -> bool {
        let game_matches = self.minecraft.as_ref().is_none_or(|minecraft| version.game_versions.contains(minecraft));
        let own = normalize_loader(&self.loader.to_string());
        let loader_matches = version.loaders.iter().map(|loader| normalize_loader(loader)).any(|loader| {
            loader == own
                || (own == "quilt" && loader == "fabric")
                // NeoForge for 1.20.1 still loads Forge mods.
                || (own == "neoforge" && loader == "forge" && self.minecraft.as_deref() == Some("1.20.1"))
        });

        game_matches && loader_matches
    }

    fn describe(&self) -> String {
        match &self.minecraft {
            Some(minecraft) => format!("{} {minecraft}", self.loader_name),
            None => self.loader_name.to_string(),
        }
    }
}

fn is_release(version: &str) -> bool {
    version.split('.').all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
}

#[derive(Debug)]
enum Rules {
    Unread,
    Read(ModMetadata),
    /// The jar couldn't be read, so nothing can be promised about this version.
    Unreadable,
}

/// One version of a package.
#[derive(Debug)]
struct Candidate {
    /// Absent for mods that aren't on Modrinth.
    version: Option<ProjectVersion>,
    label: String,
    /// Whether Modrinth says this version supports the profile.
    listed: bool,
    rules: Rules,
}

impl Candidate {
    fn metadata(&self) -> Option<&ModMetadata> {
        match &self.rules {
            Rules::Read(metadata) => Some(metadata),
            Rules::Unread | Rules::Unreadable => None,
        }
    }

    fn dependencies(&self, dependency_type: DependencyType) -> impl Iterator<Item = &VersionDependency> {
        let dependencies = self.version.as_ref().and_then(|version| version.dependencies.as_deref()).unwrap_or_default();

        dependencies.iter().filter(move |dependency| dependency.dependency_type == dependency_type)
    }
}

/// A mod, with its usable versions from newest to oldest.
#[derive(Debug)]
struct Package {
    title: String,
    icon_url: Option<String>,
    project_id: Option<String>,
    /// The file in the profile, whether enabled or not.
    filename: Option<String>,
    /// Further enabled files of the same project.
    duplicates: Vec<String>,
    enabled: bool,
    installed: Option<usize>,
    candidates: Vec<Candidate>,
}

#[derive(Debug)]
struct Finding {
    severity: CompatibilitySeverity,
    message: String,
    /// The other package involved.
    with: Option<usize>,
}

/// Chosen candidate per package.
type Selection = [Option<usize>];

/// Loads an installed mod with its installed version and all versions that the profile can use.
async fn load_installed(
    file: InstalledProjectMetadata,
    enabled: bool,
    requirements: &Requirements,
) -> Result<Option<KableProject>, String> {
    let filename = file.filename.clone();
    let Some(mut installed) = catalog::restore_projects(vec![file], catalog::Freshness::Cached).await.pop() else {
        return Ok(None);
    };

    match catalog::get_project_for(&installed.project.project_id, requirements).await {
        Ok(project) => {
            let others = project.versions.into_iter().filter(|version| version.id != installed.version_id);
            installed.project.versions.extend(others);
        }
        // Without its versions, every alternative would seem to be missing and the advice would be to disable the mod.
        Err(error) if enabled => return Err(format!("Couldn't check {filename}: {error}")),
        Err(error) => Logger::debug_global(&format!("Couldn't load the versions of {filename}: {error}"), None),
    }

    Ok(Some(installed))
}

struct Resolver {
    environment: Environment,
    packages: Vec<Package>,
    /// Versions whose missing dependencies were already looked up on Modrinth.
    expanded: HashSet<CandidateRef>,
}

impl Resolver {
    async fn load(profile: &KableProfile) -> Result<Self, String> {
        let mut resolver = Self { environment: Environment::new(profile), packages: Vec::new(), expanded: HashSet::new() };
        let mods = &profile.settings.mods;
        let mut files: Vec<(String, bool)> = mods
            .enabled
            .iter()
            .map(|file| (file.clone(), true))
            .chain(mods.disabled.iter().map(|file| (file.clone(), false)))
            .collect();

        // Enabled files first, so they become the main file when a project is present twice.
        files.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

        let folder = folder_for_project_type(ProjectType::Mod).await?;
        let loader = resolver.environment.loader;

        activity::phase("Loading mods");

        // Loads the details of all mods at once, which are then known below.
        let installed = list_installed_files(profile, ProjectType::Mod).await?;
        catalog::restore_projects(installed, catalog::Freshness::Cached).await;

        let requirements = &resolver.environment.requirements();

        activity::phase("Reading mods");
        activity::plan(files.len(), 0);

        let loaded: Vec<(String, bool, Option<KableProject>, Rules)> = stream::iter(files)
            .map(|(filename, enabled)| {
                let path = folder.join(&filename);

                async move {
                    let project = match get_installed_file(ProjectType::Mod, &filename).await? {
                        Some(file) => load_installed(file, enabled, requirements).await?,
                        None => None,
                    };
                    let rules = tokio::task::spawn_blocking(move || match path.exists() {
                        true => metadata::read_local(&path, loader).map_or_else(unreadable, Rules::Read),
                        false => Rules::Unread,
                    })
                    .await
                    .map_err(|error| format!("Reading mod metadata was interrupted: {error}"))?;

                    activity::done();

                    Ok::<_, String>((filename, enabled, project, rules))
                }
            })
            .buffered(CONCURRENT_REQUESTS)
            .try_collect()
            .await?;

        for (filename, enabled, project, rules) in loaded {
            resolver.add_installed(filename, enabled, project, rules);
        }

        Ok(resolver)
    }

    fn package_by_project(&self, project_id: &str) -> Option<usize> {
        self.packages.iter().position(|package| package.project_id.as_deref() == Some(project_id))
    }

    fn add_installed(&mut self, filename: String, enabled: bool, project: Option<KableProject>, rules: Rules) {
        let Some(KableProject { project, version_id, .. }) = project else {
            let candidate = Candidate { version: None, label: filename.clone(), listed: true, rules };

            self.packages.push(Package {
                title: filename.clone(),
                icon_url: None,
                project_id: None,
                filename: Some(filename),
                duplicates: Vec::new(),
                enabled,
                installed: Some(0),
                candidates: vec![candidate],
            });

            return;
        };

        if let Some(index) = self.package_by_project(&project.project_id) {
            if enabled {
                self.packages[index].duplicates.push(filename);
            }

            return;
        }

        let version = project.versions.iter().find(|version| version.id == version_id).cloned();
        let mut package = self.new_package(project);

        package.filename = Some(filename.clone());
        package.enabled = enabled;

        let position = package.candidates.iter().position(|c| c.version.as_ref().is_some_and(|version| version.id == version_id));
        let index = position.unwrap_or_else(|| {
            let label = version.as_ref().map_or(filename, |version| version.version_number.clone());
            package.candidates.push(Candidate { version, label, listed: false, rules: Rules::Unread });
            package.candidates.len() - 1
        });

        package.installed = Some(index);
        package.candidates[index].rules = rules;
        self.packages.push(package);
    }

    /// A package that isn't in the profile, with every version that supports it.
    fn new_package(&self, project: Project) -> Package {
        let mut versions: Vec<&ProjectVersion> = project
            .versions
            .iter()
            .filter(|version| self.environment.supports(version) && primary_file(version).is_some())
            .collect();
        sort_newest_first(&mut versions);

        let candidates = versions
            .into_iter()
            .map(|version| Candidate {
                label: version.version_number.clone(),
                version: Some(version.clone()),
                listed: true,
                rules: Rules::Unread,
            })
            .collect();

        Package {
            title: project.title,
            icon_url: project.icon_url.flatten(),
            project_id: Some(project.project_id),
            filename: None,
            duplicates: Vec::new(),
            enabled: false,
            installed: None,
            candidates,
        }
    }

    fn candidate(&self, (package, candidate): CandidateRef) -> &Candidate {
        &self.packages[package].candidates[candidate]
    }

    fn all_candidates(&self) -> impl Iterator<Item = CandidateRef> + '_ {
        self.packages
            .iter()
            .enumerate()
            .flat_map(|(package, p)| (0..p.candidates.len()).map(move |candidate| (package, candidate)))
    }

    /// Finds the best compatible set, reading the jars of the versions it wants to use.
    async fn solve(&mut self) -> Result<Vec<Option<usize>>, String> {
        for round in 0..MAX_ROUNDS {
            activity::phase("Finding versions that work together");

            self.add_missing_dependencies().await;

            let solution = self.run_solver(true).await?;
            let unread: Vec<CandidateRef> = solution
                .iter()
                .enumerate()
                .filter_map(|(package, choice)| Some((package, (*choice)?)))
                .filter(|&candidate| matches!(self.candidate(candidate).rules, Rules::Unread))
                .collect();

            if unread.is_empty() {
                return Ok(solution);
            }

            // Nearly all newer versions are read in the first round, the others only correct its outcome.
            if round == 0 {
                activity::phase("Reading newer versions");
                activity::plan(unread.len(), 0);
            }

            self.read_rules(unread).await;
        }

        self.run_solver(false).await
    }

    async fn run_solver(&self, allow_unread: bool) -> Result<Vec<Option<usize>>, String> {
        let problem = self.problem(allow_unread);

        tokio::task::spawn_blocking(move || solver::solve(&problem))
            .await
            .map_err(|error| format!("The compatibility solver was interrupted: {error}"))?
    }

    async fn read_rules(&mut self, candidates: Vec<CandidateRef>) {
        let loader = self.environment.loader;
        let requests: Vec<_> = candidates
            .into_iter()
            .map(|candidate| {
                let file = self.candidate(candidate).version.as_ref().and_then(primary_file);

                (candidate, file.map(|file| (file.url.clone(), file.size)))
            })
            .collect();

        let results: Vec<(CandidateRef, Rules)> = stream::iter(requests)
            .map(|(candidate, file)| async move {
                let rules = match file {
                    Some((url, size)) => metadata::fetch_remote(url, size, loader).await.map_or_else(unreadable, Rules::Read),
                    None => Rules::Unreadable,
                };

                activity::done();

                (candidate, rules)
            })
            .buffer_unordered(CONCURRENT_REQUESTS)
            .collect()
            .await;

        for ((package, candidate), rules) in results {
            self.packages[package].candidates[candidate].rules = rules;
        }
    }

    /// Adds the Modrinth dependencies of versions that need a mod no known package provides.
    ///
    /// Only projects linked by the mod's author are considered; guessing a project by its mod id
    /// could suggest an unrelated or malicious one.
    async fn add_missing_dependencies(&mut self) {
        loop {
            let mut provided: HashMap<&str, Vec<(CandidateRef, &str)>> = HashMap::new();

            for reference in self.all_candidates() {
                for provides in self.candidate(reference).metadata().into_iter().flat_map(|metadata| &metadata.provides) {
                    provided.entry(&provides.id).or_default().push((reference, &provides.version));
                }
            }

            // Another version of the same mod doesn't count: it can't be used at the same time.
            let is_missing = |reference: CandidateRef, rule: &Rule| {
                let providers = provided.get(rule.target.as_str()).map_or(&[][..], Vec::as_slice);

                rule.kind == RuleKind::Requires
                    && self.environment.builtin(&rule.target).is_none()
                    && !providers.iter().any(|(other, version)| (other.0 != reference.0 || *other == reference) && may_match(rule, version))
            };

            let incomplete: Vec<CandidateRef> = self
                .all_candidates()
                .filter(|candidate| !self.expanded.contains(candidate) && self.packages[candidate.0].wanted_or_new())
                .filter(|&reference| {
                    self.candidate(reference)
                        .metadata()
                        .is_some_and(|metadata| metadata.rules.iter().any(|rule| is_missing(reference, rule)))
                })
                .collect();

            let mut project_ids = Vec::new();
            let mut version_ids = Vec::new();

            for &candidate in &incomplete {
                for dependency in self.candidate(candidate).dependencies(DependencyType::Required) {
                    match (dependency.project_id.clone().flatten(), dependency.version_id.clone().flatten()) {
                        (Some(project_id), _) => project_ids.push(project_id),
                        (None, Some(version_id)) => version_ids.push(version_id),
                        (None, None) => {}
                    }
                }
            }

            self.expanded.extend(incomplete);

            // A dependency that can't be looked up only means the versions needing it aren't used.
            let (versions, _) = catalog::get_versions(version_ids).await;
            project_ids.extend(versions.into_values().map(|version| version.project_id));

            project_ids.sort();
            project_ids.dedup();
            project_ids.retain(|project_id| self.package_by_project(project_id).is_none());

            if project_ids.is_empty() {
                return;
            }

            let requirements = &self.environment.requirements();
            let projects: Vec<Result<Project, String>> = stream::iter(project_ids)
                .map(|project_id| async move { catalog::get_project_for(&project_id, requirements).await })
                .buffered(CONCURRENT_REQUESTS)
                .collect()
                .await;
            let first_new = self.packages.len();

            for project in projects {
                match project {
                    Ok(project) if project.project_type == ProjectType::Mod => {
                        let package = self.new_package(project);
                        self.packages.push(package);
                    }
                    Ok(_) => {}
                    Err(error) => Logger::warn_global(&error, None),
                }
            }

            // Reading one version tells which mod ids the package provides.
            let newest = (first_new..self.packages.len()).filter(|&package| !self.packages[package].candidates.is_empty());
            self.read_rules(newest.map(|package| (package, 0)).collect()).await;
        }
    }

    /// Translates everything known so far to a solver problem.
    ///
    /// Unread versions are assumed to provide whatever other versions of the same mod provide.
    fn problem(&self, allow_unread: bool) -> Problem {
        let mut problem = Problem {
            packages: self
                .packages
                .iter()
                .map(|package| PackageSpec { candidates: package.candidates.len(), wanted: package.enabled })
                .collect(),
            ..Problem::default()
        };

        // Which versions provide a mod id; `None` for unread ones, as their version is unknown.
        let mut providers: HashMap<&str, Vec<(CandidateRef, Option<&metadata::ProvidedMod>)>> = HashMap::new();

        for (index, package) in self.packages.iter().enumerate() {
            let known = package.candidates.iter().filter_map(Candidate::metadata).flat_map(|metadata| &metadata.provides);
            let ids: HashSet<&str> = known.map(|provided| provided.id.as_str()).collect();

            for (candidate_index, candidate) in package.candidates.iter().enumerate() {
                let reference = (index, candidate_index);

                match &candidate.rules {
                    Rules::Read(metadata) => {
                        for provided in &metadata.provides {
                            providers.entry(&provided.id).or_default().push((reference, Some(provided)));
                        }
                    }
                    Rules::Unread if allow_unread => {
                        for id in &ids {
                            providers.entry(id).or_default().push((reference, None));
                        }
                    }
                    Rules::Unread | Rules::Unreadable => problem.forbidden.push(reference),
                }
            }
        }

        for reference in self.all_candidates() {
            let candidate = self.candidate(reference);

            if self.environment_findings(candidate).iter().any(|finding| finding.severity == CompatibilitySeverity::Error) {
                problem.forbidden.push(reference);
                continue;
            }

            for rule in candidate.metadata().into_iter().flat_map(|metadata| &metadata.rules) {
                if self.environment.builtin(&rule.target).is_some() {
                    continue;
                }

                let targets = providers.get(rule.target.as_str()).map_or(&[][..], Vec::as_slice);

                match rule.kind {
                    RuleKind::Requires => {
                        let options: Vec<CandidateRef> = targets
                            .iter()
                            .filter(|(_, provided)| provided.is_none_or(|provided| may_match(rule, &provided.version)))
                            .map(|(option, _)| *option)
                            .collect();

                        if !options.contains(&reference) {
                            problem.requirements.push((reference, options));
                        }
                    }
                    RuleKind::RequiresIfPresent | RuleKind::Breaks => {
                        let clashing = targets.iter().filter(|(target, provided)| {
                            target.0 != reference.0
                                && provided.is_some_and(|provided| !provided.bundled && clashes(rule, &provided.version))
                        });

                        problem.conflicts.extend(clashing.map(|(target, _)| (reference, *target)));
                    }
                    RuleKind::Discourages => {}
                }
            }

            for other in self.incompatible_projects(reference) {
                problem.conflicts.push((reference, other));
            }
        }

        problem
    }

    /// Versions that the author marked as incompatible on Modrinth.
    ///
    /// Ignored where the jar has its own rule for that mod, since that one is more precise.
    fn incompatible_projects(&self, reference: CandidateRef) -> Vec<CandidateRef> {
        let candidate = self.candidate(reference);
        let mut incompatible = Vec::new();

        for dependency in candidate.dependencies(DependencyType::Incompatible) {
            let project_id = dependency.project_id.as_ref().and_then(Option::as_deref);
            let version_id = dependency.version_id.as_ref().and_then(Option::as_deref);

            for other in self.all_candidates().filter(|other| other.0 != reference.0) {
                let target = self.candidate(other);
                let marked = match version_id {
                    Some(version_id) => target.version.as_ref().is_some_and(|version| version.id == version_id),
                    None => project_id.is_some() && self.packages[other.0].project_id.as_deref() == project_id,
                };
                let has_own_rule = || {
                    let rules = candidate.metadata().map_or(&[][..], |metadata| &metadata.rules);
                    let provides = target.metadata().map_or(&[][..], |metadata| &metadata.provides);

                    rules.iter().any(|rule| provides.iter().any(|provided| !provided.bundled && provided.id == rule.target))
                };

                if marked && !has_own_rule() {
                    incompatible.push(other);
                }
            }
        }

        incompatible
    }

    /// Problems of a version with the game and loader, regardless of other mods.
    fn environment_findings(&self, candidate: &Candidate) -> Vec<Finding> {
        let environment = &self.environment;
        let mut findings = Vec::new();
        let mut supports_game = false;

        for rule in candidate.metadata().into_iter().flat_map(|metadata| &metadata.rules) {
            let Some(version) = environment.builtin(&rule.target) else { continue };
            let is_game = rule.target == "minecraft";
            let matched = matches_any(rule.syntax, &rule.ranges, version);

            if is_game && rule.kind == RuleKind::Requires && !rule.ranges.is_empty() && matched == Some(true) {
                supports_game = true;
            }

            let name = if is_game { "Minecraft" } else { environment.loader_name };
            let (severity, message) = match rule.kind {
                RuleKind::Requires | RuleKind::RequiresIfPresent if matched == Some(false) => {
                    let subject = if is_game { name.to_string() } else { format!("{name} loader") };

                    (CompatibilitySeverity::Error, format!("requires {subject} {}, this profile uses {version}", describe_ranges(rule)))
                }
                RuleKind::Breaks if matched == Some(true) => (CompatibilitySeverity::Error, format!("does not work with {name} {version}")),
                RuleKind::Discourages if matched == Some(true) => {
                    (CompatibilitySeverity::Warning, format!("may not work with {name} {version}"))
                }
                _ => continue,
            };

            findings.push(Finding { severity, message, with: None });
        }

        if findings.is_empty() && !candidate.listed {
            // Mods often keep working on versions that were released after them. If the mod itself
            // claims to, the loader will accept it.
            let severity = if supports_game { CompatibilitySeverity::Warning } else { CompatibilitySeverity::Error };

            findings.push(Finding {
                severity,
                message: format!("is not listed as compatible with {}", environment.describe()),
                with: None,
            });
        }

        let ignored = matches!(environment.loader, LoaderKind::Fabric | LoaderKind::IrisFabric | LoaderKind::Quilt)
            && candidate.metadata().is_some_and(|metadata| metadata.provides.is_empty());

        if ignored && candidate.version.is_none() {
            let message = format!("is not a {} mod, so it won't be loaded", environment.loader_name);
            findings.push(Finding { severity: CompatibilitySeverity::Warning, message, with: None });
        }

        if matches!(candidate.rules, Rules::Unreadable) {
            findings.push(Finding { severity: CompatibilitySeverity::Error, message: "could not be read".to_string(), with: None });
        }

        findings
    }

    /// Problems of one version when used together with `selection`.
    fn findings(&self, reference: CandidateRef, selection: &Selection) -> Vec<Finding> {
        let candidate = self.candidate(reference);
        let mut findings = self.environment_findings(candidate);
        let selected = || selection.iter().enumerate().filter_map(|(package, choice)| Some((package, (*choice)?)));

        for rule in candidate.metadata().into_iter().flat_map(|metadata| &metadata.rules) {
            if self.environment.builtin(&rule.target).is_some() {
                continue;
            }

            let present: Vec<(usize, &metadata::ProvidedMod)> = selected()
                .filter(|&(package, _)| package != reference.0)
                .chain([reference])
                .filter_map(|selected| Some((selected.0, self.candidate(selected).metadata()?)))
                .flat_map(|(package, metadata)| metadata.provides.iter().map(move |provided| (package, provided)))
                .filter(|(_, provided)| provided.id == rule.target)
                .collect();

            if rule.kind == RuleKind::Requires {
                if present.iter().any(|(_, provided)| may_match(rule, &provided.version)) {
                    continue;
                }

                let found = present.first().map(|(package, provided)| (*package, provided.bundled));
                let owner = found.or_else(|| self.owner(&rule.target, reference.0));
                let name = match owner {
                    Some((owner, false)) => self.packages[owner].title.clone(),
                    Some((owner, true)) => format!("{} from {}", rule.target, self.packages[owner].title),
                    None => rule.target.clone(),
                };
                let owner = owner.map(|(owner, _)| owner);
                let ranges = describe_ranges(rule);
                let wanted = if ranges.is_empty() { name } else { format!("{name} {ranges}") };
                let state = match (present.first(), owner.and_then(|owner| self.packages[owner].filename.as_ref())) {
                    (Some((_, provided)), _) => format!("{} is used", provided.version),
                    (None, Some(_)) => "which is disabled".to_string(),
                    (None, None) => "which is not installed".to_string(),
                };

                findings.push(Finding {
                    severity: CompatibilitySeverity::Error,
                    message: format!("requires {wanted}, {state}"),
                    with: owner,
                });
                continue;
            }

            for (package, provided) in present {
                if package == reference.0 || provided.bundled || !clashes(rule, &provided.version) {
                    continue;
                }

                let title = &self.packages[package].title;
                let (severity, message) = match rule.kind {
                    RuleKind::RequiresIfPresent => (
                        CompatibilitySeverity::Error,
                        format!("only works with {title} {}, {} is used", describe_ranges(rule), provided.version),
                    ),
                    RuleKind::Discourages => {
                        (CompatibilitySeverity::Warning, format!("may not work well with {title} {}", provided.version))
                    }
                    _ => (CompatibilitySeverity::Error, format!("does not work with {title} {}", provided.version)),
                };

                findings.push(Finding { severity, message, with: Some(package) });
            }
        }

        for (package, _) in self.incompatible_projects(reference).into_iter().filter(|other| selection[other.0] == Some(other.1)) {
            let message = format!("is marked as incompatible with {}", self.packages[package].title);
            findings.push(Finding { severity: CompatibilitySeverity::Error, message, with: Some(package) });
        }

        findings
    }

    /// The package other than `except` that provides a mod id, and whether it merely bundles it.
    fn owner(&self, id: &str, except: usize) -> Option<(usize, bool)> {
        self.all_candidates()
            .filter(|(package, _)| *package != except)
            .flat_map(|reference| self.candidate(reference).metadata().into_iter().map(move |metadata| (reference.0, metadata)))
            .flat_map(|(package, metadata)| metadata.provides.iter().map(move |provided| (package, provided)))
            .filter(|(_, provided)| provided.id == id)
            .map(|(package, provided)| (package, provided.bundled))
            .min_by_key(|(_, bundled)| *bundled)
    }

    /// Explains why a version can't be used together with `selection`.
    fn explain(&self, reference: CandidateRef, selection: &Selection) -> Option<String> {
        let label = &self.candidate(reference).label;
        let is_error = |finding: &Finding| finding.severity == CompatibilitySeverity::Error;

        if let Some(finding) = self.findings(reference, selection).into_iter().find(is_error) {
            return Some(format!("{label} {}", finding.message));
        }

        let mut selection = selection.to_vec();
        selection[reference.0] = Some(reference.1);

        selection.iter().enumerate().filter(|(package, _)| *package != reference.0).find_map(|(package, choice)| {
            let finding =
                self.findings((package, (*choice)?), &selection).into_iter().find(|f| is_error(f) && f.with == Some(reference.0))?;

            Some(format!("{} {}", self.packages[package].title, finding.message))
        })
    }

    fn report(&self, solution: &Selection) -> CompatibilityReport {
        let current: Vec<Option<usize>> =
            self.packages.iter().map(|package| if package.enabled { package.installed } else { None }).collect();
        let mut report = CompatibilityReport::default();

        for (index, package) in self.packages.iter().enumerate() {
            let issue = |severity, message| CompatibilityIssue {
                severity,
                title: package.title.clone(),
                icon_url: package.icon_url.clone(),
                message,
            };

            if let Some(installed) = current[index] {
                report.checked += 1;
                report.issues.extend(
                    self.findings((index, installed), &current).into_iter().map(|finding| issue(finding.severity, finding.message)),
                );
            }

            for filename in &package.duplicates {
                report.issues.push(issue(CompatibilitySeverity::Error, format!("is enabled more than once ({filename})")));
                report.changes.push(CompatibilityChange {
                    action: CompatibilityAction::Disable,
                    filename: Some(filename.clone()),
                    current_version: None,
                    reason: Some(format!("{filename} is a duplicate")),
                    ..self.change(index, None)
                });
            }

            let planned = self.planned_change(index, solution);

            if let (None, Some(kept)) = (&planned, solution[index]) {
                let reason = (0..kept).find_map(|newer| self.explain((index, newer), solution));

                report.held_back.extend(reason.map(|reason| CompatibilityHold {
                    title: package.title.clone(),
                    icon_url: package.icon_url.clone(),
                    version: package.candidates[kept].label.clone(),
                    reason,
                }));
            }

            report.changes.extend(planned);
        }

        report.loader_notice = self.loader_notice(solution);
        report.issues.sort_by_key(|issue| (issue.severity, issue.title.to_lowercase()));
        report.held_back.sort_by_key(|hold| hold.title.to_lowercase());
        report.changes.sort_by_key(|change| (change.action, change.title.to_lowercase()));
        report
    }

    /// Points out that mods are disabled or held back by the version of the mod loader.
    fn loader_notice(&self, solution: &Selection) -> Option<String> {
        let environment = &self.environment;
        let needs_other_loader = |candidate: &Candidate| {
            candidate.listed
                && candidate.metadata().into_iter().flat_map(|metadata| &metadata.rules).any(|rule| {
                    rule.kind == RuleKind::Requires
                        && rule.target != "minecraft"
                        && environment.builtin(&rule.target).is_some_and(|version| !may_match(rule, version))
                })
        };
        let count = self
            .packages
            .iter()
            .zip(solution)
            .filter(|(package, choice)| {
                package.enabled && package.candidates.iter().take(choice.unwrap_or(usize::MAX)).any(needs_other_loader)
            })
            .count();
        let subject = match count {
            0 => return None,
            1 => "1 mod has a version that needs".to_string(),
            count => format!("{count} mods have versions that need"),
        };

        Some(format!(
            "{subject} another {} loader version than {}. Change the loader version of this profile (Edit profile) and validate again to use them.",
            environment.loader_name,
            environment.loader_version.as_deref().unwrap_or("the current one")
        ))
    }

    /// A change of `package` to `target`, without an action-specific reason.
    fn change(&self, package: usize, target: Option<usize>) -> CompatibilityChange {
        let details = &self.packages[package];
        let installed = details.installed.map(|index| &details.candidates[index]);
        let target = target.filter(|_| target != details.installed).map(|index| &details.candidates[index]);

        CompatibilityChange {
            action: CompatibilityAction::Disable,
            title: details.title.clone(),
            icon_url: details.icon_url.clone(),
            project_id: details.project_id.clone(),
            filename: details.filename.clone(),
            current_version: installed.map(|candidate| candidate.label.clone()),
            target_version_id: target.and_then(|candidate| candidate.version.as_ref()).map(|version| version.id.clone()),
            target_version: target.map(|candidate| candidate.label.clone()),
            reason: None,
        }
    }

    fn planned_change(&self, index: usize, solution: &Selection) -> Option<CompatibilityChange> {
        let package = &self.packages[index];
        let current = if package.enabled { package.installed } else { None };

        if solution[index] == current {
            return None;
        }

        let explain = |candidate: usize| self.explain((index, candidate), solution);

        let (action, reason) = match (package.enabled, solution[index]) {
            (_, None) => {
                let mut listed = (0..package.candidates.len()).filter(|&candidate| package.candidates[candidate].listed);
                let reason = if listed.clone().next().is_none() {
                    format!("No version supports {}", self.environment.describe())
                } else {
                    listed
                        .find_map(explain)
                        .unwrap_or_else(|| format!("No version works with {} and the other mods", self.environment.describe()))
                };

                (CompatibilityAction::Disable, Some(reason))
            }
            (true, Some(target)) => {
                let installed = package.installed?;

                if !package.candidates[installed].listed {
                    (CompatibilityAction::Update, explain(installed))
                } else if target > installed {
                    (CompatibilityAction::Downgrade, explain(installed))
                } else {
                    // Say why an even newer version isn't used.
                    (CompatibilityAction::Update, (0..target).find_map(explain))
                }
            }
            (false, Some(_)) => {
                let action = if package.filename.is_some() { CompatibilityAction::Enable } else { CompatibilityAction::Install };

                (action, self.required_by(index, solution))
            }
        };

        Some(CompatibilityChange { action, reason, ..self.change(index, solution[index]) })
    }

    fn required_by(&self, index: usize, solution: &Selection) -> Option<String> {
        let mut without = solution.to_vec();
        without[index] = None;

        let titles: Vec<&str> = without
            .iter()
            .enumerate()
            .filter_map(|(package, choice)| Some((package, (*choice)?)))
            .filter(|&reference| self.findings(reference, &without).iter().any(|finding| finding.with == Some(index)))
            .map(|(package, _)| self.packages[package].title.as_str())
            .collect();

        (!titles.is_empty()).then(|| format!("Required by {}", titles.join(", ")))
    }
}

impl Package {
    /// Whether missing dependencies matter: they don't for mods the user turned off.
    fn wanted_or_new(&self) -> bool {
        self.enabled || self.filename.is_none()
    }
}

fn unreadable(error: String) -> Rules {
    Logger::warn_global(&error, None);

    Rules::Unreadable
}

fn primary_file(version: &ProjectVersion) -> Option<&api_types::projects::VersionFile> {
    version.files.iter().find(|file| file.primary)
}

/// Whether a required mod's version is acceptable. Undetermined versions get the benefit of the doubt.
fn may_match(rule: &Rule, version: &str) -> bool {
    matches_any(rule.syntax, &rule.ranges, version) != Some(false)
}

/// Whether a present mod's version violates a rule that isn't [`RuleKind::Requires`].
fn clashes(rule: &Rule, version: &str) -> bool {
    let violation = rule.kind != RuleKind::RequiresIfPresent;

    matches_any(rule.syntax, &rule.ranges, version) == Some(violation)
}

/// Human-readable ranges, empty if any version will do.
fn describe_ranges(rule: &Rule) -> String {
    if rule.ranges.iter().any(|range| range == "*") {
        return String::new();
    }

    rule.ranges.join(" or ")
}
