<!-- @component
ProfilesList - Displays list or grid of Minecraft profiles.

Shows profiles with options to launch, duplicate, delete, export,
create shortcuts, and favorite. Clicking a card opens its edit modal.

@prop {boolean} [isGrid=false] - Display profiles in grid layout
@prop {boolean} [isSmall=false] - Use compact display mode
@prop {string | null} [error=null] - Error message to display
@prop {number | null} [limit=null] - Maximum number of profiles to display
-->
<script lang="ts">
import { app, clickSound, error, errorSound, Icon, Image, launchSound, log, type KableProfile } from "#lib";
import { pranks } from "#lib/events/pranks.svelte.js";
import { save } from "@tauri-apps/plugin-dialog";
import EditProfileModal from "./EditProfileModal.svelte";

let {
  isGrid = false,
  isSmall = false,
  errorMessage = null,
  limit = null,
}: {
  isGrid?: boolean;
  isSmall?: boolean;
  errorMessage?: string | null;
  limit?: number | null;
} = $props();

let isLoading = $derived(app.profilesService.loading || app.launcherService.loadingVersions);

let profiles = $derived.by(() => {
  const availableProfiles = [...app.profilesService.profiles];

  availableProfiles.sort((a, b) => {
    if (a.metadata.favorite !== b.metadata.favorite) {
      return a.metadata.favorite ? -1 : 1;
    }

    const aLastPlayed = a.metadata.last_used ? new Date(a.metadata.last_used).getTime() : 0;

    const bLastPlayed = b.metadata.last_used ? new Date(b.metadata.last_used).getTime() : 0;

    return bLastPlayed - aLastPlayed;
  });

  return limit == null ? availableProfiles : availableProfiles.slice(0, limit);
});

$effect(() => {
  if (pranks.isOn) pranks.flipOne(profiles.map((profile) => profile.id));
});

function editProfile(profile: KableProfile) {
  app.show(EditProfileModal, { profileProp: profile });
}

/**
 * Cards are clickable, but their action buttons must retain their own behavior.
 * This also avoids having to add stopPropagation() to every button.
 */
function handleCardClick(event: MouseEvent, profile: KableProfile) {
  const target = event.target;

  if (target instanceof Element && target.closest("button")) {
    return;
  }

  editProfile(profile);
}

function handleCardKeydown(event: KeyboardEvent, profile: KableProfile) {
  // Only handle keyboard input directed at the card itself.
  // Buttons inside the card should keep their normal keyboard behavior.
  if (event.target !== event.currentTarget) {
    return;
  }

  if (event.key === "Enter" || event.key === " ") {
    event.preventDefault();
    editProfile(profile);
  }
}

async function duplicateProfile(profile: KableProfile) {
  await app.profilesService.createProfile({
    base: {
      type: "existing_profile",
      profile_id: profile.id,
    },
  });
}

