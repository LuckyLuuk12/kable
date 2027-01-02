<script lang="ts">
import { app, Icon, type LogInstance, type LogInstanceStatus } from "#lib";
import { tick } from "svelte";

let {
  instances,
  selectedInstanceId = $bindable<string | null>(null),
}: {
  instances: LogInstance[];
  selectedInstanceId?: string | null;
} = $props();

let now = $state(Date.now());

let tabList = $state<HTMLElement>();
let canScrollLeft = $state(false);
let canScrollRight = $state(false);

const hasFinishedInstances = $derived(instances.some((instance) => !app.logsService.isInstanceActive(instance)));

function updateScrollState(): void {
  if (!tabList) return;

  canScrollLeft = tabList.scrollLeft > 1;
  canScrollRight = tabList.scrollLeft + tabList.clientWidth < tabList.scrollWidth - 1;
}

function scrollTabs(direction: -1 | 1): void {
  tabList?.scrollBy({ left: direction * tabList.clientWidth * 0.75, behavior: "smooth" });
}

/** Lets a regular (vertical) mouse wheel scroll the tab strip horizontally. */
function handleWheel(event: WheelEvent): void {
  if (!tabList || Math.abs(event.deltaX) > Math.abs(event.deltaY)) return;
  if (tabList.scrollWidth <= tabList.clientWidth) return;

  event.preventDefault();
  tabList.scrollLeft += event.deltaY;
}

async function closeInstance(instance: LogInstance): Promise<void> {
  const index = instances.findIndex((candidate) => candidate.id === instance.id);
  const remaining = instances.filter((candidate) => candidate.id !== instance.id);

  if (!(await app.logsService.closeInstance(instance.id))) return;

  if (selectedInstanceId === instance.id) {
    // Select the neighbouring tab, or the launcher tab when none is left.
    selectedInstanceId = remaining[Math.min(index, remaining.length - 1)]?.id ?? null;
  }
}

async function closeFinishedInstances(): Promise<void> {
  await app.logsService.closeFinishedInstances();

  if (selectedInstanceId !== null && !app.logsService.getInstance(selectedInstanceId)) {
    selectedInstanceId = null;
  }
}

// Registered manually: the handler must be non-passive to call preventDefault().
$effect(() => {
  const element = tabList;
  if (!element) return;

  element.addEventListener("wheel", handleWheel, { passive: false });
  return () => element.removeEventListener("wheel", handleWheel);
});

// Keep the selected tab visible, e.g. when it was selected via ?instance=.
$effect(() => {
  const id = selectedInstanceId;

  void tick().then(() => {
    const tab = tabList?.querySelector<HTMLElement>(`[data-instance-id="${id ?? "launcher"}"]`);
    tab?.scrollIntoView({ block: "nearest", inline: "nearest", behavior: "smooth" });
  });
});

// Re-evaluate the scroll arrows when tabs are added/removed or the strip is resized.
$effect(() => {
  void instances.length;

  if (!tabList) return;

  const observer = new ResizeObserver(updateScrollState);
  observer.observe(tabList);
  void tick().then(updateScrollState);

  return () => observer.disconnect();
});

$effect(() => {
  const interval = window.setInterval(() => {
    now = Date.now();
  }, 1000);

  return () => {
    window.clearInterval(interval);
  };
});

function getStatusIcon(status: LogInstanceStatus): string {
  switch (status) {
    case "launching":
      return "rocket";
    case "running":
      return "play";
    case "closed":
      return "check";
    case "crashed":
      return "alert";
    case "stopped":
      return "square";
  }
}

function getStatusColor(status: LogInstanceStatus): string {
  switch (status) {
    case "launching":
      return "warning";
    case "running":
      return "success";
    case "closed":
      return "info";
    case "crashed":
      return "danger";
    case "stopped":
      return "secondary";
  }
}

function getInstanceDisplayName(instance: LogInstance): string {
  // Finished games show how long they ran rather than counting up forever.
  const end = instance.completedAt ?? now;
  const duration = Math.max(0, Math.floor((end - (instance.launchedAt ?? end)) / 1000));

  const durationText =
    duration < 60 ? `${duration}s` : duration < 3600 ? `${Math.floor(duration / 60)}m` : `${Math.floor(duration / 3600)}h ${Math.floor((duration % 3600) / 60)}m`;

  return `${instance.profileName} (${durationText})`;
}
</script>

