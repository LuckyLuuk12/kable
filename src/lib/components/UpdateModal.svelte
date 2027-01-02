<!-- @component
UpdateModal - Modal for application updates

Displays update information and provides options to install, download, or dismiss.
Respects user's update mode preference.

@prop {UpdateInfo | null} [updateInfo=null] - Update information
@prop {boolean} [open=false] - Whether modal is open
@prop {(() => void) | undefined} onclose - Callback when modal is closed
@prop {(() => void) | undefined} oninstallnow - Callback to install update immediately
@prop {(() => void) | undefined} ondownload - Callback to download update for later
-->
<script lang="ts">
import { Icon, error, sanitizeHtml } from "#lib";
import { clickSound, successSound } from "#lib/actions/index.js";
import { marked } from "marked";

type UpdateInfo = {
  body?: string | null;
  version?: string | number;
  current_version?: string | number | null;
};

let {
  updateInfo = null,
  open = $bindable(false),
  onclose,
  oninstallnow,
  ondownload,
}: {
  updateInfo?: UpdateInfo | null;
  open?: boolean;
  onclose?: () => void;
  oninstallnow?: () => void | Promise<void>;
  ondownload?: () => void | Promise<void>;
} = $props();

let releaseNotesHtml = $state("");
let isProcessing = $state(false);

// Parse release notes whenever the modal opens or its update information changes.
// Cancel outdated parses to prevent stale results from replacing newer content.
$effect(() => {
  if (!open) {
    releaseNotesHtml = "";
    return;
  }

  let cancelled = false;
  releaseNotesHtml = "";

  async function parseReleaseNotes(): Promise<void> {
    const body = updateInfo?.body;

    if (typeof body !== "string" || body.length === 0) {
      return;
    }

    try {
      const html = await marked.parse(body, {
        breaks: true,
        gfm: true,
      });

      if (!cancelled) {
        releaseNotesHtml = sanitizeHtml(html);
      }
    } catch (err) {
      if (!cancelled) {
        releaseNotesHtml = "";
        error("Failed to parse update release notes:", err);
      }
    }
  }

  void parseReleaseNotes();

  return () => {
    cancelled = true;
  };
});

function handleClose(): void {
  if (isProcessing) return;

  open = false;
  onclose?.();
}

async function handleInstallNow(): Promise<void> {
  if (isProcessing || !oninstallnow) return;

  isProcessing = true;

  try {
    await oninstallnow();
  } catch (err) {
    error("Failed to install update:", err);
  } finally {
    isProcessing = false;
  }
}

async function handleDownload(): Promise<void> {
  if (isProcessing || !ondownload) return;

  isProcessing = true;

  try {
    await ondownload();
    handleClose();
  } catch (err) {
    error("Failed to download update:", err);
  } finally {
    isProcessing = false;
  }
}

function handleBackdropClick(event: MouseEvent): void {
  if (event.target === event.currentTarget && !isProcessing) {
    handleClose();
  }
}

function handleKeydown(event: KeyboardEvent): void {
  if (event.key === "Escape" && open && !isProcessing) {
    handleClose();
  }
}
</script>

<svelte:window onkeydown={handleKeydown} />

