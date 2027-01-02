<!-- @component
AutoUpdater - Handles checking for and installing application updates

Automatically checks for updates on mount and provides UI for manual update checks.
Displays update information including version numbers and allows users to install updates.

@example
```svelte
◄AutoUpdater /►
```
-->
<script lang="ts">
import { app, clickSound, error, log, sanitizeHtml, successSound } from "#lib";
// import { settings } from "#lib/stores";
import { marked } from "marked";
import { onMount } from "svelte";

let currentVersion = "";
let updateInfo: any = null;
let isChecking = false;
let isInstalling = false;
let isDownloading = false;
let isApplying = false;
let errorMessage = "";
let releaseNotesHtml = "";
let downloadedPath: string | null = null;

onMount(async () => {
  try {
    currentVersion = (await app.updaterService.getCurrentVersion()) ?? "Unknown";
  } catch (e) {
    error("Failed to get current version:", e);
  }
});

async function handleCheckForUpdates() {
  isChecking = true;
  errorMessage = "";

  try {
    // Respect the user's nightly update preference
    const checkNightly = app.customizationService.settings?.advanced?.enable_nightly_updates ?? false;
    log("[AutoUpdater] Checking for updates with checkNightly:", checkNightly);
    log("[AutoUpdater] Full settings.advanced:", app.customizationService.settings?.advanced);
    updateInfo = await app.updaterService.check(checkNightly);

    if (updateInfo?.body) {
      releaseNotesHtml = sanitizeHtml(
        await marked.parse(updateInfo.body, {
          breaks: true,
          gfm: true,
        }),
      );
    }
  } catch (e) {
    errorMessage = `Failed to check for updates: ${e}`;
  } finally {
    isChecking = false;
  }
}

async function handleInstallUpdate() {
  if (!updateInfo) return;

  isInstalling = true;
  errorMessage = "";

  try {
    const checkNightly = app.customizationService.settings?.advanced?.enable_nightly_updates ?? false;
    await app.updaterService.install(checkNightly);
    // App will restart automatically after update
  } catch (e) {
    errorMessage = `Failed to install update: ${e}`;
    isInstalling = false;
  }
}

async function handleDownloadUpdate() {
  if (!updateInfo) return;
  isDownloading = true;
  errorMessage = "";
  try {
    const checkNightly = app.customizationService.settings?.advanced?.enable_nightly_updates ?? false;
    downloadedPath = await app.updaterService.download(checkNightly);
  } catch (e) {
    errorMessage = `Failed to download update: ${e}`;
  } finally {
    isDownloading = false;
  }
}

async function handleInstallDownloaded() {
  isApplying = true;
  errorMessage = "";
  try {
    await app.updaterService.applyDownloaded();
  } catch (e) {
    errorMessage = `Failed to apply downloaded update: ${e}`;
    isApplying = false;
  }
}
</script>