<div class="tabs-container">
  {#if canScrollLeft}
    <button type="button" class="scroll-button" title="Scroll tabs left" aria-label="Scroll tabs left" onclick={() => scrollTabs(-1)}>
      <Icon name="chevron-left" size="sm" />
    </button>
  {/if}

  <div class="tab-list" role="tablist" bind:this={tabList} onscroll={updateScrollState}>
    <button
      type="button"
      role="tab"
      aria-selected={selectedInstanceId === null}
      data-instance-id="launcher"
      class:active={selectedInstanceId === null}
      class="tab-button"
      onclick={() => (selectedInstanceId = null)}
    >
      <Icon name="globe" size="sm" />
      <span>Launcher</span>
    </button>

    {#each instances as instance (instance.id)}
      {@const closable = !app.logsService.isInstanceActive(instance)}

      <div
        role="tab"
        tabindex="0"
        aria-selected={selectedInstanceId === instance.id}
        data-instance-id={instance.id}
        class:active={selectedInstanceId === instance.id}
        class="tab-button"
        onclick={() => (selectedInstanceId = instance.id)}
        onkeydown={(event) => {
          if (event.key === "Enter" || event.key === " ") {
            event.preventDefault();
            selectedInstanceId = instance.id;
          } else if (event.key === "Delete" && closable) {
            void closeInstance(instance);
          }
        }}
        onauxclick={(event) => {
          // Middle-click closes a finished tab, like in a browser.
          if (event.button === 1 && closable) {
            event.preventDefault();
            void closeInstance(instance);
          }
        }}
      >
        <Icon name={getStatusIcon(instance.status)} size="sm" />

        <span>{getInstanceDisplayName(instance)}</span>

        <span class="status-badge {getStatusColor(instance.status)}">
          {instance.status}
        </span>

        {#if closable}
          <button
            type="button"
            class="close-button"
            title="Close tab"
            aria-label="Close {instance.profileName} logs"
            onclick={(event) => {
              event.stopPropagation();
              void closeInstance(instance);
            }}
          >
            <Icon name="close" size="sm" />
          </button>
        {/if}
      </div>
    {/each}
  </div>

  {#if canScrollRight}
    <button type="button" class="scroll-button" title="Scroll tabs right" aria-label="Scroll tabs right" onclick={() => scrollTabs(1)}>
      <Icon name="chevron-right" size="sm" />
    </button>
  {/if}

  {#if hasFinishedInstances}
    <button
      type="button"
      class="scroll-button close-finished"
      title="Close all finished games"
      aria-label="Close all finished games"
      onclick={() => void closeFinishedInstances()}
    >
      <Icon name="trash" size="sm" />
    </button>
  {/if}
</div>

<style lang="scss">
.tabs-container {
  display: flex;
  align-items: stretch;
  min-width: 0;
  background: $color-surface-1;
  border: 1px solid $color-border;
  border-radius: $radius-md $radius-md 0 0;

  .scroll-button {
    display: flex;
    flex: 0 0 auto;
    align-items: center;
    justify-content: center;
    padding: 0 $space-sm;
    background: transparent;
    border: none;
    border-right: 1px solid $color-border;
    color: $color-placeholder;
    cursor: pointer;

    &:hover {
      color: $color-text;
      background: color-mix(in srgb, $color-text 6%, transparent);
    }

    &:not(:first-child) {
      border-right: none;
      border-left: 1px solid $color-border;
    }
  }

  .tab-list {
    display: flex;
    flex: 1 1 auto;
    gap: 0.05rem;
    min-width: 0;
    overflow-x: auto;
    overscroll-behavior-x: contain;
    scrollbar-width: thin;

    .tab-button {
      display: flex;
      align-items: center;
      gap: $space-sm;
      padding: $space-md $space-lg;
      background: transparent;
      border: none;
      border-right: 1px solid $color-border;
      border-radius: $radius-md $radius-md 0 0;
      color: $color-placeholder;
      font-size: $font-sm;
      font-weight: 500;
      cursor: pointer;
      white-space: nowrap;
      transition: all $motion-md $motion-ease-in-out;

      &:last-child {
        border-right: none;
      }

      &:hover {
        color: $color-text;
      }

      &.active {
        background: $color-accent;
        color: $color-text;
      }

      &:focus-visible {
        outline: 2px solid $color-accent;
        outline-offset: -2px;
      }

      .close-button {
        display: flex;
        align-items: center;
        justify-content: center;
        margin-right: calc(-1 * $space-sm);
        padding: $space-2xs;
        background: transparent;
        border: none;
        border-radius: calc($radius-md * 0.5);
        color: inherit;
        opacity: 0.6;
        cursor: pointer;

        &:hover {
          opacity: 1;
          background: color-mix(in srgb, $color-text 12%, transparent);
        }
      }

      .status-badge {
        padding: $space-2xs $space-xs;
        border-radius: calc($radius-md * 0.5);
        font-size: $font-sm;
        font-weight: 600;

        &.success {
          background: color-mix(in srgb, $color-success 10%, transparent);
          color: $color-success;
        }

        &.warning {
          background: color-mix(in srgb, $color-warning 10%, transparent);
          color: $color-warning;
        }

        &.danger {
          background: color-mix(in srgb, $color-error 10%, transparent);
          color: $color-error;
        }

        &.info {
          background: color-mix(in srgb, $color-info 10%, transparent);
          color: $color-info;
        }

        &.secondary {
          background: color-mix(in srgb, $color-text 20%, transparent);
          color: $color-text;
        }
      }
    }
  }
}
</style>
