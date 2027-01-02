<!--
@component

Project management page for a specific project type.

Provides:
- Profile selection
- Installed/browse/liked navigation
- Project browsing
- Installed project management
- Liked project management
- Profile launching
-->

<script lang="ts">
import { type CompatibilityChange, type KableProfile, type KableProject, type ProjectType, type UpdateMap, app, debug, error, Icon, warn } from "#lib";
import { untrack } from "svelte";
import { SvelteSet } from "svelte/reactivity";

import InstalledProjects from "./InstalledProjects.svelte";
import LikedProjects from "./LikedProjects.svelte";
import ProfilePicker from "./ProfilePicker.svelte";
import ProjectCompatibilityModal from "./ProjectCompatibilityModal.svelte";
import ProjectsBrowser from "./ProjectsBrowser.svelte";
import ProjectUpdatesModal from "./ProjectUpdatesModal.svelte";

let {
  projectType = "mod",
}: {
  projectType: ProjectType;
} = $props();

let currentTab: "installed" | "browse" | "liked" = $state("installed");

let profileId = $state<string | null>(app.projectsService.loadedForProfileId);

let profile = $derived(app.profilesService.profiles.find((p) => p.id === profileId) ?? null);

let installedProjects = $derived(app.projectsService.getByType(projectType));

let pickerCollapsed = $state(false);

let projectLabel = $derived(projectType === "mod" ? "Mods" : projectType === "resourcepack" ? "Resource Packs" : projectType === "shader" ? "Shaders" : "Modpacks");

let refreshing = $state(false);
let updatingAll = $state(false);
let checkingUpdates = $state(false);
let validating = $state(false);

let busy = $derived(refreshing || updatingAll || checkingUpdates || validating);

let updates = $state.raw<UpdateMap[]>([]);
let availableUpdates = $derived(updates.length);
// If we don't use state the installed cards don't get update border color.
// eslint-disable-next-line svelte/no-unnecessary-state-wrap
let availableUpdateKeys = $state<SvelteSet<string>>(new SvelteSet());

let updateCheckError = $state(false);

/**
 * Tracks concurrent update checks so automatic checks and explicit actions
 * can share the same request for a given profile and project type.
 */
// eslint-disable-next-line svelte/prefer-svelte-reactivity
const updateChecksInFlight = new Map<string, Promise<UpdateMap[]>>();

/**
 * Invalidates automatic update-check results when the selection changes.
 */
let updateEffectGeneration = 0;

/**
 * Produces the same identity used by InstalledProjects when matching
 * update results to installed projects.
 */
function updateKey(project: KableProject): string {
  return `${project.project.project_type}:${project.project.project_id}:${project.filename}`;
}

/**
 * Clears update state for the currently selected view.
 */
function clearUpdateState(): void {
  updates = [];
  availableUpdateKeys = new SvelteSet();
  updateCheckError = false;
}

/**
 * Checks for updates and publishes the result only if it still belongs
 * to the currently selected profile and project type.
 */
async function refreshUpdateCount(currentProfile: KableProfile | null, requestedType: ProjectType = projectType, force = false): Promise<void> {
  if (!currentProfile) {
    if (profileId === null) {
      clearUpdateState();
    }

    return;
  }

  const key = `${currentProfile.id}:${requestedType}:${force}`;

  let request = updateChecksInFlight.get(key);

  if (!request) {
    request = app.projectsService.checkUpdates(currentProfile, requestedType, force);

    updateChecksInFlight.set(key, request);
  }

  try {
    const found = await request;

    if (profileId !== currentProfile.id || projectType !== requestedType) {
      return;
    }

    const available = found.filter((entry) => entry.update !== null);

    availableUpdateKeys = new SvelteSet(available.map((entry) => updateKey(entry.kable_project)));

    updates = available;
    updateCheckError = false;
  } catch (err) {
    if (profileId === currentProfile.id && projectType === requestedType) {
      clearUpdateState();
      updateCheckError = true;
    }

    throw err;
  } finally {
    if (updateChecksInFlight.get(key) === request) {
      updateChecksInFlight.delete(key);
    }
  }
}

async function checkForUpdates(): Promise<void> {
  const currentProfile = profile;
  const requestedType = projectType;

  if (!currentProfile || busy) {
    return;
  }

  checkingUpdates = true;

  try {
    await refreshUpdateCount(currentProfile, requestedType, true);

    debug("[ProjectsPage] Checked for updates for profile:", currentProfile.id);
  } catch (err) {
    error("[ProjectsPage] Failed to check for updates for profile:", currentProfile.id, err);
  } finally {
    checkingUpdates = false;
  }
}

