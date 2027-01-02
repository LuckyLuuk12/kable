
import {
  type CompatibilityChange,
  type CompatibilityReport,
  type KableProfile,
  type KableProject,
  type ProfileProjects,
  type Project,
  ProjectDependenciesModal,
  type ProjectSearch,
  type ProjectType,
  type ProjectVersion,
  type UpdateMap,
  api,
  app,
  debug,
  error,
  log
} from "#lib";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { SvelteSet } from "svelte/reactivity";
import type { Service } from "./app.svelte";

const SUPPORTED_PROJECT_TYPES: ProjectType[] = [
  "mod",
  "resourcepack",
  "shader",
];

export class ProjectsService implements Service {
  projects = $state<KableProject[]>([]);
  loading = $state(false);
  loadedForProfileId = $state<string | null>(null);
  loadedTypes = $state<SvelteSet<ProjectType>>(new SvelteSet());
  enabledProjectKeys = $state<SvelteSet<string>>(new SvelteSet());

  enabledStateRevision = $state(0);

  private pendingLoad: Promise<void> | null = null;
  private loadVersion = 0;
  private profileGeneration = 0;

  private pendingMutations = new Map<string, Promise<unknown>>();

  private unlisten: UnlistenFn | null = null;

  async init() {
    // Lists show the details that are on the disk right away; the backend renews old ones in the background.
    this.unlisten ??= await listen("projects-updated", () => {
      const profile = app.profilesService.profiles.find(
        (candidate) => candidate.id === this.loadedForProfileId,
      );

      if (profile) {
        this.reload(profile).catch((err) =>
          error("[ProjectsService] Failed to show renewed projects", err),
        );
      }
    });
  }

  private getProjectId(project: KableProject): string {
    return project.project.project_id;
  }

  private getProjectKey(profile: KableProfile, project: KableProject): string {
    return `${profile.id}:${project.project.project_type}:${this.getProjectId(project)}`;
  }

  private getEnabledKey(
    profile: KableProfile,
    project: KableProject,
  ): string {
    return this.getProjectKey(profile, project);
  }

  private notifyEnabledStateChanged(): void {
    this.enabledStateRevision++;
    this.projects = [...this.projects];
  }

  private updateStoredProject(project: KableProject): void {
    const projectId = this.getProjectId(project);
    const projectType = project.project.project_type;

    const index = this.projects.findIndex(
      (current) =>
        current.project.project_type === projectType &&
        this.getProjectId(current) === projectId,
    );

    if (index === -1) {
      this.projects = [...this.projects, project];
      return;
    }

    const updated = [...this.projects];
    updated[index] = project;
    this.projects = updated;
  }

  private removeStoredProject(project: KableProject): void {
    const projectId = this.getProjectId(project);
    const projectType = project.project.project_type;

    this.projects = this.projects.filter(
      (current) =>
        current.project.project_type !== projectType ||
        this.getProjectId(current) !== projectId,
    );
  }

  private replaceTypeProjects(
    projectType: ProjectType,
    incoming: KableProject[],
  ): void {
    const otherTypes = this.projects.filter(
      (project) => project.project.project_type !== projectType,
    );

    const unique = new Map<string, KableProject>();

    for (const project of incoming) {
      unique.set(this.getProjectId(project), project);
    }

    this.projects = [...otherTypes, ...unique.values()];
  }

  private resetProfile(profileId: string | null): void {
    this.profileGeneration++;
    this.loadVersion++;

    this.projects = [];
    this.loadedForProfileId = profileId;
    this.loadedTypes = new SvelteSet();
    this.enabledProjectKeys = new SvelteSet();

    this.pendingLoad = null;
    this.pendingMutations.clear();

    this.loading = false;
    this.enabledStateRevision++;
  }

  private ensureProfile(profile: KableProfile): void {
    if (this.loadedForProfileId !== profile.id) {
      this.resetProfile(profile.id);
    }
  }

  private isCurrentProfile(
    profileId: string,
    generation: number,
  ): boolean {
    return (
      this.loadedForProfileId === profileId &&
      this.profileGeneration === generation
    );
  }

