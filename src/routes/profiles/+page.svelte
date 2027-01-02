<script lang="ts">
import { app, CreateProfileModal, Icon, ProfilesList } from "#lib";

let isSmall = false;
let isGrid = true;
let isRefreshing = false;
let isRefreshingVersions = false;

function openCreateModal() {
  app.show(CreateProfileModal);
}

async function refreshProfiles() {
  isRefreshing = true;

  try {
    await app.profilesService.refreshProfiles(true);
  } finally {
    isRefreshing = false;
  }
}

async function refreshVersionManifests() {
  isRefreshingVersions = true;

  try {
    await app.launcherService.refreshVersions();
  } finally {
    isRefreshingVersions = false;
  }
}
</script>

<div class="page">
  <div class="page-body">
    <div class="controls-container">
      <div class="left-controls">
        <button
          class="btn new-profiles-btn"
          onclick={openCreateModal}
          title="Create from version, existing, imported or modpack a new profile"
          disabled={isRefreshing || isRefreshingVersions}
        >
          <Icon name="plus" size="md" />
          New Profile
        </button>
      </div>
      <div class="view-controls">
        <button class="btn" class:spinning={isRefreshing} onclick={refreshProfiles} disabled={isRefreshing || isRefreshingVersions} title="Refresh profiles list">
          <Icon name="refresh" size="md" />
          Refresh Profiles
        </button>
        <button
          class="btn"
          class:spinning={isRefreshingVersions}
          onclick={refreshVersionManifests}
          disabled={isRefreshingVersions || isRefreshing}
          title="WARNING: This will clear cache and is very slow, use only if necessary!"
        >
          <Icon name="sync" size="md" />
          Refresh Versions
        </button>
        <button class="btn" onclick={() => (isGrid = !isGrid)} class:is-active={isGrid} title={isGrid ? "Switch to list view" : "Switch to grid view"}>
          <Icon name={isGrid ? "list" : "grid"} size="md" />
        </button>
        <button class="btn" onclick={() => (isSmall = !isSmall)} class:is-active={isSmall} title={"Turn compact mode " + (isSmall ? "off" : "on")}>
          <Icon name="minimize" size="md" />
        </button>
      </div>
    </div>

    <ProfilesList {isGrid} {isSmall} />
  </div>
</div>

<style lang="scss">
.page {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
}

.page-body {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  overflow-y: auto;
}

.controls-container {
  background: $color-surface-1;
  padding: $space-md;
  margin: 0;
  border-bottom: 1px solid $color-border;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: $space-lg;
  flex-wrap: wrap;
  .new-profiles-btn {
    display: flex;
    align-items: center;
    gap: $space-sm;
    font-size: $font-lg;
    padding: $space-md $space-xl;
    background: none;
    color: $color-accent;
    border-radius: $radius-md;
    box-shadow: none;
    border: 1.5px solid $color-accent;
    font-weight: 600;
    transition:
      color $motion-sm,
      background $motion-sm,
      border $motion-sm;
    &:hover,
    &:focus {
      background: color-mix(in srgb, $color-accent 10%, transparent);
      color: $color-accent;
      border-color: $color-accent;
    }
  }
  .left-controls {
    display: flex;
    align-items: center;
    gap: $space-lg;
    flex-wrap: wrap;
  }
  .view-controls {
    display: flex;
    gap: $space-sm;
    margin-left: auto;
    button {
      display: flex;
      align-items: center;
      justify-content: center;
      gap: $space-sm;
      padding: $space-sm $space-lg;
      font-size: $font-md;
      border-radius: $radius-md;
      background: $color-surface-1;
      color: $color-text;
      border: 1px solid $color-border;
      transition:
        background $motion-sm,
        color $motion-sm,
        border-color $motion-sm;

      &:hover {
        background: color-mix(in srgb, $color-accent 10%, transparent);
        color: $color-accent;
        border-color: $color-accent;
      }

      &.is-active {
        background: color-mix(in srgb, $color-accent 10%, transparent);
        color: $color-accent;
        border-color: $color-accent;
      }

      &:focus {
        outline: none;
      }
    }
  }
}

:global(.spinning) {
  animation: spin 1s linear infinite;
}

@keyframes spin {
  from {
    transform: rotate(0deg);
  }
  to {
    transform: rotate(360deg);
  }
}
</style>