async function refresh(): Promise<void> {
  const currentProfile = profile;
  const requestedType = projectType;

  if (!currentProfile || busy) {
    return;
  }

  const requestedProfileId = currentProfile.id;

  refreshing = true;

  try {
    await app.profilesService.refreshProfiles(true);

    if (profileId !== requestedProfileId || projectType !== requestedType) {
      return;
    }

    const refreshedProfile = app.profilesService.profiles.find((candidate) => candidate.id === requestedProfileId) ?? null;

    if (!refreshedProfile) {
      clearUpdateState();

      warn("[ProjectsPage] Selected profile no longer exists:", requestedProfileId);

      return;
    }

    await app.projectsService.load(refreshedProfile, requestedType, true);

    if (profileId !== requestedProfileId || projectType !== requestedType) {
      return;
    }

    await refreshUpdateCount(refreshedProfile, requestedType, true);

    debug("[ProjectsPage] Refreshed projects for profile:", requestedProfileId);
  } catch (err) {
    error("[ProjectsPage] Failed to refresh projects for profile:", requestedProfileId, err);
  } finally {
    refreshing = false;
  }
}

/**
 * Shows the updates that were found, or looks for them when there are none yet.
 */
function showUpdates(): void {
  const currentProfile = profile;
  const requestedType = projectType;

  if (!currentProfile || busy) {
    return;
  }

  if (availableUpdates === 0) {
    void checkForUpdates();
    return;
  }

  void app.show(ProjectUpdatesModal, {
    profile: currentProfile,
    updates,
    label: projectLabel.toLowerCase(),
    onUpdate: () => void updateAll(currentProfile, requestedType),
  });
}

async function updateAll(currentProfile: KableProfile, requestedType: ProjectType): Promise<void> {
  if (busy) {
    return;
  }

  const requestedProfileId = currentProfile.id;

  updatingAll = true;

  try {
    await app.projectsService.updateAll(currentProfile, requestedType);

    if (profileId !== requestedProfileId || projectType !== requestedType) {
      return;
    }

    await refreshUpdateCount(currentProfile, requestedType);

    debug("[ProjectsPage] Updated all projects for profile:", requestedProfileId);
  } catch (err) {
    error("[ProjectsPage] Failed to update all projects for profile:", requestedProfileId, err);
  } finally {
    updatingAll = false;
  }
}

async function validateCompatibility(): Promise<void> {
  const currentProfile = profile;

  if (!currentProfile || busy) {
    return;
  }

  validating = true;

  try {
    const report = await app.projectsService.checkCompatibility(currentProfile);

    if (profileId === currentProfile.id) {
      void app.show(ProjectCompatibilityModal, {
        profile: currentProfile,
        report,
        onApply: (changes: CompatibilityChange[]) => applyCompatibilityChanges(currentProfile, changes),
      });
    }
  } catch (err) {
    error("[ProjectsPage] Failed to validate compatibility for profile:", currentProfile.id, err);
  } finally {
    validating = false;
  }
}

async function applyCompatibilityChanges(currentProfile: KableProfile, changes: CompatibilityChange[]): Promise<void> {
  validating = true;

  try {
    await app.projectsService.applyCompatibilityChanges(currentProfile, changes);

    // The changes are in place, so a failure from here on only affects what is displayed.
    await reloadProjects(currentProfile.id).catch((err) => error("[ProjectsPage] Failed to reload projects for profile:", currentProfile.id, err));
  } finally {
    validating = false;
  }
}

/**
 * Shows the current state of a profile without fetching project details from Modrinth again.
 */
async function reloadProjects(requestedProfileId: string): Promise<void> {
  await app.profilesService.refreshProfiles(true);

  if (profileId !== requestedProfileId || !profile) {
    return;
  }

  await app.projectsService.select(profile);
  await refreshUpdateCount(profile);
}

function launch(): void {
  const currentProfile = profile;

  if (!currentProfile) {
    return;
  }

  app.launcherService.launch(currentProfile);
}

/**
 * Synchronizes the selected profile and maintains update information.
 *
 * Only profileId and projectType are tracked as dependencies.
 * Service reads are intentionally untracked.
 */