  private async serializeMutation<T>(
    key: string,
    operation: () => Promise<T>,
  ): Promise<T> {
    const previous = this.pendingMutations.get(key) ?? Promise.resolve();

    const current = previous.catch(() => undefined).then(operation);

    this.pendingMutations.set(key, current);

    try {
      return await current;
    } finally {
      if (this.pendingMutations.get(key) === current) {
        this.pendingMutations.delete(key);
      }
    }
  }

  private setProjectEnabled(
    profile: KableProfile,
    project: KableProject,
    enabled: boolean,
  ): void {
    const key = this.getEnabledKey(profile, project);
    const next = new SvelteSet(this.enabledProjectKeys);

    if (enabled) {
      next.add(key);
    } else {
      next.delete(key);
    }

    this.enabledProjectKeys = next;
    this.notifyEnabledStateChanged();
  }

  private applyProfileProjects(
    profile: KableProfile,
    result: ProfileProjects,
  ): void {
    const enabledKeys = new SvelteSet<string>();

    for (const projectType of SUPPORTED_PROJECT_TYPES) {
      const enabled = result.enabled[projectType] ?? [];
      const disabled = result.disabled[projectType] ?? [];

      this.replaceTypeProjects(projectType, [...enabled, ...disabled]);

      for (const project of enabled) {
        enabledKeys.add(this.getEnabledKey(profile, project));
      }
    }

    this.enabledProjectKeys = enabledKeys;
    this.loadedTypes = new SvelteSet(SUPPORTED_PROJECT_TYPES);

    this.notifyEnabledStateChanged();
  }

  async load(
    profile: KableProfile,
    projectType: ProjectType,
    force = false,
  ): Promise<void> {
    this.ensureProfile(profile);

    if (!force && this.loadedTypes.has(projectType)) {
      return;
    }

    if (!force && this.pendingLoad) {
      return this.pendingLoad;
    }

    return this.fetchProjects(profile, force);
  }

  /**
   * Shows the current projects of a profile, without asking Modrinth for known details again.
   */
  async reload(profile: KableProfile): Promise<void> {
    this.ensureProfile(profile);

    return this.fetchProjects(profile, false);
  }

  private async fetchProjects(
    profile: KableProfile,
    force: boolean,
  ): Promise<void> {
    const generation = this.profileGeneration;
    const version = ++this.loadVersion;

    this.loading = true;

    let request!: Promise<void>;

    request = (async () => {
      try {
        const result = await api.listProfileProjectsWithStatus(
          profile,
          force,
        );

        if (
          !this.isCurrentProfile(profile.id, generation) ||
          this.loadVersion !== version
        ) {
          return;
        }

        this.applyProfileProjects(profile, result);
      } catch (err) {
        error("[ProjectsService] Failed to load installed projects", err);
        throw err;
      } finally {
        if (
          this.isCurrentProfile(profile.id, generation) &&
          this.loadVersion === version
        ) {
          if (this.pendingLoad === request) {
            this.pendingLoad = null;
          }

          this.loading = false;
        }
      }
    })();

    this.pendingLoad = request;

    return request;
  }

  async refresh(
    profile: KableProfile,
    projectType?: ProjectType,
  ): Promise<void> {
    this.ensureProfile(profile);

    await this.load(
      profile,
      projectType ?? SUPPORTED_PROJECT_TYPES[0],
      true,
    );
  }

  get all(): KableProject[] {
    return this.projects;
  }

  get mods(): KableProject[] {
    return this.getByType("mod");
  }

  get resourcepacks(): KableProject[] {
    return this.getByType("resourcepack");
  }

  get shaders(): KableProject[] {
    return this.getByType("shader");
  }

  get modpacks(): KableProject[] {
    return this.getByType("modpack");
  }

  getByType(type: ProjectType): KableProject[] {
    return this.projects.filter(
      (project) => project.project.project_type === type,
    );
  }

  async browse(
    profile: KableProfile,
    search: ProjectSearch,
    smartFilter: boolean,
    projectType: ProjectType,
  ) {
    try {
      return await api.browse(profile, search, smartFilter, projectType);
    } catch (err) {
      error("Failed to browse projects", err);
      throw err;
    }
  }

