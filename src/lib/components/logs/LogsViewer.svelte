<script lang="ts">
import { app, Icon, type LogEntry, type LogLevelCounts, type LogSearchMode } from "#lib";
import type { LogLevel } from "#lib/services/logs.svelte.js";
import { createVirtualizer } from "@tanstack/svelte-virtual";
import { onDestroy, tick, untrack } from "svelte";
import { get } from "svelte/store";

export type LogStats = { total: number; matching: number; counts: LogLevelCounts };

let {
  instanceId = null,
  searchTerm = "",
  searchMode = "fuzzy",
  autoScroll = $bindable(true),
  logLevelFilters = $bindable({
    error: true,
    warn: true,
    info: true,
    debug: true,
  }),
  stats = $bindable({ total: 0, matching: 0, counts: { error: 0, warn: 0, info: 0, debug: 0 } }),
}: {
  instanceId?: string | null;
  searchTerm?: string;
  searchMode?: LogSearchMode;
  autoScroll?: boolean;
  logLevelFilters?: Record<LogLevel, boolean>;
  stats?: LogStats;
} = $props();

const ESTIMATED_ROW_HEIGHT = 28;
const OVERSCAN = 8;
const BOTTOM_THRESHOLD = 50;
/** Extra rows fetched around the visible range, so small scrolls need no request. */
const FETCH_PADDING = 100;
const MAX_FETCH = 1_000;

let container = $state<HTMLElement>();
let copyNotification = $state(false);
let copiedCount = $state(0);

/** The fetched slice of matching rows: `rows[i]` is matching position `windowOffset + i`. */
let windowOffset = $state(0);
let rows = $state.raw<LogEntry[]>([]);
let loaded = $state(false);

let isAutoScrolling = false;
let autoScrollTimeout: ReturnType<typeof setTimeout> | undefined;
let copyNotificationTimeout: ReturnType<typeof setTimeout> | undefined;

const filter = $derived({
  instanceId,
  levels: (Object.keys(logLevelFilters) as LogLevel[]).filter((level) => logLevelFilters[level]),
  search: searchTerm,
  searchMode,
});

const rowVirtualizer = createVirtualizer({
  count: 0,
  getScrollElement: () => container ?? null,
  estimateSize: () => ESTIMATED_ROW_HEIGHT,
  overscan: OVERSCAN,
  getItemKey: (index) => {
    const row = rowAt(index);
    return row ? `e${row.id}` : `i${index}`;
  },
});

const virtualItems = $derived($rowVirtualizer.getVirtualItems());
const totalHeight = $derived($rowVirtualizer.getTotalSize());

const hasActiveFilters = $derived(Boolean(searchTerm) || Object.values(logLevelFilters).some((enabled) => !enabled));

function rowAt(index: number): LogEntry | undefined {
  return rows[index - windowOffset];
}

//? -------------------------
//? Fetching
//? -------------------------

let inFlight = false;
let rerunRequested = false;
let generation = 0;

/**
 * Refetches the row count and the rows around the visible range (or the tail when
 * auto-scrolling). Calls during a request are coalesced into one follow-up.
 */
async function refresh(): Promise<void> {
  if (inFlight) {
    rerunRequested = true;
    return;
  }

  inFlight = true;

  try {
    do {
      rerunRequested = false;
      await load();
    } while (rerunRequested);
  } finally {
    inFlight = false;
  }
}

async function load(): Promise<void> {
  const currentGeneration = generation;
  const currentFilter = untrack(() => $state.snapshot(filter));

  let page;

  try {
    // Count first (cheap), so the window can be placed at the tail when following.
    const head = await app.logsService.query(currentFilter, 0, 0);
    if (currentGeneration !== generation) return;

    const followTail = untrack(() => autoScroll);
    const [visibleStart, visibleEnd] = visibleRange(head.matching, followTail);
    const offset = Math.max(0, visibleStart - FETCH_PADDING);
    const limit = Math.min(MAX_FETCH, visibleEnd - offset + FETCH_PADDING);

    page = await app.logsService.query(currentFilter, offset, limit);
  } catch (cause) {
    console.error("[LogsViewer] Failed to load logs:", cause);
    return;
  }

  if (currentGeneration !== generation) return;

  const previousMatching = stats.matching;

  stats = { total: page.total, matching: page.matching, counts: page.counts };
  windowOffset = page.offset;
  rows = page.logs;
  loaded = true;

  syncVirtualizerCount(page.matching);

  if (untrack(() => autoScroll) && page.matching > 0 && page.matching !== previousMatching) {
    await tick();
    scrollToBottom();
  }
}