<div class="updater-section">
  <div class="section-header">
    <h3>Auto-Update</h3>
    <p>Current version: <span class="version">{currentVersion}</span></p>
  </div>

  <div class="update-controls">
    <button class="check-button" on:click={handleCheckForUpdates} use:clickSound disabled={isChecking || isInstalling}>
      {#if isChecking}
        Checking...
      {:else}
        Check for Updates
      {/if}
    </button>

    {#if updateInfo}
      <div class="update-available">
        <h4>Update Available: v{updateInfo.version}</h4>
        {#if releaseNotesHtml}
          <div class="update-notes">
            <p><strong>Release Notes:</strong></p>
            <div class="notes-content markdown-content">
              <!-- Sanitized when it is parsed. -->
              <!-- eslint-disable-next-line svelte/no-at-html-tags -->
              {@html releaseNotesHtml}
            </div>
          </div>
        {/if}
        <div class="update-actions">
          <button
            class="download-button"
            on:click={handleDownloadUpdate}
            use:clickSound
            disabled={isDownloading || isInstalling}
            title="Download installer now; will be applied on restart or when you click 'Install downloaded'"
          >
            {#if isDownloading}
              Downloading...
            {:else}
              Download Update
            {/if}
            <span class="small-version">v{updateInfo.version}</span>
          </button>

          <button class="install-button" on:click={handleInstallUpdate} use:successSound disabled={isInstalling} title="App will restart to complete installation">
            {#if isInstalling}
              Installing...
            {:else}
              Install Now
            {/if}
            <span class="small-version">v{updateInfo.version}</span>
          </button>

          <button
            class="install-downloaded-button"
            on:click={handleInstallDownloaded}
            use:successSound
            disabled={!downloadedPath || isApplying}
            title="Install the previously downloaded update and restart the app"
          >
            {#if isApplying}
              Installing...
            {:else}
              Install Downloaded
            {/if}
            {#if downloadedPath}
              <span class="small-version">({downloadedPath})</span>
            {/if}
          </button>
        </div>
      </div>
    {:else if !isChecking && currentVersion}
      <p class="up-to-date">You're running the latest version</p>
    {/if}

    {#if errorMessage}
      <div class="error">
        {errorMessage}
      </div>
    {/if}
  </div>
</div>

<style lang="scss">
.updater-section {
  background: $color-surface-1;
  border-radius: $radius-lg;
  padding: $space-xl;
  margin-bottom: $space-lg;
}

.section-header {
  margin-bottom: $space-lg;

  h3 {
    margin: 0 0 $space-sm 0;
    color: $color-text;
    font-size: $font-lg;
    font-weight: 600;
  }

  p {
    margin: 0;
    color: $color-text-muted;
    font-size: $font-sm;
  }

  .version {
    color: $color-accent;
    font-weight: 500;
  }
}

.update-controls {
  display: flex;
  flex-direction: column;
  gap: $space-lg;
}

.check-button {
  background: $color-accent;
  color: $color-text;
  border: none;
  border-radius: $radius-md;
  padding: $space-md $space-xl;
  font-size: $font-sm;
  font-weight: 500;
  cursor: pointer;
  transition: all $motion-md $motion-ease-in-out;
  align-self: flex-start;

  &:hover:not(:disabled) {
    background: $color-accent-hover;
  }

  &:disabled {
    opacity: 0.6;
    cursor: not-allowed;
  }
}

.update-available {
  background: $color-surface-2;
  border: 2px solid $color-accent;
  border-radius: $radius-lg;
  padding: $space-lg;

  h4 {
    margin: 0 0 $space-md 0;
    color: $color-accent;
    font-size: $font-md;
    font-weight: 600;
  }
}

.update-notes {
  margin-bottom: $space-lg;

  p {
    margin: 0 0 $space-sm 0;
    color: $color-text;
    font-size: $font-sm;
    font-weight: 500;
  }

  .notes-content {
    background: $color-surface-1;
    border-radius: $radius-md;
    padding: $space-md;
    color: $color-text-muted;
    font-size: $font-sm;
    line-height: $font-line-normal;
    overflow-y: auto;

    &.markdown-content {
      :global(p) {
        margin: $space-sm 0;

        &:first-child {
          margin-top: 0;
        }

        &:last-child {
          margin-bottom: 0;
        }
      }

      :global(a) {
        color: $color-accent;
        text-decoration: underline;
        transition: opacity $motion-sm;

        &:hover {
          opacity: 0.8;
        }
      }

      :global(strong) {
        color: $color-text;
        font-weight: 600;
      }

      :global(em) {
        font-style: italic;
      }

      :global(code) {
        background: $color-surface-2;
        padding: $space-2xs $space-xs;
        border-radius: $radius-md;
        font-family: $font-mono;
        font-size: 0.85em;
        color: $color-accent;
      }

      :global(pre) {
        background: $color-surface-2;
        border-radius: $radius-md;
        padding: $space-md;
        overflow-x: auto;
        margin: $space-sm 0;
      }

      :global(pre code) {
        background: none;
        padding: 0;
        font-size: $font-sm;
      }

      :global(h1),
      :global(h2),
      :global(h3),
      :global(h4),
      :global(h5),
      :global(h6) {
        color: $color-text;
        margin: $space-md 0 $space-sm 0;
        font-weight: 600;

        &:first-child {
          margin-top: 0;
        }
      }

      :global(h1) {
        font-size: $font-xl;
      }

      :global(h2) {
        font-size: $font-lg;
      }

      :global(h3) {
        font-size: $font-md;
      }

      :global(h4),
      :global(h5),
      :global(h6) {
        font-size: $font-md;
      }

      :global(ul),
      :global(ol) {
        margin: $space-sm 0;
        padding-left: $space-xl;

        &:first-child {
          margin-top: 0;
        }

        &:last-child {
          margin-bottom: 0;
        }
      }

      :global(li) {
        margin: $space-xs 0;
      }

      :global(blockquote) {
        border-left: 3px solid $color-accent;
        padding-left: $space-md;
        margin: $space-sm 0;
        color: $color-text-muted;
        font-style: italic;
      }

      :global(hr) {
        border: none;
        border-top: 1px solid $color-border;
        margin: $space-md 0;
      }

      :global(img) {
        max-width: 100%;
        height: auto;
        border-radius: $radius-md;
        margin: $space-sm 0;
      }

      :global(table) {
        width: 100%;
        border-collapse: collapse;
        margin: $space-sm 0;
      }

      :global(table th),
      :global(table td) {
        padding: $space-sm;
        border: 1px solid $color-border;
        text-align: left;
      }

      :global(table th) {
        background: $color-surface-2;
        font-weight: 600;
      }
    }
  }
}

.update-actions {
  display: flex;
  gap: $space-sm;
  align-items: center;
  flex-wrap: wrap;
}

.download-button {
  background: $color-accent;
  color: $color-text;
  border: none;
  border-radius: $radius-md;
  padding: $space-sm $space-lg;
  font-size: $font-sm;
  cursor: pointer;
}

.install-downloaded-button {
  background: $color-accent;
  color: $color-text;
  border: none;
  border-radius: $radius-md;
  padding: $space-sm $space-lg;
  font-size: $font-sm;
  cursor: pointer;
}

.small-version {
  font-size: $font-xs;
  color: $color-text-muted;
  margin-left: $space-sm;
}

.install-button {
  background: $color-success;
  color: $color-text;
  border: none;
  border-radius: $radius-md;
  padding: $space-md $space-xl;
  font-size: $font-sm;
  font-weight: 600;
  cursor: pointer;
  transition: all $motion-md $motion-ease-in-out;

  &:hover:not(:disabled) {
    background: color-mix(in srgb, $color-success 85%, $color-text);
  }

  &:disabled {
    opacity: 0.6;
    cursor: not-allowed;
  }
}

.up-to-date {
  color: $color-success;
  font-size: $font-sm;
  font-weight: 500;
  margin: 0;
  padding: $space-sm 0;
}

.error {
  background: $color-error-muted;
  border: 1px solid $color-error;
  border-radius: $radius-md;
  padding: $space-md;
  color: $color-error;
  font-size: $font-sm;
  line-height: $font-line-normal;
}
</style>