  async browseMods(
    profile: KableProfile,
    search: ProjectSearch,
    smartFilter: boolean,
  ) {
    return this.browse(profile, search, smartFilter, "mod");
  }

  async browseResourcepacks(
    profile: KableProfile,
    search: ProjectSearch,
    smartFilter: boolean,
  ) {
    return this.browse(profile, search, smartFilter, "resourcepack");
  }

  async browseShaders(
    profile: KableProfile,
    search: ProjectSearch,
    smartFilter: boolean,
  ) {
    return this.browse(profile, search, smartFilter, "shader");
  }

  async browseModpacks(
    profile: KableProfile,
    search: ProjectSearch,
    smartFilter: boolean,
  ) {
    return this.browse(profile, search, smartFilter, "modpack");
  }

  async install(
    profile: KableProfile,
    project: Project,
    versionId: string,
  ): Promise<KableProject | void> {
    try {
      const dependencies = await api.resolveProjectDependencies(
        profile,
        project,
        versionId,
      );

      if (dependencies.length === 0) {
        return await this.download(profile, project, versionId);
      }

      debug(
        `Project ${project.title} has ${dependencies.length} dependencies, prompting user for confirmation...`,
      );

      await app.show(ProjectDependenciesModal, {
        profile,
        project,
        versionId,
        dependencies,
        onConfirm: async (selectedDependencies: KableProject[]) => {
          try {
            const results = await Promise.allSettled(
              selectedDependencies.map((dependency) =>
                this.download(
                  profile,
                  dependency.project,
                  dependency.version_id,
                ),
              ),
            );
            const failed = results.find((result) => result.status === "rejected");

            if (failed) {
              throw failed.reason;
            }

            await this.download(profile, project, versionId);
          } catch (err) {
            error("Failed to install project and dependencies", err);
            app.notificationService.error(
              "Failed to install project or one of its dependencies.",
            );
            throw err;
          }
        },
      });
    } catch (err) {
      error("Failed to install project", err);
      throw err;
    }
  }

  async hasUpdate(
    profile: KableProfile,
    project: KableProject,
  ): Promise<boolean> {
    return (await this.checkUpdate(profile, project)) !== null;
  }

  async download(
    profile: KableProfile,
    project: Project,
    versionId: string | null,
  ): Promise<KableProject> {
    const generation = this.profileGeneration;
    const profileId = profile.id;

    try {
      const result = await api.addProjectToProfile(
        profile,
        project,
        versionId,
      );

      if (this.isCurrentProfile(profileId, generation)) {
        this.updateStoredProject(result);

        const nextEnabled = new SvelteSet(this.enabledProjectKeys);
        nextEnabled.add(this.getEnabledKey(profile, result));
        this.enabledProjectKeys = nextEnabled;

        this.loadedTypes = new SvelteSet([
          ...this.loadedTypes,
          result.project.project_type,
        ]);

        this.notifyEnabledStateChanged();
      }

      app.notificationService.success(
        `${project.title} installed successfully.`,
      );

      return result;
    } catch (err) {
      error("Failed to download project", err);
      app.notificationService.error(`Failed to install ${project.title}.`);
      throw err;
    }
  }

  async remove(
    profile: KableProfile,
    project: KableProject,
  ): Promise<KableProject> {
    const key = this.getProjectKey(profile, project);
    const generation = this.profileGeneration;

    try {
      const result = await this.serializeMutation(key, async () => {
        const removed = await api.removeProject(profile, project);

        if (this.isCurrentProfile(profile.id, generation)) {
          this.removeStoredProject(project);

          const nextEnabled = new SvelteSet(this.enabledProjectKeys);
          nextEnabled.delete(this.getEnabledKey(profile, project));
          this.enabledProjectKeys = nextEnabled;

          this.notifyEnabledStateChanged();
        }

        return removed;
      });

      app.notificationService.success(
        `${project.project.title} removed successfully.`,
      );

      return result;
    } catch (err) {
      error("Failed to remove project", err);
      app.notificationService.error(
        `Failed to remove ${project.project.title}.`,
      );
      throw err;
    }
  }

