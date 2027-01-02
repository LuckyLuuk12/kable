<script lang="ts">
import { app, ProjectGalleryModal, ProjectModal, ProjectVersionsModal, type KableProfile, type Project } from "#lib";

let {
  profile = null,
  project,
}: {
  profile?: KableProfile | null;
  project: Project;
} = $props();

let installing = $state(false);
let liking = $state(false);
let isUpdateAvailable = $state(false);
let updateCheckPending = $state(false);

/*
 * The installed project comes from ProjectsService, which is the
 * authoritative frontend representation of what is installed for
 * the selected profile.
 */
let installed = $derived(profile ? (app.projectsService.all.find((p) => p.project.project_id === project.project_id) ?? null) : null);

let isInstalled = $derived(installed !== null);

/*
 * Find the installed version from the currently browsed project first.
 *
 * The project returned by the browser contains the current Modrinth
 * version data. Fall back to the installed project's embedded version
 * data if necessary.
 */
let installedVersion = $derived.by(() => {
  if (!installed) return null;

  return (
    project.versions.find((version) => version.id === installed.version_id) ?? installed.project.versions.find((version) => version.id === installed.version_id) ?? null
  );
});

// An estimate, because search results come without their versions. Installing looks up the actual version.
let mayBeCompatible = $derived(profile ? app.projectsService.mayBeCompatible(profile, project) : false);

let hasGallery = $derived((project.gallery?.length ?? 0) > 0);

/*
 * There is something installable only when the project seems to
 * support the current profile.
 */
let canInstall = $derived(!isInstalled && mayBeCompatible);

/*
 * Only show the update action when the backend found a compatible
 * update.
 */
let canUpdate = $derived(isInstalled && isUpdateAvailable);

async function install() {
  if (!profile || installing) return;

  if (installed && !isUpdateAvailable) return;

  installing = true;

  try {
    // Never use project.latest_version here, because it may not support the profile.
    const version = await app.projectsService.findLatestCompatibleVersion(profile, project);

    if (!version) {
      app.notificationService.error(`${project.title} has no version for this profile.`);
      return;
    }

    if (installed) {
      /*
       * Pass the selected Modrinth version ID explicitly.
       *
       * The backend then validates the ID against the profile and
       * downloads exactly that version.
       */
      await app.projectsService.update(profile, installed, version.id);
    } else {
      /*
       * Explicitly install the newest compatible version rather than
       * allowing the backend/download layer to fall back to
       * project.latest_version.
       */
      await app.projectsService.install(profile, { ...project, versions: [version] }, version.id);
    }
  } finally {
    installing = false;
  }
}

async function toggleLike() {
  if (liking) return;

  liking = true;

  try {
    await app.projectsService.toggleLike(project.project_id, project.project_type);
  } finally {
    liking = false;
  }
}

function showDetails() {
  app.show(ProjectModal, {
    profile,
    project,
  });
}

function showVersions() {
  app.show(ProjectVersionsModal, {
    profile,
    project,
  });
}

function showGallery() {
  if (!hasGallery) return;

  app.show(ProjectGalleryModal, {
    project,
  });
}

$effect(() => {
  const currentProfile = profile;
  const currentInstalled = installed;

  if (!currentProfile || !currentInstalled) {
    isUpdateAvailable = false;
    updateCheckPending = false;
    return;
  }

  let cancelled = false;

  updateCheckPending = true;
  isUpdateAvailable = false;

  app.projectsService
    .hasUpdate(currentProfile, currentInstalled)
    .then((hasUpdate) => {
      if (!cancelled) {
        isUpdateAvailable = hasUpdate;
      }
    })
    .catch((error) => {
      if (!cancelled) {
        // An unexpected check failure must not be treated as proof
        // that the project is up to date.
        console.error("Failed to check project update:", error);
        isUpdateAvailable = false;
      }
    })
    .finally(() => {
      if (!cancelled) {
        updateCheckPending = false;
      }
    });

  return () => {
    cancelled = true;
  };
});
</script>

