<!-- @component
NotificationTray - Notification history tray component

Displays notification history in a dropdown tray accessible from a bell icon.
Shows recent notifications and allows clearing history.
-->
<script lang="ts">
import { Icon, app, clickSound, error, sanitizeHtml } from "#lib";
import { onDestroy, onMount } from "svelte";

let isOpen = $state(false);
let trayElement: HTMLDivElement;

function toggleTray() {
  isOpen = !isOpen;
}

function closeTray() {
  isOpen = false;
}

function clearHistory() {
  app.notificationService.clearHistory();
  closeTray();
}

async function openHelp() {
  try {
    await app.openUrl("https://github.com/LuckyLuuk12/kable/wiki");
  } catch (err) {
    error("Failed to open help wiki:", err);
    app.notificationService.error("Failed to open help page");
  }
}

// Close tray when clicking outside
function handleClickOutside(event: MouseEvent) {
  if (trayElement && !trayElement.contains(event.target as Node)) {
    closeTray();
  }
}

onMount(() => {
  document.addEventListener("click", handleClickOutside);
});

onDestroy(() => {
  document.removeEventListener("click", handleClickOutside);
});

// Map notification types to icons (using existing IconService icons)
const iconMap = {
  success: "check", // or "success"
  error: "error", // or "alert"
  warning: "warning", // or "alert"
  info: "info",
};

// Format timestamp
function formatTime(date: Date): string {
  const now = new Date();
  const diff = now.getTime() - date.getTime();
  const seconds = Math.floor(diff / 1000);
  const minutes = Math.floor(seconds / 60);
  const hours = Math.floor(minutes / 60);
  const days = Math.floor(hours / 24);

  if (seconds < 60) return "just now";
  if (minutes < 60) return `${minutes}m ago`;
  if (hours < 24) return `${hours}h ago`;
  if (days < 7) return `${days}d ago`;
  return date.toLocaleDateString();
}
</script>