{#if open && updateInfo}
  <div class="modal-backdrop" onclick={handleBackdropClick} role="presentation">
    <div
      class="modal-content"
      onclick={(event) => event.stopPropagation()}
      role="dialog"
      aria-modal="true"
      aria-labelledby="update-modal-title"
      tabindex="-1"
      onkeydown={(event) => event.stopPropagation()}
    >
      <div class="modal-header">
        <div class="header-content">
          <div class="update-icon">
            <Icon name="arrow-up" size="lg" />
          </div>

          <div class="header-text">
            <h2 id="update-modal-title">Update Available</h2>

            <p class="version-info">
              Version <strong>v{updateInfo.version}</strong> is now available

              {#if updateInfo.current_version}
                <span class="current-version">
                  (Current: v{updateInfo.current_version})
                </span>
              {/if}
            </p>
          </div>
        </div>

        <button class="close-btn" onclick={handleClose} use:clickSound disabled={isProcessing} aria-label="Close modal">
          <Icon name="x" size="md" />
        </button>
      </div>

      <div class="modal-body">
        {#if releaseNotesHtml}
          <div class="release-notes">
            <h3>What's New</h3>

            <div class="notes-content markdown-content">
              <!-- Sanitized when it is parsed. -->
              <!-- eslint-disable-next-line svelte/no-at-html-tags -->
              {@html releaseNotesHtml}
            </div>
          </div>
        {:else}
          <p class="no-notes">A new version is available. Click below to update.</p>
        {/if}
      </div>

      <div class="modal-footer">
        <button class="btn-secondary" onclick={handleClose} use:clickSound disabled={isProcessing}> Skip </button>

        <div class="action-buttons">
          {#if ondownload}
            <button class="btn-download" onclick={handleDownload} use:clickSound disabled={isProcessing} title="Download update for later installation">
              <Icon name="download" size="sm" />
              Download &amp; Install on Restart
            </button>
          {/if}

          {#if oninstallnow}
            <button class="btn-primary" onclick={handleInstallNow} use:successSound disabled={isProcessing} title="Install update and restart the application now">
              <Icon name="check" size="sm" />
              {isProcessing ? "Installing..." : "Install Now"}
            </button>
          {/if}
        </div>
      </div>
    </div>
  </div>
{/if}

<style lang="scss">
.modal-backdrop {
  position: fixed;
  inset: 0;
  background: $color-backdrop;
  backdrop-filter: blur(8px);
  -webkit-backdrop-filter: blur(8px);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 10000;
  padding: $space-lg;
  animation: fadeIn $motion-md $motion-ease-out;
}

@keyframes fadeIn {
  from {
    opacity: 0;
  }

  to {
    opacity: 1;
  }
}

.modal-content {
  background: $color-surface-1;
  border-radius: $radius-xl;
  border: 2px solid $color-accent;
  box-shadow:
    $shadows-5,
    0 0 0 1px rgba(255, 255, 255, 0.05);
  max-width: 600px;
  width: 100%;
  max-height: 85vh;
  display: flex;
  flex-direction: column;
  overflow: hidden;
  animation: slideUp $motion-xl $motion-ease-out;
}

@keyframes slideUp {
  from {
    transform: translateY(20px);
    opacity: 0;
  }

  to {
    transform: translateY(0);
    opacity: 1;
  }
}

.modal-header {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  padding: $space-xl;
  border-bottom: 1px solid color-mix(in srgb, $color-accent 15%, transparent);
  background: linear-gradient(135deg, color-mix(in srgb, $color-accent 8%, transparent) 0%, color-mix(in srgb, $color-accent-secondary 5%, transparent) 100%);

  .header-content {
    display: flex;
    align-items: flex-start;
    gap: $space-lg;
    flex: 1;

    .update-icon {
      flex-shrink: 0;
      width: 48px;
      height: 48px;
      background: $color-accent;
      border-radius: $radius-lg;
      display: flex;
      align-items: center;
      justify-content: center;
      color: $color-text;
      box-shadow: 0 4px 12px color-mix(in srgb, $color-accent 30%, transparent);
    }

    .header-text {
      flex: 1;
      min-width: 0;

      h2 {
        margin: 0 0 $space-xs;
        font-size: $font-xl;
        font-weight: 600;
        color: $color-text;
      }

      .version-info {
        margin: 0;
        font-size: $font-sm;
        color: $color-text-muted;

        strong {
          color: $color-accent;
          font-weight: 600;
        }

        .current-version {
          opacity: 0.7;
          font-size: $font-sm;
        }
      }
    }
  }

  .close-btn {
    background: transparent;
    border: none;
    color: $color-text-muted;
    cursor: pointer;
    padding: $space-sm;
    border-radius: $radius-md;
    transition: all $motion-md $motion-ease-in-out;
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: center;

    &:hover:not(:disabled) {
      background: color-mix(in srgb, $color-text 10%, transparent);
      color: $color-text;
    }

    &:disabled {
      opacity: 0.5;
      cursor: not-allowed;
    }
  }
}

.modal-body {
  flex: 1;
  overflow-y: auto;
  padding: $space-xl;

  .no-notes {
    margin: 0;
    color: $color-text-muted;
    text-align: center;
    padding: $space-2xl 0;
  }

  .release-notes {
    h3 {
      margin: 0 0 $space-lg;
      font-size: $font-md;
      font-weight: 600;
      color: $color-text;
    }

    .notes-content {
      background: $color-surface-2;
      border-radius: $radius-lg;
      padding: $space-lg;
      color: $color-text-muted;
      font-size: $font-sm;
      line-height: $font-line-normal;
      max-height: 300px;
      overflow-y: auto;
    }
  }
}

:global(.markdown-content p) {
  margin: $space-sm 0;
}

:global(.markdown-content p:first-child) {
  margin-top: 0;
}

:global(.markdown-content p:last-child) {
  margin-bottom: 0;
}

:global(.markdown-content a) {
  color: $color-accent;
  text-decoration: underline;
  transition: opacity $motion-sm;
}

:global(.markdown-content a:hover) {
  opacity: 0.8;
}

:global(.markdown-content strong) {
  color: $color-text;
  font-weight: 600;
}

:global(.markdown-content em) {
  font-style: italic;
}

:global(.markdown-content code) {
  background: $color-surface-1;
  padding: $space-2xs $space-xs;
  border-radius: $radius-md;
  font-family: $font-mono;
  font-size: 0.85em;
  color: $color-accent;
}

:global(.markdown-content pre) {
  background: $color-surface-1;
  border-radius: $radius-md;
  padding: $space-md;
  overflow-x: auto;
  margin: $space-sm 0;
}

:global(.markdown-content pre code) {
  background: none;
  padding: 0;
}

:global(.markdown-content h1),
:global(.markdown-content h2),
:global(.markdown-content h3),
:global(.markdown-content h4),
:global(.markdown-content h5),
:global(.markdown-content h6) {
  color: $color-text;
  margin: $space-lg 0 $space-sm;
  font-weight: 600;
}

:global(.markdown-content h1:first-child),
:global(.markdown-content h2:first-child),
:global(.markdown-content h3:first-child),
:global(.markdown-content h4:first-child),
:global(.markdown-content h5:first-child),
:global(.markdown-content h6:first-child) {
  margin-top: 0;
}

:global(.markdown-content h1) {
  font-size: 1.5em;
}

:global(.markdown-content h2) {
  font-size: 1.3em;
}

:global(.markdown-content h3) {
  font-size: 1.1em;
}

:global(.markdown-content h4),
:global(.markdown-content h5),
:global(.markdown-content h6) {
  font-size: 1em;
}

:global(.markdown-content ul),
:global(.markdown-content ol) {
  margin: $space-sm 0;
  padding-left: $space-xl;
}

:global(.markdown-content ul li),
:global(.markdown-content ol li) {
  margin: $space-xs 0;
}

:global(.markdown-content blockquote) {
  border-left: 3px solid $color-accent;
  padding-left: $space-lg;
  margin: $space-sm 0;
  color: $color-text-muted;
}

:global(.markdown-content hr) {
  border: none;
  border-top: 1px solid $color-border-muted;
  margin: $space-lg 0;
}

:global(.markdown-content img) {
  max-width: 100%;
  height: auto;
  border-radius: $radius-md;
}

.modal-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: $space-lg $space-xl;
  border-top: 1px solid $color-border-muted;
  gap: $space-lg;

  .action-buttons {
    display: flex;
    gap: $space-sm;
    flex-wrap: wrap;
  }

  button {
    padding: $space-sm $space-lg;
    border-radius: $radius-md;
    font-size: $font-sm;
    font-weight: 600;
    cursor: pointer;
    transition: all $motion-md $motion-ease-in-out;
    border: none;
    display: flex;
    align-items: center;
    gap: $space-sm;
    white-space: nowrap;

    &:disabled {
      opacity: 0.6;
      cursor: not-allowed;
    }
  }

  .btn-secondary {
    background: transparent;
    border: 1px solid $color-border;
    color: $color-text-muted;

    &:hover:not(:disabled) {
      background: color-mix(in srgb, $color-text 5%, transparent);
      border-color: $color-accent;
      color: $color-text;
    }
  }

  .btn-download {
    background: color-mix(in srgb, $color-accent-tertiary 15%, transparent);
    border: 1px solid color-mix(in srgb, $color-accent-tertiary 30%, transparent);
    color: $color-accent-tertiary;

    &:hover:not(:disabled) {
      background: color-mix(in srgb, $color-accent-tertiary 25%, transparent);
      border-color: $color-accent-tertiary;
    }
  }

  .btn-primary {
    background: $color-accent;
    color: $color-text;

    &:hover:not(:disabled) {
      background: $color-accent-hover;
      transform: translateY(-1px);
      box-shadow: 0 4px 12px color-mix(in srgb, $color-accent 30%, transparent);
    }

    &:active:not(:disabled) {
      transform: translateY(0);
    }
  }
}

@media (max-width: 640px) {
  .modal-content {
    max-width: 100%;
    margin: $space-sm;
  }

  .modal-header .header-content {
    flex-direction: column;
    align-items: center;
    text-align: center;
  }

  .modal-footer {
    flex-direction: column;
    align-items: stretch;

    .action-buttons {
      width: 100%;
      flex-direction: column;

      button {
        width: 100%;
        justify-content: center;
      }
    }

    .btn-secondary {
      order: 3;
    }
  }
}
</style>
