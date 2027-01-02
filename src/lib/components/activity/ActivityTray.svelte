<!-- @component
ActivityTray - Progress of launches, installs and other downloads

Shows a small progress bar in the titlebar while something the user started is
running. Clicking it opens a panel with the details and recent history. It is
hidden when nothing has happened yet.
-->
<script lang="ts">
import { Icon, app, clickSound, type Activity } from "#lib";
import LoadingText from "#lib/components/pranks/LoadingText.svelte";
import { formatBytes } from "#lib/utils/format.js";
import { onMount } from "svelte";

/** Work shorter than this never shows the bar, so that it does not flash. */
const SHOW_DELAY_MS = 300;

/** How long the bar stays visible after the last activity finished. */
const HIDE_DELAY_MS = 1500;

let isOpen = $state(false);
let showBar = $state(false);
let trayElement: HTMLDivElement | undefined = $state();

/** Failed activities the user has seen in the panel. */
let seenFailures = $state.raw<number[]>([]);

const service = app.activityService;

let isRunning = $derived(service.running.length > 0);
let failures = $derived(service.activities.filter((activity) => activity.state === "failed").map((activity) => activity.id));
let hasUnseenFailure = $derived(!isOpen && failures.some((id) => !seenFailures.includes(id)));
let percentage = $derived(isRunning ? service.progress && Math.round(service.progress * 100) : 100);

let label = $derived.by(() => {
  if (!isRunning) return hasUnseenFailure ? "An activity failed" : "Recent activity";
  const title = service.running.length === 1 ? service.running[0].title : `${service.running.length} activities`;
  return percentage === null ? title : `${title} (${percentage}%)`;
});

$effect(() => {
  const running = isRunning;
  const timeout = setTimeout(() => (showBar = running), running ? SHOW_DELAY_MS : HIDE_DELAY_MS);

  return () => clearTimeout(timeout);
});

$effect(() => {
  if (isOpen) seenFailures = failures;
});

function handleClickOutside(event: MouseEvent) {
  if (trayElement && !trayElement.contains(event.target as Node)) isOpen = false;
}

function handleKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") isOpen = false;
}

// Capturing, because buttons inside the panel may be gone once the event bubbles up.
onMount(() => {
  document.addEventListener("click", handleClickOutside, true);
  return () => document.removeEventListener("click", handleClickOutside, true);
});

function details(activity: Activity): string {
  const parts: string[] = [];

  if (activity.files_total > 0) parts.push(`${activity.files_done} of ${activity.files_total} files`);

  const done = activity.bytes_done ?? 0;
  const total = activity.bytes_total ?? 0;
  const speed = activity.bytes_per_second ?? 0;

  if (total > 0) parts.push(`${formatBytes(done, 1)} of ${formatBytes(total, 1)}`);
  else if (done > 0) parts.push(formatBytes(done, 1));

  if (speed > 0) parts.push(`${formatBytes(speed, 1)}/s`);

  return parts.join(" · ");
}
</script>

<svelte:window onkeydown={handleKeydown} />