<article class:installed class="project-card">
  <button class="project-main" type="button" onclick={showDetails}>
    <div class="project-icon">
      {#if project.icon_url}
        <img src={project.icon_url} alt="" loading="lazy" />
      {:else}
        <div class="icon-placeholder">
          {project.title.charAt(0).toUpperCase()}
        </div>
      {/if}
    </div>

    <div class="project-content">
      <div class="project-header">
        <h3>{project.title}</h3>

        {#if isInstalled}
          <span class="installed-badge">Installed</span>
        {/if}
      </div>

      <p class="description">
        {project.description}
      </p>

      <div class="metadata">
        <span>{project.author}</span>

        <span class="separator">•</span>

        <span>
          {project.downloads.toLocaleString()} downloads
        </span>

        {#if project.latest_version}
          <span class="separator">•</span>
          <span>{project.latest_version}</span>
        {/if}
      </div>

      {#if project.display_categories?.length}
        <div class="categories">
          {#each project.display_categories.slice(0, 3) as category (category)}
            <span>{category}</span>
          {/each}
        </div>
      {/if}
    </div>
  </button>

  <div class="actions">
    {#if installed}
      <span class="installed-version">
        {installedVersion?.version_number ?? installed.version_id}
      </span>
    {/if}

    <button class="action-button" type="button" disabled={liking} onclick={toggleLike} title="Like project"> Like </button>

    {#if hasGallery}
      <button class="action-button" type="button" onclick={showGallery}> Gallery </button>
    {/if}

    <button class="action-button" type="button" onclick={showVersions}> Versions </button>

    {#if profile && (canInstall || canUpdate)}
      <button
        class="action-button primary"
        type="button"
        disabled={installing}
        onclick={install}
        title={canUpdate ? "Update to the latest compatible version" : "Install the latest compatible version"}
      >
        {#if installing}
          {canUpdate ? "Updating..." : "Installing..."}
        {:else if canUpdate}
          Update
        {:else}
          Install
        {/if}
      </button>
    {/if}
  </div>
</article>

<style lang="scss">
.project-card {
  display: flex;
  flex-direction: column;
  justify-content: space-between;
  gap: $space-md;

  padding: $space-md;

  border: 1px solid $color-border-muted;
  border-radius: $radius-xl;

  background: $color-surface-1;
  color: $color-text;

  transition:
    border-color $motion-sm $motion-ease-in-out,
    background $motion-sm $motion-ease-in-out,
    box-shadow $motion-sm $motion-ease-in-out,
    opacity $motion-sm $motion-ease-in-out;

  &:hover {
    border-color: $color-border;
    background: $color-surface-2;
  }

  &.installed {
    border-color: $color-accent-muted;
    opacity: 0.475;

    &:hover {
      border-color: $color-accent;
      background: $color-surface-2;
      opacity: 0.88;
    }
  }
}

.project-main {
  display: flex;
  width: 100%;
  min-width: 0;
  gap: $space-md;

  padding: 0;

  border: 0;
  background: transparent;
  color: inherit;

  text-align: left;
  cursor: pointer;

  &:focus-visible {
    outline: 2px solid $color-focus;
    outline-offset: 4px;
    border-radius: $radius-md;
  }
}

.project-icon {
  flex: 0 0 64px;

  width: 64px;
  height: 64px;

  overflow: hidden;
  border-radius: $radius-lg;

  background: $color-surface-2;

  img {
    display: block;

    width: 100%;
    height: 100%;

    object-fit: cover;
  }
}

.icon-placeholder {
  display: flex;
  align-items: center;
  justify-content: center;

  width: 100%;
  height: 100%;

  color: $color-text;

  font-size: $font-2xl;
  font-weight: 700;
}

.project-content {
  flex: 1;
  min-width: 0;
}

.project-header {
  display: flex;
  align-items: center;
  gap: $space-sm;

  margin-bottom: $space-xs;

  h3 {
    min-width: 0;
    margin: 0;

    overflow: hidden;

    font-size: $font-md;
    font-weight: 600;
    line-height: $font-line-tight;

    white-space: nowrap;
    text-overflow: ellipsis;
  }
}

.installed-badge {
  flex: 0 0 auto;

  padding: $space-2xs $space-sm;

  border-radius: $radius-round;

  background: $color-selected;
  color: $color-accent-muted;

  font-size: $font-2xs;
  font-weight: 600;
  line-height: $font-line-normal;
  text-transform: uppercase;
}

.description {
  display: -webkit-box;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
  line-clamp: 2;

  margin: 0;

  overflow: hidden;

  color: $color-text-muted;

  font-size: $font-xs;
  line-height: $font-line-normal;
}

.metadata {
  display: flex;
  align-items: center;
  gap: $space-sm;

  margin-top: $space-sm;

  overflow: hidden;

  color: $color-placeholder;

  font-size: $font-2xs;
  line-height: $font-line-tight;

  span {
    overflow: hidden;

    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .separator {
    flex: 0 0 auto;
    color: $color-border;
  }
}

.categories {
  display: flex;
  gap: $space-xs;

  margin-top: $space-sm;

  overflow: hidden;

  span {
    flex: 0 0 auto;

    padding: $space-2xs $space-sm;

    border-radius: $radius-md;

    background: $color-surface-2;
    color: $color-text-muted;

    font-size: $font-2xs;
    line-height: $font-line-tight;
  }
}

.actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: flex-end;
  gap: $space-xs;
}

.installed-version {
  max-width: 140px;

  margin-right: auto;

  overflow: hidden;

  color: $color-placeholder;

  font-family: $font-mono;
  font-size: $font-2xs;

  white-space: nowrap;
  text-overflow: ellipsis;
}

.action-button {
  flex: 0 0 auto;

  min-height: 28px;
  padding: 0 $space-sm;

  border: 1px solid $color-border-muted;
  border-radius: $radius-md;

  background: $color-surface-2;
  color: $color-text-muted;

  font: inherit;
  font-size: $font-2xs;
  font-weight: 500;

  cursor: pointer;

  transition:
    background $motion-sm $motion-ease-in-out,
    border-color $motion-sm $motion-ease-in-out,
    color $motion-sm $motion-ease-in-out,
    opacity $motion-sm $motion-ease-in-out;

  &:hover:not(:disabled) {
    border-color: $color-border;
    background: $color-surface-3;
    color: $color-text;
  }

  &:active:not(:disabled) {
    transform: translateY(1px);
  }

  &:focus-visible {
    outline: 2px solid $color-focus;
    outline-offset: 2px;
  }

  &:disabled {
    cursor: default;
    opacity: 0.45;
  }

  &.primary {
    border-color: $color-accent;
    background: $color-accent;
    color: $color-text;

    &:hover:not(:disabled) {
      border-color: $color-accent-hover;
      background: $color-accent-hover;
    }

    &:active:not(:disabled) {
      background: $color-accent-active;
    }

    &:disabled {
      opacity: 0.5;
    }
  }
}

@media (max-width: 600px) {
  .project-card {
    padding: $space-md;
  }

  .project-icon {
    flex-basis: 52px;

    width: 52px;
    height: 52px;
  }

  .actions {
    flex-wrap: wrap;
  }

  .installed-version {
    width: 100%;
    margin-right: 0;
    margin-bottom: $space-2xs;
  }
}
</style>