  async isEnabled(
    profile: KableProfile,
    project: KableProject,
  ): Promise<boolean> {
    const projectType = project.project.project_type;

    if (
      this.loadedForProfileId === profile.id &&
      this.loadedTypes.has(projectType)
    ) {
      return this.enabledProjectKeys.has(
        this.getEnabledKey(profile, project),
      );
    }

    try {
      const enabled = await api.isProjectEnabled(profile, project);

      if (this.loadedForProfileId === profile.id) {
        const next = new SvelteSet(this.enabledProjectKeys);
        const key = this.getEnabledKey(profile, project);

        if (enabled) {
          next.add(key);
        } else {
          next.delete(key);
        }

        this.enabledProjectKeys = next;
        this.notifyEnabledStateChanged();
      }

      return enabled;
    } catch (err) {
      error("Failed to check project state", err);
      throw err;
    }
  }

  async enable(
    profile: KableProfile,
    project: KableProject,
  ): Promise<KableProject> {
    const key = this.getProjectKey(profile, project);

    try {
      return await this.serializeMutation(key, async () => {
        if (await this.isEnabled(profile, project)) {
          return project;
        }

        await api.toggleProject(profile, project);

        const enabled = await api.isProjectEnabled(profile, project);

        if (!enabled) {
          throw new Error(
            `Project ${project.project.title} remained disabled after enabling.`,
          );
        }

        if (this.loadedForProfileId === profile.id) {
          this.setProjectEnabled(profile, project, true);
        }

        app.notificationService.success(
          `${project.project.title} enabled.`,
        );

        return project;
      });
    } catch (err) {
      error("Failed to enable project", err);
      app.notificationService.error(
        `Failed to enable ${project.project.title}.`,
      );
      throw err;
    }
  }

  async disable(
    profile: KableProfile,
    project: KableProject,
  ): Promise<KableProject> {
    const key = this.getProjectKey(profile, project);

    try {
      return await this.serializeMutation(key, async () => {
        if (!(await this.isEnabled(profile, project))) {
          return project;
        }

        await api.toggleProject(profile, project);

        const enabled = await api.isProjectEnabled(profile, project);

        if (enabled) {
          throw new Error(
            `Project ${project.project.title} remained enabled after disabling.`,
          );
        }

        if (this.loadedForProfileId === profile.id) {
          this.setProjectEnabled(profile, project, false);
        }

        app.notificationService.success(
          `${project.project.title} disabled.`,
        );

        return project;
      });
    } catch (err) {
      error("Failed to disable project", err);
      app.notificationService.error(
        `Failed to disable ${project.project.title}.`,
      );
      throw err;
    }
  }

  async toggle(
    profile: KableProfile,
    project: KableProject,
  ): Promise<KableProject> {
    const key = this.getProjectKey(profile, project);

    try {
      return await this.serializeMutation(key, async () => {
        await api.toggleProject(profile, project);

        const enabled = await api.isProjectEnabled(profile, project);

        if (this.loadedForProfileId === profile.id) {
          this.setProjectEnabled(profile, project, enabled);
        }

        app.notificationService.success(
          `${project.project.title} ${enabled ? "enabled" : "disabled"}.`,
        );

        return project;
      });
    } catch (err) {
      error("Failed to toggle project", err);
      app.notificationService.error(
        `Failed to change the enabled state of ${project.project.title}.`,
      );
      throw err;
    }
  }

  async checkUpdate(
    profile: KableProfile,
    project: KableProject,
  ): Promise<UpdateMap | null> {
    try {
      const updates = await api.checkForUpdate(profile, project);
      return updates[0] ?? null;
    } catch (err) {
      error("Failed to check project update", err);
      throw err;
    }
  }

  async checkUpdates(
    profile: KableProfile,
    projectType: ProjectType,
    force = false,
  ): Promise<UpdateMap[]> {
    try {
      return await api.checkForUpdates(profile, projectType, force);
    } catch (err) {
      error("Failed to check project updates", err);
      throw err;
    }
  }