/** Visible matching positions [start, end), estimated from the virtualizer. */
function visibleRange(matching: number, followTail: boolean): [number, number] {
  const items = get(rowVirtualizer).getVirtualItems();
  const visibleCount = Math.max(items.length, Math.ceil((container?.clientHeight ?? 800) / ESTIMATED_ROW_HEIGHT));

  if (followTail || items.length === 0) {
    return [Math.max(0, matching - visibleCount), matching];
  }

  const start = Math.min(items[0].index, matching);
  return [start, Math.min(matching, start + visibleCount)];
}

// Stream or filter changed: start over.
$effect(() => {
  void filter;

  untrack(() => {
    generation++;
    rows = [];
    windowOffset = 0;
    loaded = false;
    stats = { total: 0, matching: 0, counts: { error: 0, warn: 0, info: 0, debug: 0 } };
    syncVirtualizerCount(0);
    get(rowVirtualizer).measure();

    if (container) container.scrollTop = 0;
  });

  // A filter change while a request is running must not wait for its result.
  inFlight = false;
  void refresh();
});

// New logs in this stream.
$effect(() => {
  void app.logsService.revision(instanceId);
  void refresh();
});

// Scrolled outside the fetched window.
$effect(() => {
  const items = virtualItems;
  if (items.length === 0 || !loaded) return;

  untrack(() => {
    // Clamp to existing rows so a shrinking list can't cause repeated refetches.
    const last = Math.min(items[items.length - 1].index, stats.matching - 1);
    const first = Math.min(items[0].index, last);

    if (last >= 0 && (first < windowOffset || last >= windowOffset + rows.length)) {
      void refresh();
    }
  });
});

//? -------------------------
//? Virtual list
//? -------------------------

function syncVirtualizerCount(count: number): void {
  const virtualizer = get(rowVirtualizer);

  if (virtualizer.options.count === count) return;

  virtualizer.setOptions({
    ...virtualizer.options,
    count,
  });
}

function measureElement(node: HTMLElement) {
  get(rowVirtualizer).measureElement(node);

  return {
    destroy() {
      // TanStack Virtual owns the measurement observer.
    },
  };
}

//? -------------------------
//? Formatting & copying
//? -------------------------

function formatTime(timestamp: number | null): string {
  if (timestamp === null) return "--:--:--";

  return new Date(timestamp).toLocaleTimeString("en-US", {
    hour12: false,
  });
}

function getLevelIcon(level: LogLevel): string {
  switch (level) {
    case "error":
      return "alert";
    case "warn":
      return "warning";
    case "info":
      return "info";
    case "debug":
      return "bug";
  }
}

function getLevelClass(level: LogLevel): string {
  switch (level) {
    case "error":
      return "danger";
    case "warn":
      return "warning";
    case "info":
      return "info";
    case "debug":
      return "muted";
  }
}

function formatLogText(log: LogEntry): string {
  return `[${formatTime(log.timestamp)}] ${log.level.toUpperCase()} ${log.message}`;
}

async function copyLog(log: LogEntry): Promise<void> {
  await navigator.clipboard.writeText(formatLogText(log));
}

function showCopyNotification(count: number): void {
  copiedCount = count;
  copyNotification = true;

  if (copyNotificationTimeout) {
    clearTimeout(copyNotificationTimeout);
  }

  copyNotificationTimeout = setTimeout(() => {
    copyNotification = false;
    copyNotificationTimeout = undefined;
  }, 2000);
}

async function copyText(textFilter: typeof filter, count: number): Promise<void> {
  try {
    const text = await app.logsService.text($state.snapshot(textFilter));
    if (!text) return;

    await navigator.clipboard.writeText(text);
    showCopyNotification(count);
  } catch (cause) {
    console.error("[LogsViewer] Failed to copy logs:", cause);
  }
}

/** Copies every entry matching the current filters. */
function copyAllLogs(): Promise<void> {
  return copyText(filter, stats.matching);
}

/** Copies every entry of the stream, ignoring filters. */
function copyAllCurrentLogs(): Promise<void> {
  return copyText({ instanceId, levels: ["error", "warn", "info", "debug"], search: "", searchMode: "normal" }, stats.total);
}

//? -------------------------
//? Scrolling
//? -------------------------

function scrollToBottom(): void {
  if (!container || stats.matching === 0) return;

  autoScroll = true;
  isAutoScrolling = true;

  get(rowVirtualizer).scrollToIndex(stats.matching - 1, {
    align: "end",
  });

  if (autoScrollTimeout) {
    clearTimeout(autoScrollTimeout);
  }

  autoScrollTimeout = setTimeout(() => {
    isAutoScrolling = false;
    autoScrollTimeout = undefined;
  }, 150);
}