<div class="notification-tray" bind:this={trayElement}>
  <button use:clickSound class="tray-toggle" onclick={toggleTray} aria-label="Notification history" title="Notification history">
    <Icon name="help" size="sm" />
    {#if app.notificationService.notificationHistory.length > 0}
      <span class="notification-badge">{app.notificationService.notificationHistory.length}</span>
    {/if}
  </button>

  {#if isOpen}
    <div class="tray-dropdown">
      <div class="tray-header">
        <h3>Notifications</h3>
        <div class="header-actions">
          <button use:clickSound class="help-btn" onclick={openHelp} title="Get help"> Get Help </button>
          {#if app.notificationService.notificationHistory.length > 0}
            <button use:clickSound class="clear-btn" onclick={clearHistory}>
              <Icon name="trash" size="sm" />
              Clear
            </button>
          {/if}
        </div>
      </div>

      <div class="tray-content">
        {#if app.notificationService.notificationHistory.length === 0}
          <div class="empty-state">
            <Icon name="activity" size="lg" />
            <p>No notifications yet</p>
          </div>
        {:else}
          {#each app.notificationService.notificationHistory as notification (notification.id)}
            <div class="tray-item notification-{notification.type}">
              <div class="item-icon">
                <Icon name={iconMap[notification.type]} size="sm" />
              </div>
              <div class="item-content">
                {#if notification.markdown}
                  <!-- eslint-disable-next-line svelte/no-at-html-tags -->
                  <div class="item-message">{@html sanitizeHtml(notification.message)}</div>
                {:else}
                  <div class="item-message">{notification.message}</div>
                {/if}
                <div class="item-time">
                  {formatTime(notification.timestamp)}
                </div>
              </div>
            </div>
          {/each}
        {/if}
      </div>
    </div>
  {/if}
</div>

<style lang="scss">
.notification-tray {
  position: relative;
  display: flex;
  align-items: center;
}

.tray-toggle {
  position: relative;
  background: transparent;
  border: none;
  color: $color-text;
  cursor: pointer;
  padding: $space-sm;
  border-radius: $radius-md;
  transition: all $motion-md $motion-ease-in-out;
  display: flex;
  align-items: center;
  justify-content: center;

  &:hover {
    background: $color-hover;
    color: $color-accent;
  }
}

.notification-badge {
  position: absolute;
  top: $space-xs;
  right: $space-xs;
  background: $color-error;
  color: $color-text;
  font-size: $font-2xs;
  font-weight: 700;
  padding: $space-2xs $space-xs;
  border-radius: $radius-round;
  min-width: 1rem;
  text-align: center;
  line-height: 1;
}

.tray-dropdown {
  position: absolute;
  top: calc(100% + $space-sm);
  right: 0;
  width: $layout-container-2;
  max-height: 500px;
  background: $color-surface-3;
  border: 1px solid $color-border;
  border-radius: $radius-md;
  box-shadow: $shadows-5;
  display: flex;
  flex-direction: column;
  animation: dropdownSlide $motion-md $motion-ease-out;
  z-index: 10001;
}

.tray-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: $space-lg $space-lg;
  border-bottom: 1px solid $color-border;

  h3 {
    margin: 0;
    font-size: $font-md;
    font-weight: 600;
    color: $color-text;
  }

  .header-actions {
    display: flex;
    align-items: center;
    gap: $space-sm;
  }

  .help-btn,
  .clear-btn {
    display: flex;
    align-items: center;
    gap: $space-xs;
    background: transparent;
    border: none;
    font-size: $font-sm;
    cursor: pointer;
    padding: $space-xs $space-sm;
    border-radius: $radius-sm;
    transition: all $motion-sm;
  }

  .help-btn {
    color: $color-accent;

    &:hover {
      background: color-mix(in srgb, $color-accent 10%, transparent);
      color: $color-accent;
    }
  }

  .clear-btn {
    color: $color-text-muted;

    &:hover {
      background: color-mix(in srgb, $color-error 10%, transparent);
      color: $color-error;
    }
  }
}

.tray-content {
  flex: 1;
  overflow-y: auto;
  padding: $space-sm;
  max-height: 400px;
}

.empty-state {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  padding: $space-3xl $space-lg;
  color: $color-text-muted;
  gap: $space-sm;

  p {
    margin: 0;
    font-size: $font-sm;
  }
}

.tray-item {
  display: flex;
  align-items: flex-start;
  gap: $space-md;
  padding: $space-md;
  border-radius: $radius-md;
  margin-bottom: $space-sm;
  transition: background $motion-sm;
  border-left: 3px solid transparent;

  &:hover {
    background: $color-hover;
  }

  &.notification-success {
    border-left-color: $color-success;
    .item-icon {
      color: $color-success;
    }
  }

  &.notification-error {
    border-left-color: $color-error;
    .item-icon {
      color: $color-error;
    }
  }

  &.notification-warning {
    border-left-color: $color-warning;
    .item-icon {
      color: $color-warning;
    }
  }

  &.notification-info {
    border-left-color: $color-accent;
    .item-icon {
      color: $color-accent;
    }
  }
}

.item-icon {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  margin-top: $space-2xs;
}

.item-content {
  flex: 1;
  min-width: 0;

  .item-message {
    font-size: $font-sm;
    color: $color-text;
    margin-bottom: $space-xs;
    word-wrap: break-word;

    :global(code) {
      background: $color-background;
      padding: $space-2xs $space-xs;
      border-radius: $radius-md;
      font-family: $font-mono;
      font-size: 0.85em;
    }
  }

  .item-time {
    font-size: $font-xs;
    color: $color-text-muted;
  }
}

@keyframes dropdownSlide {
  from {
    opacity: 0;
    transform: translateY(-0.5rem);
  }
  to {
    opacity: 1;
    transform: translateY(0);
  }
}
</style>