{#snippet bar(value: number | null, failed: boolean)}
  <span class="bar" class:indeterminate={value === null} class:failed>
    <span class="fill" style:width={value === null ? undefined : `${value}%`}></span>
  </span>
{/snippet}

{#if showBar || isOpen || service.activities.length > 0}
  <div class="activity-tray" bind:this={trayElement}>
    <button use:clickSound class="tray-toggle" onclick={() => (isOpen = !isOpen)} aria-label={label} aria-expanded={isOpen} title={label}>
      {#if showBar || hasUnseenFailure}
        <span class="titlebar-bar">{@render bar(percentage, hasUnseenFailure)}</span>
      {:else}
        <Icon name="download" size="sm" />
      {/if}
    </button>

    {#if isOpen}
      <div class="tray-dropdown">
        <div class="tray-header">
          <h3>Activity</h3>
          {#if service.activities.length > service.running.length}
            <button use:clickSound class="clear-btn" onclick={() => service.clearFinished()}>
              <Icon name="trash" size="sm" />
              Clear finished
            </button>
          {/if}
        </div>

        <div class="tray-content">
          {#each service.activities as activity (activity.id)}
            {@const activityDetails = details(activity)}
            <div class="activity {activity.state}">
              <div class="activity-title">
                <span class="name" title={activity.title}>{activity.title}</span>
                {#if activity.state === "succeeded"}
                  <span class="status">Done</span>
                {:else if activity.state === "failed"}
                  <span class="status">Failed</span>
                {:else if activity.progress !== null}
                  <span class="status">{Math.round(activity.progress * 100)}%</span>
                {/if}
              </div>

              {#if activity.state === "running"}
                {@render bar(activity.progress && activity.progress * 100, false)}
                <div class="activity-info">
                  <LoadingText text={activity.phase ?? "Working"} />{activityDetails && ` · ${activityDetails}`}
                </div>

                {#if activity.downloads.length > 0}
                  <ul class="downloads">
                    {#each activity.downloads as download, index (index)}
                      <li>
                        <span class="name" title={download.name}>{download.name}</span>
                        <span>
                          {formatBytes(download.bytes_done ?? 0, 1)}{download.bytes_total ? ` / ${formatBytes(download.bytes_total, 1)}` : ""}
                        </span>
                      </li>
                    {/each}
                    {#if activity.active_downloads > activity.downloads.length}
                      <li>and {activity.active_downloads - activity.downloads.length} more</li>
                    {/if}
                  </ul>
                {/if}
              {:else if activity.error}
                <div class="activity-info">{activity.error}</div>
              {/if}
            </div>
          {:else}
            <p class="empty-state">No recent activity</p>
          {/each}
        </div>
      </div>
    {/if}
  </div>
{/if}

<style lang="scss">
.activity-tray {
  position: relative;
  display: flex;
  align-items: center;
}

.tray-toggle {
  display: flex;
  align-items: center;
  justify-content: center;
  min-height: 1.75rem;
  padding: $space-xs $space-sm;
  border: none;
  border-radius: $radius-md;
  background: transparent;
  color: $color-text;
  cursor: pointer;
  transition: background $motion-md $motion-ease-in-out;

  &:hover {
    background: $color-hover;
    color: $color-accent;
  }
}

.titlebar-bar {
  display: block;
  width: 120px;
}

.bar {
  display: block;
  position: relative;
  width: 100%;
  height: 0.375rem;
  border-radius: $radius-round;
  background: color-mix(in srgb, $color-text 18%, transparent);
  overflow: hidden;
}

.fill {
  display: block;
  height: 100%;
  border-radius: inherit;
  background: $color-accent;
  transition: width $motion-sm linear;
}

.bar.failed .fill {
  background: $color-error;
}

.bar.indeterminate .fill {
  position: absolute;
  width: 35%;
  animation: slide 1.2s $motion-ease-in-out infinite;
}

.tray-dropdown {
  position: absolute;
  top: calc(100% + $space-sm);
  right: 0;
  z-index: 10001;
  display: flex;
  flex-direction: column;
  width: $layout-container-2;
  max-height: 500px;
  border: 1px solid $color-border;
  border-radius: $radius-md;
  background: $color-surface-3;
  box-shadow: $shadows-5;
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
}

.clear-btn {
  display: flex;
  align-items: center;
  gap: $space-xs;
  padding: $space-xs $space-sm;
  border: none;
  border-radius: $radius-sm;
  background: transparent;
  color: $color-text-muted;
  font-size: $font-sm;
  cursor: pointer;

  &:hover {
    color: $color-error;
  }
}

.tray-content {
  flex: 1;
  overflow-y: auto;
  padding: $space-sm;
}

.activity {
  display: flex;
  flex-direction: column;
  gap: $space-xs;
  padding: $space-md;
  font-size: $font-sm;

  &.succeeded .status {
    color: $color-text-muted;
  }

  &.failed .status {
    color: $color-error;
  }
}

.activity-title,
.downloads li {
  display: flex;
  justify-content: space-between;
  gap: $space-md;

  span:last-child {
    flex-shrink: 0;
    font-variant-numeric: tabular-nums;
  }

  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
}

.activity-title {
  color: $color-text;
  font-weight: 600;
}

.activity-info,
.downloads {
  color: $color-text-muted;
  font-size: $font-xs;
  overflow-wrap: anywhere;
  user-select: text;
}

.downloads {
  display: flex;
  flex-direction: column;
  gap: $space-2xs;
  margin: 0;
  padding: 0;
  list-style: none;
}

.empty-state {
  margin: 0;
  padding: $space-2xl $space-lg;
  color: $color-text-muted;
  font-size: $font-sm;
  text-align: center;
}

@keyframes slide {
  from {
    left: -35%;
  }
  to {
    left: 100%;
  }
}

@media (prefers-reduced-motion: reduce) {
  .bar.indeterminate .fill {
    left: 0;
    width: 100%;
    opacity: 0.5;
    animation: none;
  }
}
</style>