function handleScroll(): void {
  if (!container || isAutoScrolling) return;

  const distanceFromBottom = container.scrollHeight - container.scrollTop - container.clientHeight;

  const shouldAutoScroll = distanceFromBottom <= BOTTOM_THRESHOLD;

  // Avoid invalidating reactive state when the value has not changed.
  if (autoScroll !== shouldAutoScroll) {
    autoScroll = shouldAutoScroll;
  }
}

function handleKeyDown(event: KeyboardEvent): void {
  if (!(event.ctrlKey || event.metaKey) || event.key.toLowerCase() !== "a") {
    return;
  }

  const target = event.target;

  if (target instanceof HTMLElement) {
    const tagName = target.tagName.toLowerCase();

    if (tagName === "input" || tagName === "textarea" || tagName === "select" || target.isContentEditable) {
      return;
    }
  }

  event.preventDefault();
  event.stopPropagation();

  void copyAllCurrentLogs();
}

$effect(() => {
  window.addEventListener("keydown", handleKeyDown);

  return () => {
    window.removeEventListener("keydown", handleKeyDown);
  };
});

onDestroy(() => {
  generation++;

  if (autoScrollTimeout) clearTimeout(autoScrollTimeout);
  if (copyNotificationTimeout) clearTimeout(copyNotificationTimeout);
});
</script>