$effect(() => {
  const selectedProfileId = profileId;
  const selectedType = projectType;
  const generation = ++updateEffectGeneration;

  if (!selectedProfileId) {
    clearUpdateState();
    return;
  }

  untrack(() => {
    void (async () => {
      try {
        let selectedProfile = app.profilesService.profiles.find((candidate) => candidate.id === selectedProfileId) ?? null;

        if (!selectedProfile) {
          if (generation === updateEffectGeneration) {
            clearUpdateState();
          }

          return;
        }

        if (app.projectsService.loadedForProfileId !== selectedProfileId) {
          clearUpdateState();

          await app.projectsService.select(selectedProfile);

          if (generation !== updateEffectGeneration) {
            return;
          }

          selectedProfile = app.profilesService.profiles.find((candidate) => candidate.id === selectedProfileId) ?? null;
        }

        if (!selectedProfile || generation !== updateEffectGeneration) {
          return;
        }

        await refreshUpdateCount(selectedProfile, selectedType);
      } catch (err) {
        if (generation !== updateEffectGeneration) {
          return;
        }

        error("[ProjectsPage] Failed to synchronize project state:", selectedProfileId, err);

        clearUpdateState();
        updateCheckError = true;
      }
    })();
  });
});
</script>

<div class={`${projectType}-page page`}>
  <aside class:collapsed={pickerCollapsed} class="profile-panel">
    <header class="profile-panel-header">
      {#if !pickerCollapsed}
        <div class="profile-heading">
          <h2>Profile</h2>

          {#if profile}
            <span>{profile.metadata.name}</span>
          {:else}
            <span>Select a profile</span>
          {/if}
        </div>
      {/if}

      <button
        class="collapse-button"
        type="button"
        onclick={() => (pickerCollapsed = !pickerCollapsed)}
        aria-label={pickerCollapsed ? "Expand profile picker" : "Collapse profile picker"}
        title={pickerCollapsed ? "Expand profile picker" : "Collapse profile picker"}
      >
        <Icon name={pickerCollapsed ? "chevron-right" : "chevron-left"} />
      </button>
    </header>

    {#if !pickerCollapsed}
      <div class="profile-picker">
        <ProfilePicker bind:profileId />
      </div>
    {/if}
  </aside>

  <main class="content">
    <header class="page-header">
      <nav class="navigation" aria-label="Project view">
        <button class="tab-btn" class:active={currentTab === "installed"} type="button" onclick={() => (currentTab = "installed")}>
          Installed<span class="tab-project">&nbsp;{projectLabel}</span>
        </button>

        <button class="tab-btn" class:active={currentTab === "browse"} type="button" onclick={() => (currentTab = "browse")}>
          Browse<span class="tab-project">&nbsp;{projectLabel}</span>
        </button>

        <button class="tab-btn" class:active={currentTab === "liked"} type="button" onclick={() => (currentTab = "liked")}>
          Liked<span class="tab-project">&nbsp;{projectLabel}</span>
        </button>
      </nav>

      {#if profile}
        <div class="profile-actions">
          {#if projectType === "mod"}
            <button
              class="update-all-btn"
              class:updating={validating}
              type="button"
              onclick={validateCompatibility}
              disabled={busy}
              title="Check whether the enabled mods work together and find the best compatible set"
            >
              <Icon name="check" size="sm" />

              <span class="action-label">Validate<span class="action-detail">&nbsp;compatibility</span></span>

              {#if validating}
                <span class="update-progress" aria-hidden="true"></span>
              {/if}
            </button>
          {/if}

          <button
            class="update-all-btn"
            class:updating={updatingAll || checkingUpdates}
            type="button"
            onclick={showUpdates}
            disabled={busy}
            aria-label={availableUpdates > 0 ? `Show ${projectLabel.toLowerCase()} updates (${availableUpdates})` : `Check for ${projectLabel.toLowerCase()} updates`}
            title={availableUpdates > 0
              ? `Show ${availableUpdates} available ${projectLabel.toLowerCase()} ${availableUpdates === 1 ? "update" : "updates"}`
              : `Check for ${projectLabel.toLowerCase()} updates`}
          >
            {#if availableUpdates > 0}
              <Icon name="download" size="sm" />

              <span class="action-label">{updatingAll ? "Updating" : "Show updates"}</span>

              <span class="update-count">
                ({availableUpdates})
              </span>
            {:else}
              <span class="update-all-icon">
                <Icon name="refresh" size="sm" />
              </span>

              <span class="action-label">
                {updateCheckError ? "Retry update check" : "Check for updates"}
              </span>
            {/if}

            {#if updatingAll || checkingUpdates}
              <span class="update-progress" aria-hidden="true"></span>
            {/if}
          </button>

          <span class="projects-count">
            {#if app.projectsService.projects.length > 0}
              {app.projectsService.projects.length}
              {projectLabel.toLowerCase()} installed
            {:else}
              No {projectLabel.toLowerCase()} installed
            {/if}
          </span>

          <span class="selected-profile">
            {profile.metadata.name}
          </span>

          <button class="refresh-btn" type="button" onclick={refresh} disabled={busy} class:loading={refreshing} aria-label="Refresh" title="Refresh">
            <Icon name="refresh" size="sm" />
          </button>

          <button class="launch-btn" type="button" onclick={launch} aria-label="Launch {profile.metadata.name}" title="Launch {profile.metadata.name}">
            <Icon name="play" size="sm" />
            <span class="launch-label">Launch</span>
          </button>
        </div>
      {/if}
    </header>

    <div class="tab-content">
      <div class="tab-panel" class:active={currentTab === "installed"}>
        <InstalledProjects {profile} {profileId} {projectType} updateKeys={availableUpdateKeys} />
      </div>

      <div class="tab-panel" class:active={currentTab === "browse"}>
        <ProjectsBrowser {profile} {profileId} {projectType} />
      </div>

      <div class="tab-panel" class:active={currentTab === "liked"}>
        <LikedProjects {profile} {profileId} {projectType} {installedProjects} />
      </div>
    </div>
  </main>
</div>

<style lang="scss">
.page {
  display: flex;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  color: $color-text;
}

.profile-panel {
  display: flex;
  flex: 0 0 300px;
  flex-direction: column;
  width: 300px;
  min-width: 240px;
  height: 100%;
  overflow: hidden;
  border-right: 1px solid $color-border;
  background: $color-surface-1;
  transition:
    width $motion-md $motion-ease-in-out,
    min-width $motion-md $motion-ease-in-out,
    flex-basis $motion-md $motion-ease-in-out;

  &.collapsed {
    flex-basis: fit-content;
    width: fit-content;
    min-width: fit-content;
  }
}

.profile-panel-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: $space-sm;
  flex: 0 0 auto;
  height: $layout-tabbar-height;
  padding: $space-md;
  border-bottom: 1px solid $color-border-muted;
}

.profile-heading {
  display: flex;
  flex-direction: column;
  min-width: 0;

  h2 {
    margin: 0;
    font-size: $font-sm;
    font-weight: 600;
  }

  span {
    margin-top: $space-1;
    overflow: hidden;
    color: $color-text-muted;
    font-size: $font-2xs;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
}

.collapse-button {
  display: flex;
  align-items: center;
  justify-content: center;
  flex: 0 0 auto;
  width: 32px;
  height: 32px;
  padding: 0;
  border: 1px solid transparent;
  border-radius: $radius-md;
  background: transparent;
  color: $color-text-muted;
  cursor: pointer;

  &:hover {
    border-color: $color-border;
    background: $color-hover;
    color: $color-text;
  }

  &:focus-visible {
    outline: 2px solid $color-focus;
    outline-offset: 2px;
  }
}

.profile-picker {
  flex: 1 1 auto;
  min-height: 0;
  overflow: hidden;
}

.content {
  display: flex;
  flex: 1 1 auto;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
}

.page-header {
  container: page-header / inline-size;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: $space-lg;
  flex: 0 0 auto;
  height: $layout-tabbar-height;
  border-bottom: 1px solid $color-border;
}

.navigation {
  display: flex;
  flex: 0 0 auto;
  align-items: center;
}

.tab-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: $space-sm $space-md;
  border-right: 1px solid transparent;
  border-radius: unset !important;
  background: transparent;
  color: $color-text-muted;
  font: inherit;
  font-size: $font-sm;
  white-space: nowrap;
  cursor: pointer;
  transition:
    background $motion-sm $motion-ease-in-out,
    color $motion-sm $motion-ease-in-out,
    border-color $motion-sm $motion-ease-in-out;

  &:hover {
    background: $color-hover;
    color: $color-text;
  }

  &.active {
    border-color: $color-border;
    background: $color-surface-2;
    color: $color-text;
  }

  &:focus-visible {
    outline: 2px solid $color-focus;
    outline-offset: 2px;
  }
}

.profile-actions {
  display: flex;
  align-items: center;
  gap: $space-md;
  min-width: 0;

  // Only the texts about the profile may get shorter.
  > button {
    flex: 0 0 auto;
    white-space: nowrap;
  }
}

.selected-profile,
.projects-count {
  max-width: 220px;
  overflow: hidden;
  color: $color-text-muted;
  font-size: $font-xs;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.projects-count {
  padding-right: $space-md;
  border-right: 1px solid $color-border-muted;
}

.update-all-btn {
  position: relative;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: $space-sm;
  overflow: hidden;
  padding: $space-sm $space-md;
  border: 1px solid transparent;
  border-radius: $radius-md;
  background: transparent;
  color: $color-text-muted;
  font: inherit;
  font-size: $font-xs;
  cursor: pointer;

  &:hover:not(:disabled) {
    border-color: $color-border;
    background: $color-hover;
    color: $color-text;
  }

  &:focus-visible {
    outline: 2px solid $color-focus;
    outline-offset: 2px;
  }

  &:disabled {
    opacity: 0.6;
    cursor: wait;
  }

  &.updating {
    border-color: $color-success;
    color: $color-success;
    cursor: wait;
  }
}

.update-all-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;

  .updating & {
    animation: update-icon-spin 1s linear infinite;
  }
}

.update-count {
  color: $color-warning;
  font-weight: 600;
}

.update-progress {
  position: absolute;
  right: 0;
  bottom: 0;
  left: 0;
  height: 2px;
  overflow: hidden;
  pointer-events: none;
  background: transparent;

  &::before {
    position: absolute;
    top: 0;
    left: -40%;
    width: 40%;
    height: 100%;
    background: $color-success;
    content: "";
    animation: update-progress 1.4s $motion-ease-in-out infinite;
  }
}

.refresh-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: $space-sm;
  border: 1px solid transparent;
  border-radius: $radius-md;
  background: transparent;
  color: $color-text-muted;
  font: inherit;
  font-size: $font-sm;
  cursor: pointer;

  &:hover {
    border-color: $color-border;
    background: $color-hover;
  }

  &:focus-visible {
    outline: 2px solid $color-focus;
    outline-offset: 2px;
  }

  &:disabled {
    opacity: 0.6;
    cursor: not-allowed;
  }

  &.loading {
    color: $color-accent;
    animation: spin 1s linear infinite;
  }
}

@keyframes spin {
  from {
    transform: rotate(0deg);
  }

  to {
    transform: rotate(360deg);
  }
}

@keyframes update-icon-spin {
  from {
    transform: rotate(0deg);
  }

  to {
    transform: rotate(360deg);
  }
}

@keyframes update-progress {
  0% {
    left: -40%;
  }

  50% {
    left: 60%;
  }

  100% {
    left: 100%;
  }
}

.launch-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: $space-sm;
  padding: $space-sm $space-md;
  border: 1px solid transparent;
  border-radius: $radius-md;
  background: transparent;
  color: $color-success;
  font: inherit;
  font-size: $font-sm;
  cursor: pointer;

  &:hover {
    border-color: $color-border;
    background: $color-hover;
  }

  &:focus-visible {
    outline: 2px solid $color-focus;
    outline-offset: 2px;
  }
}

.tab-content {
  flex: 1 1 auto;
  min-width: 0;
  min-height: 0;
  overflow: auto;
  padding: $space-lg;

  .tab-panel {
    display: none;
    width: 100%;
    height: 100%;
    min-width: 0;
    min-height: 0;

    &.active {
      display: flex;
    }
  }
}

@media (max-width: 720px) {
  .profile-panel {
    flex-basis: 200px;
    width: 200px;
    min-width: 200px;

    &.collapsed {
      flex-basis: 60px;
      width: 60px;
      min-width: 60px;
    }
  }
}

// The header leaves out the least important things first when it gets narrower.
@container page-header (max-width: 1160px) {
  .selected-profile {
    display: none;
  }
}

@container page-header (max-width: 1040px) {
  .projects-count {
    display: none;
  }
}

@container page-header (max-width: 900px) {
  .tab-project,
  .action-detail {
    display: none;
  }

  .profile-actions {
    gap: $space-sm;
  }
}

@container page-header (max-width: 680px) {
  .action-label {
    display: none;
  }
}

@container page-header (max-width: 460px) {
  .launch-label {
    display: none;
  }

  .tab-btn,
  .update-all-btn,
  .launch-btn {
    padding-inline: $space-sm;
  }

  .profile-actions {
    gap: 0;
  }
}
</style>