  async checkCompatibility(
    profile: KableProfile,
  ): Promise<CompatibilityReport> {
    try {
      return await api.checkModCompatibility(profile);
    } catch (err) {
      error("Failed to check mod compatibility", err);
      app.notificationService.error(
        `Failed to validate compatibility: ${err}`,
      );
      throw err;
    }
  }

  async applyCompatibilityChanges(
    profile: KableProfile,
    changes: CompatibilityChange[],
  ): Promise<void> {
    try {
      await api.applyCompatibilityChanges(profile, changes);
    } catch (err) {
      error("Failed to apply compatibility changes", err);
      throw err;
    }

    app.notificationService.success(
      `${changes.length} compatibility ${changes.length === 1 ? "change" : "changes"} applied.`,
    );
  }

  async update(
    profile: KableProfile,
    project: KableProject,
    versionId: string | null = null,
  ): Promise<KableProject> {
    const key = this.getProjectKey(profile, project);
    const generation = this.profileGeneration;

    try {
      const updated = await this.serializeMutation(key, async () => {
        const result = await api.updateProject(
          profile,
          project,
          versionId,
        );

        if (this.isCurrentProfile(profile.id, generation)) {
          this.updateStoredProject(result);
          this.notifyEnabledStateChanged();
        }

        return result;
      });

      app.notificationService.success(
        `${project.project.title} updated successfully.`,
      );

      return updated;
    } catch (err) {
      error("Failed to update project", err);
      app.notificationService.error(
        `Failed to update ${project.project.title}.`,
      );
      throw err;
    }
  }

  async updateAll(
    profile: KableProfile,
    projectType: ProjectType,
  ): Promise<KableProject[]> {
    const generation = this.profileGeneration;

    try {
      let updated: KableProject[];

      try {
        updated = await api.updateAllProjects(profile, projectType);
      } finally {
        // When one update fails, the others are still installed.
        if (this.isCurrentProfile(profile.id, generation)) {
          await this.reload(profile).catch(() => undefined);
        }
      }

      app.notificationService.success(
        `All ${projectType === "resourcepack"
          ? "resource packs"
          : `${projectType}s`
        } updated successfully.`,
      );

      return updated;
    } catch (err) {
      error("Failed to update all projects", err);
      app.notificationService.error(
        `Failed to update ${projectType} projects.`,
      );
      throw err;
    }
  }

  /**
   * All versions of a project. Projects in lists have only their installed version.
   */
  async getVersions(project: Project): Promise<ProjectVersion[]> {
    try {
      return await api.getProjectVersions(project.project_id);
    } catch (err) {
      error("Failed to load project versions", err);
      throw err;
    }
  }

  async findLatestCompatibleVersion(
    profile: KableProfile,
    project: Project,
  ): Promise<ProjectVersion | null> {
    try {
      return await api.getLatestCompatibleVersion(
        profile,
        project.project_id,
        project.project_type,
      );
    } catch (err) {
      error("Failed to find a compatible version", err);
      throw err;
    }
  }

  /**
   * Whether a project likely has a version for the profile, judged without loading its versions.
   */
  mayBeCompatible(profile: KableProfile, project: Project): boolean {
    const gameVersions = project.game_versions ?? [];
    const loaders = (project.loaders ?? []).map((loader) =>
      loader.toLowerCase(),
    );
    const minecraftVersion = profile.version.minecraft_version;
    const profileLoader = String(profile.version.loader)
      .toLowerCase()
      .replace(/^iris_/, "");

    if (
      minecraftVersion &&
      gameVersions.length > 0 &&
      !gameVersions.includes(minecraftVersion)
    ) {
      return false;
    }

    const loaderRelevant =
      project.project_type === "mod" || project.project_type === "modpack";

    return (
      !loaderRelevant ||
      loaders.length === 0 ||
      loaders.includes(profileLoader)
    );
  }

  getCompatibleVersions(
    profile: KableProfile,
    project: Project,
  ): ProjectVersion[] {
    return project.versions.filter((version) =>
      this.isVersionCompatible(profile, version, project.project_type),
    );
  }