async function exportProfile(profile: KableProfile) {
  try {
    const profileName = profile.metadata.name || profile.version.id;
    const safeFileName =
      profileName
        .replace(/[<>:"/\\|?*\x00-\x1f]/g, "_")
        .replace(/[. ]+$/, "")
        .trim() || "minecraft-profile";

    const destination = await save({
      title: "Export Minecraft Profile",
      defaultPath: `${safeFileName}.zip`,
      filters: [
        {
          name: "Kable Profile Archive",
          extensions: ["zip"],
        },
      ],
    });

    if (!destination) {
      return;
    }

    const exportedPath = await app.profilesService.exportProfile(profile, destination);
    log("Profile exported to:", exportedPath);
  } catch (err) {
    error("Failed to export profile:", err);
  }
}

async function createShortcut(profile: KableProfile) {
  try {
    const path = await app.profilesService.createShortcut(profile);
    log("Shortcut created at:", path);
  } catch (err) {
    error("Failed to create shortcut:", err);
  }
}

async function deleteProfile(profile: KableProfile) {
  await app.profilesService.remove(profile.id);
}

async function toggleFavorite(event: MouseEvent, profile: KableProfile) {
  event.stopPropagation();
  await app.profilesService.toggleFavorite(profile);
}

function formatPlayedTime(milliseconds: number | null | undefined) {
  if (!milliseconds) {
    return "0h 0m";
  }

  const hours = Math.floor(milliseconds / 3_600_000);
  const minutes = Math.floor((milliseconds % 3_600_000) / 60_000);

  return `${hours}h ${minutes}m`;
}

function formatDate(date: string | null | undefined) {
  return date ? new Date(date).toLocaleDateString() : "Unknown";
}

function formatLastUsed(date: string | null | undefined) {
  return date ? new Date(date).toLocaleDateString() : "Never";
}
</script>

<!-- While launching, a spinner takes the place of the word. The activity bar tells the rest. -->
{#snippet playLabel(profileId: string)}
  {@const isLaunching = app.launcherService.launchingProfileId === profileId}
  <span class="play-label" class:launching={isLaunching}>
    <span class="play-text">Play</span>
    {#if isLaunching}
      <Icon name="loader-circle" size="sm" className="spin" />
    {/if}
  </span>
{/snippet}

<div class="profiles-list" class:compact={isSmall && !isGrid}>
  {#if errorMessage}
    <div class="error-message">
      <Icon name="alert" size="sm" />
      <span>{errorMessage}</span>
    </div>
  {/if}

  {#if isLoading && profiles.length === 0}
    <div class="loading-state">
      <Icon name="refresh" size="md" />
      <span>Loading profiles...</span>
    </div>
  {:else if profiles.length === 0}
    <div class="empty-state">
      <div class="empty-icon">
        <Icon name="cube" size="xl" />
      </div>

      <h3>No profiles found</h3>
      <p>Create your first Minecraft profile to get started</p>
    </div>
  {:else}
    <div class={isGrid ? "profiles-grid" : "profiles-flex"}>
      {#each profiles as profile, i (profile.id)}
        {@const loaderColor = app.profilesService.getLoaderColor(profile.version.loader)}
        {@const loaderImage = app.profilesService.getLoaderImage(profile.version.loader)}
        {@const customIcon = app.profilesService.getCustomIcon(profile)}

        {#if isGrid}
          <div
            class="profile-card"
            class:small={isSmall}
            class:flips={pranks.isOn && app.customizationService.animateEvents}
            class:upside-down={pranks.isOn && pranks.flippedProfile === profile.id}
            onpointerenter={() => pranks.turnUpright(profile.id)}
            onfocusin={() => pranks.turnUpright(profile.id)}
            role="button"
            tabindex="0"
            aria-label={`Edit profile ${profile.metadata.name || profile.version.id}`}
            onclick={(event) => handleCardClick(event, profile)}
            onkeydown={(event) => handleCardKeydown(event, profile)}
            style="
              background:
                linear-gradient(
                  135deg,
                  {loaderColor}22 0%,
                  {loaderColor}08 40%
                );
              --loader-color: {loaderColor}55;
              z-index: {profiles.length - i};
            "
          >
            <div class="card-top-actions">
              {#if !isSmall}
                <button
                  class="star-btn"
                  class:favorite={profile.metadata.favorite}
                  title={profile.metadata.favorite ? "Unfavorite" : "Favorite"}
                  aria-label={profile.metadata.favorite ? "Unfavorite profile" : "Favorite profile"}
                  onclick={(event) => toggleFavorite(event, profile)}
                >
                  {#key profile.metadata.favorite}
                    <Icon name="star" filled={profile.metadata.favorite ?? false} size="md" />
                  {/key}
                </button>
              {/if}
            </div>

            <div class="profile-main">
              <div class="profile-icon-column">
                <div class="profile-icon icon-tooltip-wrapper" style="color: {loaderColor}; background: transparent;">
                  {#if customIcon}
                    <img src={customIcon} alt="Profile icon" class="profile-img" />
                  {:else}
                    <Image key={loaderImage ?? "vanilla"} />
                  {/if}

                  <span class="icon-tooltip">{profile.version.loader}</span>
                </div>

                <button
                  use:launchSound
                  class="btn btn-primary play-below-icon"
                  style="
                    background:
                      linear-gradient(
                        90deg,
                        {loaderColor} 60%,
                        {loaderColor}cc 100%
                      );
                    color: $color-text !important;
                  "
                  onclick={async () => {
                    await app.launcherService.launch(profile);
                  }}
                  disabled={app.launcherService.launching}
                  aria-label={app.launcherService.launchingProfileId === profile.id ? "Launching" : undefined}
                >
                  {@render playLabel(profile.id)}
                </button>
              </div>

              <div class="profile-meta">
                <div class="profile-title-row">
                  <h3>{profile.metadata.name || profile.version.id}</h3>
                </div>

                {#if profile.version.id}
                  <div class="loader-version-row">
                    <span class="loader-version" style="color: {loaderColor};">
                      {profile.version.id}
                    </span>
                  </div>
                {/if}

                {#if isSmall}
                  <div class="profile-meta-grid small-meta-grid">
                    <div class="meta-cell small-meta-cell">
                      <span class="meta-key">Total time:</span>
                      <span class="meta-value small-meta-value">
                        <Icon name="clock" size="sm" />
                        {formatPlayedTime(profile.metadata.total_time_played_ms)}
                      </span>
                    </div>
                  </div>
                {:else}
                  <div class="profile-meta-grid">
                    <div class="meta-cell">
                      <span class="meta-key">Created:</span>
                      <span class="meta-value">
                        <Icon name="calendar" size="sm" />
                        {formatDate(profile.metadata.created)}
                      </span>
                    </div>

                    <div class="meta-cell">
                      <span class="meta-key">Last played:</span>
                      <span class="meta-value">
                        <Icon name="clock" size="sm" />
                        {formatLastUsed(profile.metadata.last_used)}
                      </span>
                    </div>

                    <div class="meta-cell">
                      <span class="meta-key">Total time:</span>
                      <span class="meta-value">
                        <Icon name="clock" size="sm" />
                        {formatPlayedTime(profile.metadata.total_time_played_ms)}
                      </span>
                    </div>
                  </div>
                {/if}
              </div>
            </div>

            {#if !isSmall}
              <div class="profile-actions">
                <button use:clickSound class="btn btn-secondary" onclick={() => duplicateProfile(profile)} title="Duplicate Profile">
                  <Icon name="duplicate" size="sm" />
                  Duplicate
                </button>

                <button use:clickSound class="btn btn-secondary" onclick={() => exportProfile(profile)} title="Export Profile">
                  <Icon name="download" size="sm" />
                  Export
                </button>

                <button use:clickSound class="btn btn-secondary" onclick={() => createShortcut(profile)} title="Create Shortcut">
                  <Icon name="link" size="sm" />
                  Shortcut
                </button>

                <button use:errorSound class="btn btn-danger" onclick={() => deleteProfile(profile)} title="Delete Profile">
                  <Icon name="trash" size="sm" />
                  Delete
                </button>
              </div>
            {/if}
          </div>
        {:else}
          <div
            class="profile-list-item"
            class:compact={isSmall}
            class:flips={pranks.isOn && app.customizationService.animateEvents}
            class:upside-down={pranks.isOn && pranks.flippedProfile === profile.id}
            onpointerenter={() => pranks.turnUpright(profile.id)}
            onfocusin={() => pranks.turnUpright(profile.id)}
            role="button"
            tabindex="0"
            aria-label={`Edit profile ${profile.metadata.name || profile.version.id}`}
            onclick={(event) => handleCardClick(event, profile)}
            onkeydown={(event) => handleCardKeydown(event, profile)}
            style="
              background:
                linear-gradient(
                  135deg,
                  {loaderColor}15 0%,
                  {loaderColor}05 40%
                );
              --loader-color: {loaderColor}55;
            "
          >
            <div class="list-item-main">
              <div class="list-item-icon-section">
                <div class="profile-icon icon-tooltip-wrapper" style="color: {loaderColor};">
                  {#if customIcon}
                    <img src={customIcon} alt="Profile icon" class="profile-img list-img" />
                  {:else}
                    <Image key={loaderImage ?? "vanilla"} />
                  {/if}

                  <span class="icon-tooltip">{profile.version.loader}</span>
                </div>

                <button
                  use:launchSound
                  class="btn btn-primary list-play-btn"
                  style="
                    background:
                      linear-gradient(
                        90deg,
                        {loaderColor} 60%,
                        {loaderColor}cc 100%
                      );
                    color: $color-text !important;
                  "
                  onclick={async () => {
                    await app.launcherService.launch(profile);
                  }}
                  disabled={app.launcherService.launching}
                  aria-label={app.launcherService.launchingProfileId === profile.id ? "Launching" : undefined}
                >
                  {@render playLabel(profile.id)}
                </button>
              </div>

              <div class="list-item-content">
                <div class="list-title-actions-row">
                  <div class="list-title">
                    <h3>{profile.metadata.name || profile.version.id}</h3>

                    {#if profile.version.id && profile.metadata.name}
                      <span class="list-version" style="color: {loaderColor};">
                        {profile.version.id}
                      </span>
                    {/if}
                  </div>

                  {#if !isSmall}
                    <div class="list-actions-section">
                      <button
                        class="star-btn"
                        class:favorite={profile.metadata.favorite}
                        title={profile.metadata.favorite ? "Unfavorite" : "Favorite"}
                        aria-label={profile.metadata.favorite ? "Unfavorite profile" : "Favorite profile"}
                        onclick={(event) => toggleFavorite(event, profile)}
                      >
                        {#key profile.metadata.favorite}
                          <Icon name="star" filled={profile.metadata.favorite ?? false} size="sm" />
                        {/key}
                      </button>

                      <div class="list-inline-actions">
                        <button use:clickSound class="list-action-btn" onclick={() => duplicateProfile(profile)} title="Duplicate Profile">
                          <Icon name="duplicate" size="sm" />
                          <span>Duplicate</span>
                        </button>

                        <button use:clickSound class="list-action-btn" onclick={() => exportProfile(profile)} title="Export Profile">
                          <Icon name="download" size="sm" />
                          <span>Export</span>
                        </button>

                        <button use:clickSound class="list-action-btn" onclick={() => createShortcut(profile)} title="Create Shortcut">
                          <Icon name="link" size="sm" />
                          <span>Shortcut</span>
                        </button>

                        <button use:errorSound class="list-action-btn danger" onclick={() => deleteProfile(profile)} title="Delete Profile">
                          <Icon name="trash" size="sm" />
                          <span>Delete</span>
                        </button>
                      </div>
                    </div>
                  {/if}
                </div>

                {#if !isSmall}
                  <div class="list-version-stats-row">
                    <div class="list-stats-section">
                      <div class="list-meta-item">
                        <Icon name="calendar" size="sm" />
                        <span>{formatDate(profile.metadata.created)}</span>
                      </div>

                      <div class="list-meta-item">
                        <Icon name="clock" size="sm" />
                        <span>{formatLastUsed(profile.metadata.last_used)}</span>
                      </div>

                      <div class="list-meta-item">
                        <Icon name="clock" size="sm" />
                        <span>{formatPlayedTime(profile.metadata.total_time_played_ms)}</span>
                      </div>
                    </div>
                  </div>
                {/if}
              </div>
            </div>
          </div>
        {/if}
      {/each}
    </div>
  {/if}
</div>

<style lang="scss">
.profiles-list {
  height: 100%;
  padding: $space-2xl;
  overflow: visible;
}

.profiles-list.compact {
  padding: $space-md;

  .profiles-flex {
    gap: $space-xs;
  }
}

.profiles-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(20.5rem, 1fr));
  gap: $space-lg;
  align-items: stretch;
}

.profiles-flex {
  display: flex;
  flex-direction: column;
  gap: $space-md;
}

.profile-img {
  display: block;
  width: 48px;
  height: 48px;
  max-width: 48px;
  max-height: 48px;
  object-fit: contain;
  border-radius: $radius-md;
}

.profile-img.list-img {
  width: 32px;
  height: 32px;
  max-width: 32px;
  max-height: 32px;
}

.profile-icon {
  position: relative;
  display: flex;
  align-items: center;
  justify-content: center;
  flex-shrink: 0;
  width: 2.5rem;
  height: 2.5rem;
  border-radius: $radius-md;
  background: $color-surface-1;
  font-size: $font-2xl;
  cursor: pointer;
}

/* Grid cards */

.profile-card {
  position: relative;
  min-width: 0;
  min-height: 0;
  display: grid;
  grid-template-rows: auto 1fr auto;
  padding: $space-lg;
  border-radius: $radius-md;
  border: 1px solid transparent;
  background: $color-surface-2;
  box-shadow: $shadows-2;
  backdrop-filter: blur(0.5rem);
  -webkit-backdrop-filter: blur(0.5rem);
  cursor: pointer;
  transition:
    border-color $motion-sm $motion-ease-in-out,
    box-shadow $motion-sm $motion-ease-in-out,
    transform $motion-sm $motion-ease-in-out;

  &:hover {
    border-color: $color-surface-3;
    box-shadow: $shadows-4;
  }

  &:focus-visible {
    outline: 2px solid $color-accent;
    outline-offset: 2px;
  }

  &.small {
    padding: $space-md;

    .profile-actions {
      display: none;
    }
  }

  > .card-top-actions {
    position: absolute;
    top: $space-sm;
    right: $space-sm;
    z-index: $layout-z-content;
    display: flex;
    align-items: center;
    pointer-events: none;

    .star-btn {
      pointer-events: auto;
    }
  }

  .star-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 2rem;
    height: 2rem;
    padding: 0;
    background: transparent;
    border: none;
    border-radius: 50%;
    box-shadow: none;
    cursor: pointer;
    transition:
      transform $motion-sm $motion-ease-in-out,
      background $motion-sm $motion-ease-in-out;

    &:hover,
    &:focus-visible {
      background: $color-surface-3;
      transform: scale(1.1);
      outline: none;
    }
  }
}

.profile-main {
  display: grid;
  border-radius: $radius-lg;
  grid-template-columns: 5rem minmax(0, 1fr);
  align-items: start;
  min-width: 0;
  gap: $space-md;
  margin: 0;
  padding: 0.05rem 0 0;
}

.profile-icon-column {
  min-width: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: $space-sm;

  > .profile-icon {
    width: 2.75rem;
    height: 2.75rem;
  }
}

.play-below-icon {
  width: 100%;
  min-width: 0;
  max-width: 5rem;
  padding: $space-sm $space-sm;
  align-self: center;
  border: none;
  border-radius: $radius-md;
  font-weight: 700;
  letter-spacing: $font-tracking-wide;
  color: $color-text !important;
  box-shadow: $shadows-3;
  cursor: pointer;
  transition:
    filter $motion-sm $motion-ease-in-out,
    box-shadow $motion-sm $motion-ease-in-out,
    transform $motion-sm $motion-ease-in-out;

  &:hover,
  &:focus-visible {
    filter: brightness(1.1) saturate(1.1);
    box-shadow: $shadows-3;
    transform: translateY(-1px);
    outline: none;
  }

  &:disabled {
    cursor: not-allowed;
    opacity: 0.7;
  }
}

.profile-meta {
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: $space-xs;
  overflow: hidden;
}

.profile-title-row {
  min-width: 0;
  display: flex;
  align-items: center;

  h3 {
    min-width: 0;
    max-width: 100%;
    margin: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: $color-text;
    font-size: $font-lg;
    font-weight: 800;
    line-height: $font-line-tight;
  }
}

.loader-version-row {
  min-width: 0;
  width: 100%;
  display: flex;
  align-items: center;
  margin: 0.05rem 0 $space-2xs;
}

.loader-version {
  display: inline-block;
  min-width: 0;
  max-width: 100%;
  padding: 0.08em 0.4em;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  border-radius: $radius-md;
  background: $color-surface-1;
  font-size: $font-xs;
  font-weight: 500;
  line-height: $font-line-tight;
}

.profile-meta-grid {
  min-width: 0;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: $space-xs $space-sm;
  margin-top: $space-xs;
  font-size: $font-2xs;

  .meta-cell {
    min-width: 0;
    display: flex;
    align-items: center;
    gap: $space-xs;
  }
}

.meta-key {
  min-width: fit-content;
  color: $color-text;
  font-weight: 500;
  opacity: 0.8;
  white-space: nowrap;
}

.meta-value {
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 0.25em;
  padding: 0.05em 0.4em;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  border-radius: $radius-md;
  background: $color-surface-3;
  color: $color-text-muted;
  font-weight: 400;
}

.small-meta-grid {
  display: flex !important;
  flex-direction: row !important;
  font-size: $font-sm !important;
}

.small-meta-cell {
  width: auto;
  display: flex;
  align-items: center;
  gap: $space-xs;
}

.small-meta-value {
  flex: 0 1 auto;
  min-width: 0;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: $font-sm;
}

/* Grid actions */

.profile-actions {
  min-width: 0;
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  align-items: stretch;
  gap: $space-2xs;
  margin-top: $space-sm;
  padding-top: $space-sm;
  border-top: 1px solid $color-surface-3;

  button {
    min-width: 0;
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: $space-xs;
    padding: $space-xs $space-xs;
    background: transparent !important;
    border: none;
    border-radius: $radius-md;
    box-shadow: none;
    color: $color-text-muted;
    font-size: $font-2xs;
    font-weight: 600;
    white-space: nowrap;
    overflow: hidden;
    cursor: pointer;
    transition:
      color $motion-sm $motion-ease-in-out,
      background $motion-sm $motion-ease-in-out;

    :global(.icon) {
      flex-shrink: 0;
    }

    &:hover,
    &:focus-visible {
      color: $color-text;
      background: $color-surface-3 !important;
      outline: none;
    }

    &.btn-danger,
    &.btn.btn-danger {
      color: $color-error;

      &:hover,
      &:focus-visible {
        color: $color-error;
        background: color-mix(in srgb, $color-error, transparent 90%) !important;
      }
    }
  }
}

/* List cards */

.profile-list-item {
  position: relative;
  z-index: 1;
  min-width: 0;
  background: $color-surface-2;
  border: 1px solid transparent;
  border-radius: $radius-md;
  box-shadow: $shadows-2;
  backdrop-filter: blur(0.5rem);
  -webkit-backdrop-filter: blur(0.5rem);
  cursor: pointer;
  transition:
    border-color $motion-sm $motion-ease-in-out,
    box-shadow $motion-sm $motion-ease-in-out;

  &:hover {
    border-color: $color-surface-3;
    box-shadow: $shadows-3;
  }

  &:focus-visible {
    outline: 2px solid $color-accent;
    outline-offset: 2px;
  }

  &.compact {
    .list-item-main {
      gap: $space-sm;
      padding: $space-xs $space-md;
    }

    .list-item-icon-section {
      gap: $space-sm;

      .profile-icon {
        width: 2rem;
        height: 2rem;
      }
    }

    .list-item-content {
      gap: 0;
    }

    .list-title-actions-row {
      gap: $space-xs;
    }

    .list-title {
      gap: $space-sm;

      h3 {
        font-size: $font-sm;
      }
    }

    .list-version {
      font-size: $font-2xs;
      padding: $space-2xs $space-sm;
    }

    .list-play-btn {
      min-width: 3.5rem;
      padding: $space-xs $space-sm;
      font-size: $font-xs;
    }
  }
}

.list-item-main {
  min-width: 0;
  display: flex;
  align-items: center;
  gap: $space-lg;
  padding: $space-lg $space-lg;
}

.list-item-icon-section {
  flex: 0 0 auto;
  display: flex;
  align-items: center;
  gap: $space-md;

  .profile-icon {
    width: 2.5rem;
    height: 2.5rem;
    border-radius: $radius-md;
    background: $color-surface-1;
    font-size: $font-xl;
  }
}

.list-play-btn {
  min-width: 4.25rem;
  padding: $space-sm $space-md;
  border: none;
  border-radius: $radius-md;
  font-size: $font-sm;
  font-weight: 600;
  letter-spacing: $font-tracking-wide;
  color: $color-text !important;
  box-shadow: $shadows-2;
  cursor: pointer;
  transition:
    filter $motion-sm $motion-ease-in-out,
    box-shadow $motion-sm $motion-ease-in-out,
    transform $motion-sm $motion-ease-in-out;

  &:hover,
  &:focus-visible {
    filter: brightness(1.08) saturate(1.1);
    box-shadow: $shadows-3;
    transform: translateY(-1px);
    outline: none;
  }

  &:disabled {
    cursor: not-allowed;
    opacity: 0.7;
  }
}

.list-item-content {
  flex: 1 1 0%;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: $space-sm;
}

.list-title-actions-row {
  min-width: 0;
  display: flex;
  align-items: center;
  gap: $space-xl;
}

.list-title {
  min-width: 0;
  flex: 1 1 auto;
  display: flex;
  align-items: center;
  gap: $space-md;

  h3 {
    min-width: 0;
    flex: 0 1 auto;
    margin: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: $color-text;
    font-size: $font-md;
    font-weight: 700;
  }
}

.list-version {
  flex: 0 1 auto;
  min-width: 0;
  max-width: $layout-container-1;
  padding: $space-2xs $space-sm;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  border-radius: $radius-md;
  background: $color-surface-1;
  font-size: $font-xs;
  font-weight: 500;
}

.list-actions-section {
  flex: 0 0 auto;
  min-width: 0;
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: $space-sm;

  .star-btn {
    position: static;
    flex: 0 0 auto;
    width: 2rem;
    height: 2rem;
    padding: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    background: transparent;
    border: none;
    border-radius: 50%;
    cursor: pointer;
    transition:
      transform $motion-sm $motion-ease-in-out,
      background $motion-sm $motion-ease-in-out;

    &:hover,
    &:focus-visible {
      background: $color-surface-3;
      transform: scale(1.1);
      outline: none;
    }
  }
}

.list-inline-actions {
  flex: 0 0 auto;
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: $space-xs;

  .list-action-btn {
    flex: 0 0 auto;
    min-height: 2rem;
    padding: $space-sm $space-md;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: $space-xs;
    background: transparent;
    border: none;
    border-radius: $radius-md;
    color: $color-text-muted;
    font-size: $font-xs;
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
    transition:
      color $motion-sm $motion-ease-in-out,
      background $motion-sm $motion-ease-in-out;

    &:hover,
    &:focus-visible {
      color: $color-text;
      background: $color-surface-3;
      outline: none;
    }

    &.danger {
      color: $color-error;

      &:hover,
      &:focus-visible {
        color: $color-error;
        background: color-mix(in srgb, $color-error, transparent 90%);
      }
    }
  }
}

.list-version-stats-row {
  min-width: 0;
  display: flex;
  align-items: center;
  margin-top: $space-2xs;
}

.list-stats-section {
  min-width: 0;
  display: flex;
  align-items: center;
  gap: $space-2xl;

  .list-meta-item {
    flex: 0 0 auto;
    display: flex;
    align-items: center;
    gap: $space-sm;
    color: $color-text-muted;
    font-size: $font-xs;
    white-space: nowrap;

    span {
      font-weight: 500;
    }
  }
}

/* Loader tooltip */

.icon-tooltip-wrapper:hover .icon-tooltip,
.icon-tooltip-wrapper:focus-within .icon-tooltip {
  opacity: 1;
  pointer-events: auto;
  transform: none;
}

.icon-tooltip {
  position: absolute;
  left: calc(-1 * $space-md);
  top: calc(-1 * $space-lg);
  z-index: $layout-z-content;
  margin: 0;
  padding: 0.03em 0.28em;
  opacity: 0;
  pointer-events: none;
  border: 1px solid $color-surface-3;
  border-radius: $radius-md;
  background: $color-surface-1;
  color: $color-text;
  font-size: 0.7em;
  font-weight: 500;
  white-space: nowrap;
  box-shadow: $shadows-1;
  transition: opacity $motion-sm $motion-ease-in-out;
}

/* Empty, loading, and error states */

.empty-state {
  padding: $space-4xl $space-2xl;
  text-align: center;

  .empty-icon {
    margin-bottom: $space-xl;
    color: $color-text-muted;
  }

  h3 {
    margin: 0 0 $space-lg;
    color: $color-text;
    font-size: $font-2xl;
    font-weight: 600;
  }

  p {
    margin: 0 0 $space-2xl;
    color: $color-text-muted;
    font-size: $font-md;
  }
}

.loading-state {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: $space-sm;
  padding: $space-4xl $space-2xl;
  color: $color-text-muted;

  :global(.icon) {
    animation: spin 1s linear infinite;
  }
}

.error-message {
  display: flex;
  align-items: center;
  gap: $space-sm;
  margin-bottom: $space-lg;
  padding: $space-lg;
  background: color-mix(in srgb, $color-error, transparent 90%);
  border: 1px solid $color-error;
  border-radius: $radius-md;
  color: $color-error;
}

/* Responsive layout */

@media (max-width: 64rem) {
  .list-title-actions-row {
    gap: $space-lg;
  }

  .list-inline-actions {
    gap: $space-2xs;

    .list-action-btn {
      padding-inline: $space-sm;
    }
  }

  .list-stats-section {
    gap: $space-lg;

    .list-meta-item {
      font-size: $font-xs;
    }
  }
}

@media (max-width: 48rem) {
  .profiles-list {
    padding: $space-lg;
  }

  .profiles-list.compact {
    padding: $space-sm;
  }

  .profiles-grid {
    grid-template-columns: 1fr;
  }

  .profile-card {
    padding: $space-lg $space-md;
  }

  .profile-card.small {
    padding: $space-md;
  }

  .profile-main {
    grid-template-columns: 4.5rem minmax(0, 1fr);
    gap: $space-md;
  }

  .profile-actions {
    grid-template-columns: repeat(4, minmax(0, 1fr));

    button {
      font-size: $font-2xs;
    }
  }

  .list-item-main {
    flex-direction: column;
    align-items: stretch;
    gap: $space-md;
    padding: $space-md;
  }

  .list-item-icon-section {
    justify-content: center;

    .list-play-btn {
      flex: 1;
    }
  }

  .list-item-main .list-item-icon-section {
    justify-content: flex-start;
  }

  .profile-list-item.compact {
    .list-item-main {
      flex-direction: row;
      align-items: center;
      gap: $space-sm;
      padding: $space-xs $space-sm;
    }

    .list-item-icon-section {
      flex: 0 0 auto;
      justify-content: flex-start;
      gap: $space-sm;

      .list-play-btn {
        flex: 0 0 auto;
      }
    }
  }

  .list-title-actions-row {
    align-items: flex-start;
    flex-direction: column;
    gap: $space-sm;
  }

  .list-title {
    width: 100%;
  }

  .list-actions-section {
    width: 100%;
    justify-content: flex-start;
    flex-wrap: wrap;
  }

  .list-inline-actions {
    flex-wrap: wrap;
    justify-content: flex-start;
  }

  .list-version-stats-row {
    flex-wrap: wrap;
    gap: $space-md;
  }

  .list-stats-section {
    flex-wrap: wrap;
    gap: $space-md $space-xl;
  }

  .profile-list-item.compact {
    .list-title-actions-row {
      align-items: center;
      flex-direction: row;
      gap: $space-xs;
    }

    .list-title {
      min-width: 0;
      flex-wrap: nowrap;
    }
  }
}

@media (max-width: 32rem) {
  .profile-main {
    grid-template-columns: 1fr;
  }

  .profile-icon-column {
    flex-direction: row;
    justify-content: center;
  }

  .profile-icon-column > .profile-icon {
    width: 2.5rem;
    height: 2.5rem;
  }

  .play-below-icon {
    width: auto;
    min-width: 4.5rem;
  }

  .profile-meta-grid {
    flex-direction: column;
    align-items: flex-start;
    gap: $space-2xs;
  }

  .meta-cell {
    justify-content: flex-start !important;
    text-align: left !important;
  }

  .meta-key,
  .meta-value {
    text-align: left !important;
  }

  .profile-actions {
    grid-template-columns: repeat(2, minmax(0, 1fr));

    button {
      font-size: $font-xs;
    }
  }

  .list-title {
    flex-wrap: wrap;
  }

  .list-version {
    max-width: 100%;
  }

  .list-stats-section {
    flex-direction: column;
    align-items: flex-start;
    gap: $space-xs;
  }

  .list-version-stats-row {
    align-items: flex-start;
    flex-direction: column;
  }

  .profile-list-item.compact {
    .list-item-main {
      flex-direction: row;
      align-items: center;
    }

    .list-title {
      flex-wrap: nowrap;
    }

    .list-title h3 {
      font-size: $font-sm;
    }

    .list-version {
      max-width: 9rem;
    }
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

/* April Fools: one card hangs upside down until the pointer touches it. */
.profile-card,
.profile-list-item {
  &.flips {
    transition: rotate $motion-xl $motion-ease-in-out;
  }

  &.upside-down {
    rotate: 180deg;
  }
}

.star-btn {
  color: $color-text-muted;

  &.favorite {
    color: $color-warning;
  }
}

// Stands out between the dimmed buttons of the other profiles.
.play-below-icon:disabled:has(.launching),
.list-play-btn:disabled:has(.launching) {
  opacity: 1;
}

.play-label {
  display: inline-grid;
  place-items: center;

  // The word and the spinner share one place, so that the button keeps its size.
  > :global(*) {
    grid-area: 1 / 1;
  }

  &.launching .play-text {
    visibility: hidden;
  }

  :global(.spin) {
    animation: spin 1s linear infinite;
  }
}
</style>