<div class="log-content">
  <div bind:this={container} class:copy-notification-active={copyNotification} class="log-container" onscroll={handleScroll}>
    {#if loaded && stats.matching === 0}
      <div class="empty-state">
        <div class="empty-icon">
          <Icon name={hasActiveFilters ? "search" : "archive"} size="xl" />
        </div>

        <h3>
          {hasActiveFilters ? "No logs match your filters" : "No logs yet"}
        </h3>

        <p>
          {hasActiveFilters ? "Try adjusting your search or filter settings" : "Launch an installation to see logs here"}
        </p>
      </div>
    {:else}
      <div class="log-entries-wrapper" style={`height: ${totalHeight + 8}px`}>
        <div class="log-entries">
          {#each virtualItems as virtualItem (virtualItem.key)}
            {@const index = virtualItem.index}
            {@const log = rowAt(index)}

            <div class="log-entry" data-index={index} use:measureElement style={`transform: translateY(${virtualItem.start}px)`}>
              {#if log}
                <button class="log-copy-icon" title="Copy log entry" aria-label="Copy log entry" onclick={() => copyLog(log)}>
                  <Icon name="clipboard" size="sm" />
                </button>

                <div class="log-timestamp">
                  {formatTime(log.timestamp)}
                </div>

                <div class="log-level badge {getLevelClass(log.level)}">
                  <Icon name={getLevelIcon(log.level)} size="sm" />
                  {log.level.toUpperCase()}
                </div>

                <div class="log-message">
                  <pre class="log-message-content"><code>{log.message}</code></pre>
                </div>
              {:else}
                <div class="log-message loading-row">…</div>
              {/if}
            </div>
          {/each}
        </div>
      </div>
    {/if}
  </div>

  {#if copyNotification}
    <div class="overlay-copy-notification" role="status" aria-live="polite">
      <div class="overlay-copy-content">
        <Icon name="clipboard" size="md" />
        <span>
          Copied {copiedCount}
          {copiedCount === 1 ? "log entry" : "log entries"}
        </span>
      </div>
    </div>
  {/if}

  <div class="status-bar">
    <div class="status-left">
      <span class="status-text">
        {stats.matching === stats.total ? `${stats.total} entries` : `${stats.matching} / ${stats.total} entries`}
      </span>

      {#if searchTerm && searchMode !== "normal"}
        <span>• {searchMode}</span>
      {/if}

      <button class="btn btn-secondary btn-sm" onclick={copyAllLogs} disabled={stats.matching === 0}>
        <Icon name="clipboard" size="sm" />
        Copy
      </button>

      {#if !autoScroll}
        <button class="btn btn-link btn-sm" onclick={scrollToBottom}>
          <Icon name="arrow-down" size="sm" forceType="svg" />
          Jump to bottom
        </button>
      {/if}
    </div>

    <div class="status-right">
      {#if autoScroll}
        <span class="auto-scroll-indicator">
          <Icon name="refresh" size="sm" forceType="svg" />
          Auto-scroll
        </span>
      {/if}
    </div>
  </div>
</div>

<style lang="scss">
.loading-row {
  color: $color-placeholder;
}

.log-content {
  position: relative;
  flex: 1;
  display: flex;
  flex-direction: column;
  min-height: 0;
  // height: 100%;
  max-height: 100%;

  .log-container {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    position: relative;
    background: $color-surface-1;
    border: 1px solid $color-border;
    border-radius: 0 0 $radius-md $radius-md;

    &.copy-notification-active {
      .log-entry {
        background: color-mix(in srgb, $color-accent, 10%, transparent);
      }
    }
  }

  .empty-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    height: 100%;
    padding: 2rem;
    text-align: center;
    color: $color-placeholder;

    .empty-icon {
      margin-bottom: 1rem;
      opacity: 0.5;
    }

    h3 {
      margin: 0 0 0.5rem;
      font-size: 1.25rem;
    }

    p {
      margin: 0;
      font-size: 0.9rem;
    }
  }

  .log-entries-wrapper {
    position: relative;
    width: 100%;
  }

  .log-entries {
    position: absolute;
    top: 4px;
    left: 0;
    right: 0;
    width: 100%;
  }

  .log-entry {
    position: absolute;
    top: 0;
    left: 0;
    width: 100%;
    box-sizing: border-box;
    display: flex;
    align-items: flex-start;
    gap: 0.5rem;
    min-height: 28px;
    padding: 0.25rem 0.5rem;
    border-radius: $radius-md;

    &:hover {
      background: $color-surface-2;

      .log-copy-icon {
        opacity: 1;
      }
    }

    .log-copy-icon {
      flex-shrink: 0;
      display: flex;
      align-items: center;
      justify-content: center;
      width: 1.5rem;
      height: 1.5rem;
      padding: 0;
      border: none;
      background: transparent;
      color: $color-placeholder;
      cursor: pointer;
      opacity: 0.3;
      border-radius: calc($radius-md * 0.5);

      &:hover {
        opacity: 1;
        color: $color-accent;
      }
    }

    .log-timestamp {
      flex-shrink: 0;
      min-width: 3rem;
      padding-top: 0.15rem;
      color: $color-placeholder;
      font-size: 0.75rem;
    }

    .log-level {
      flex-shrink: 0;
      display: flex;
      align-items: center;
      justify-content: center;
      gap: 0.25rem;
      min-width: 5.5rem;
      max-width: 5.5rem;
      margin-top: 0.05rem;
      font-size: 0.75rem;
      font-weight: 1000;
      border-radius: $radius-sm;
    }

    .log-message {
      flex: 1;
      min-width: 0;
      font-size: 0.9rem;
      line-height: 1.3;
      user-select: text;
      word-break: break-all;

      .log-message-content {
        margin: 0;
        padding: 0;
        font-family: "JetBrains Mono", "Fira Code", "Consolas", "Monaco", monospace;
        font-size: inherit;
        line-height: inherit;
        color: inherit;
        background: transparent;
        white-space: pre-wrap;
        overflow-wrap: break-word;
      }
    }
  }
}

.overlay-copy-notification {
  position: absolute;
  inset: 0;
  z-index: 10;
  display: flex;
  align-items: center;
  justify-content: center;
  pointer-events: none;
  background: rgba(0, 0, 0, 0.28);
  backdrop-filter: blur(6px);
}

.overlay-copy-content {
  display: inline-flex;
  align-items: center;
  gap: 0.75rem;
  padding: 1rem 1.25rem;
  background: $color-surface-2;
  color: $color-text;
  border: 1px solid $color-border;
  border-radius: calc($radius-md * 0.7);
  box-shadow: 0 14px 40px rgba(0, 0, 0, 0.45);
  font-weight: 800;
}

.status-bar {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 0.5rem;
  background: $color-surface-2;
  border-radius: $radius-sm;
  color: $color-placeholder;
  font-size: 0.75rem;

  .status-left,
  .status-right {
    display: flex;
    align-items: center;
    gap: 1rem;
  }

  .status-text {
    font-weight: 500;
  }

  .auto-scroll-indicator {
    display: flex;
    align-items: center;
    gap: 0.25rem;
    color: var(--green);
    font-weight: 500;
  }
}

.badge {
  &.danger {
    background: color-mix(in srgb, $color-error, 10%, transparent);
    color: $color-error;
    border: 1px solid color-mix(in srgb, $color-error, 20%, transparent);
  }

  &.warning {
    background: color-mix(in srgb, $color-warning, 10%, transparent);
    color: $color-warning;
    border: 1px solid color-mix(in srgb, $color-warning, 20%, transparent);
  }

  &.info {
    background: color-mix(in srgb, $color-info, 10%, transparent);
    color: $color-info;
    border: 1px solid color-mix(in srgb, $color-info, 20%, transparent);
  }

  &.muted {
    background: color-mix(in srgb, $color-text-muted, 10%, transparent);
    color: $color-text-muted;
    border: 1px solid color-mix(in srgb, $color-text-muted, 20%, transparent);
  }
}
</style>