  getLatestCompatibleVersion(
    profile: KableProfile,
    project: Project,
  ): ProjectVersion | null {
    const compatibleVersions = this.getCompatibleVersions(
      profile,
      project,
    );

    return (
      [...compatibleVersions].sort(
        (a, b) =>
          new Date(b.date_published).getTime() -
          new Date(a.date_published).getTime(),
      )[0] ?? null
    );
  }

  isVersionCompatible(
    profile: KableProfile,
    version: ProjectVersion,
    projectType: ProjectType,
  ): boolean {
    const minecraftVersion = profile.version.minecraft_version;

    if (
      minecraftVersion &&
      !version.game_versions.includes(minecraftVersion)
    ) {
      return false;
    }

    const loaderRelevant =
      projectType === "mod" || projectType === "modpack";

    if (!loaderRelevant) {
      return true;
    }

    const profileLoader = String(profile.version.loader)
      .toLowerCase()
      .replace(/^iris_/, "");

    return version.loaders.some(
      (loader) =>
        loader.toLowerCase().replace(/^iris_/, "") === profileLoader,
    );
  }

  async destroy(): Promise<void> {
    this.unlisten?.();
    this.unlisten = null;
    this.resetProfile(null);
  }

  async select(profile: KableProfile | null): Promise<void> {
    this.resetProfile(profile?.id ?? null);

    if (!profile) {
      log(
        "[ProjectsService] selected profile changed to null with 0 projects loaded",
      );
      return;
    }

    const generation = this.profileGeneration;

    try {
      await this.load(profile, SUPPORTED_PROJECT_TYPES[0]);
    } catch (err) {
      error("[ProjectsService] Failed to load selected profile", err);
      return;
    }

    if (!this.isCurrentProfile(profile.id, generation)) {
      return;
    }

    log(
      "[ProjectsService] selected profile changed to",
      profile.metadata.name,
      "with",
      this.projects.length,
      "projects loaded",
    );
  }

  async getModrinthCategories(): Promise<string[]> {
    try {
      return await api.getModrinthCategories();
    } catch (err) {
      error("Failed to get Modrinth categories", err);
      throw err;
    }
  }

  async getModrinthLoaders(): Promise<string[]> {
    try {
      return await api.getModrinthLoaders();
    } catch (err) {
      error("Failed to get Modrinth loaders", err);
      throw err;
    }
  }

  async getModrinthGameVersions(): Promise<string[]> {
    try {
      return await api.getModrinthGameVersions();
    } catch (err) {
      error("Failed to get Modrinth game versions", err);
      throw err;
    }
  }

  async getModrinthProjectTypes(): Promise<string[]> {
    try {
      return await api.getModrinthProjectTypes();
    } catch (err) {
      error("Failed to get Modrinth project types", err);
      throw err;
    }
  }

  async getModrinthSideTypes(): Promise<string[]> {
    try {
      return await api.getModrinthSideTypes();
    } catch (err) {
      error("Failed to get Modrinth side types", err);
      throw err;
    }
  }

  async listLikedProjects(): Promise<Project[]> {
    try {
      return await api.listLikedProjects();
    } catch (err) {
      error("Failed to list liked projects", err);
      throw err;
    }
  }

  async likeProject(
    projectId: string,
    projectType: ProjectType,
  ): Promise<boolean> {
    try {
      return await api.likeProject(projectId, projectType);
    } catch (err) {
      error("Failed to like project", err);
      throw err;
    }
  }

  async unlikeProject(
    projectId: string,
    projectType: ProjectType,
  ): Promise<boolean> {
    try {
      return await api.unlikeProject(projectId, projectType);
    } catch (err) {
      error("Failed to unlike project", err);
      throw err;
    }
  }

  async toggleLike(
    projectId: string,
    projectType: ProjectType,
  ): Promise<boolean> {
    try {
      return await api.toggleLike(projectId, projectType);
    } catch (err) {
      error("Failed to toggle like for project", err);
      throw err;
    }
  }
}
