<script lang="ts">
import { app, Icon, type LogLevelCounts } from "#lib";
import type { LogLevel } from "#lib/services/logs.svelte.js";

const LOG_LEVELS: LogLevel[] = ["error", "warn", "info", "debug"];

let {
  counts,
  selectedInstanceId = null,
  searchTerm = $bindable(""),
  searchMode = $bindable<"normal" | "regex" | "fuzzy">("fuzzy"),
  autoScroll = $bindable(true),
  logLevelFilters = $bindable({
    error: true,
    warn: true,
    info: true,
    debug: true,
  }),
}: {
  counts: LogLevelCounts;
  selectedInstanceId?: string | null;
  searchTerm?: string;
  searchMode?: "normal" | "regex" | "fuzzy";
  autoScroll?: boolean;
  logLevelFilters?: Record<LogLevel, boolean>;
} = $props();

let showLogLevelDropdown = $state(false);

const enabledLogLevelsCount = $derived(LOG_LEVELS.filter((level) => logLevelFilters[level]).length);

const logCounts = $derived(counts);

function getLogLevelDisplayName(level: LogLevel): string {
  switch (level) {
    case "error":
      return "Errors";
    case "warn":
      return "Warnings";
    case "info":
      return "Info";
    case "debug":
      return "Debug";
  }
}

function getLogLevelIcon(level: LogLevel): string {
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

function toggleLogLevel(level: LogLevel): void {
  logLevelFilters[level] = !logLevelFilters[level];
}

async function clearLogs(): Promise<void> {
  await app.logsService.clearLogs(selectedInstanceId);
}

function handleDocumentClick(event: MouseEvent): void {
  const target = event.target;

  if (!(target instanceof HTMLElement)) {
    return;
  }

  if (!target.closest(".log-level-dropdown")) {
    showLogLevelDropdown = false;
  }
}

$effect(() => {
  document.addEventListener("click", handleDocumentClick);

  return () => {
    document.removeEventListener("click", handleDocumentClick);
  };
});
</script>

<div class="filters-section">
  <div class="search-container">
    <Icon name="search" size="sm" />

    <input
      type="text"
      bind:value={searchTerm}
      class="search-input"
      placeholder={searchMode === "regex" ? "Search with regex..." : searchMode === "fuzzy" ? 'Fuzzy search (try "frge" for "forge")...' : "Search logs..."}
    />

    <div class="search-mode-selector">
      <button class:active={searchMode === "normal"} class="search-mode-button" title="Normal text search" onclick={() => (searchMode = "normal")}>
        <Icon name="text" size="sm" />
      </button>

      <button class:active={searchMode === "fuzzy"} class="search-mode-button" title="Fuzzy search" onclick={() => (searchMode = "fuzzy")}>
        <Icon name="zap" size="sm" />
      </button>

      <button class:active={searchMode === "regex"} class="search-mode-button" title="Regular expression search" onclick={() => (searchMode = "regex")}>
        <Icon name="code" size="sm" />
      </button>
    </div>
  </div>

  <div class="filter-controls">
    <div class="log-level-dropdown">
      <button type="button" class="dropdown-trigger" onclick={() => (showLogLevelDropdown = !showLogLevelDropdown)}>
        <span>Log Levels ({enabledLogLevelsCount}/4)</span>
        <Icon name={showLogLevelDropdown ? "chevron-up" : "chevron-down"} size="sm" />
      </button>

      {#if showLogLevelDropdown}
        <div class="dropdown-menu">
          <div class="dropdown-header">
            <span>Select log levels to display</span>
          </div>

          {#each LOG_LEVELS as level (level)}
            <label class="dropdown-item">
              <input type="checkbox" checked={logLevelFilters[level]} onchange={() => toggleLogLevel(level)} />

              <Icon name={getLogLevelIcon(level)} size="sm" />

              <span>{getLogLevelDisplayName(level)}</span>

              <span class="log-level-count">
                ({logCounts[level]})
              </span>
            </label>
          {/each}
        </div>
      {/if}
    </div>

    <label class="checkbox-label">
      <input type="checkbox" bind:checked={autoScroll} />
      <span>Auto-scroll</span>
    </label>

    <button class="btn btn-danger btn-sm" onclick={clearLogs} title="Clear current logs">
      <Icon name="trash" size="sm" />
      Clear
    </button>
  </div>
</div>

<style lang="scss">
.filters-section {
  display: flex;
  gap: $space-lg;
  align-items: center;
  padding: $space-lg;
  background: $color-surface-1;
  border-radius: $radius-md;
  border: 1px solid $color-border;

  .search-container {
    flex: 1;
    position: relative;
    display: flex;
    align-items: center;
    gap: $space-sm;

    .search-input {
      flex: 1;
      padding: $space-sm $space-md;
      font-size: $font-sm;

      &:focus {
        outline: none;
        border-color: $color-accent;
      }

      &::placeholder {
        color: $color-text-muted;
      }
    }

    .search-mode-selector {
      display: flex;
      background: $color-surface-2;
      border-radius: $radius-sm;
      overflow: hidden;

      .search-mode-button {
        display: flex;
        align-items: center;
        justify-content: center;
        min-width: 2.5rem;
        padding: $space-sm;
        background: transparent;
        border: none;
        border-right: 1px solid $color-border;
        color: $color-text-muted;
        cursor: pointer;
        transition: all $motion-md $motion-ease-in-out;

        &:last-child {
          border-right: none;
        }

        &:hover {
          background: $color-border;
          color: $color-text;
        }

        &.active {
          background: $color-accent;
          color: $color-text-muted;
        }

        &:focus {
          outline: none;
        }
      }
    }
  }

  .filter-controls {
    display: flex;
    gap: $space-lg;
    align-items: center;

    .log-level-dropdown {
      position: relative;

      .dropdown-trigger {
        display: flex;
        align-items: center;
        gap: $space-sm;
        padding: $space-sm $space-md;
        background: $color-surface-3;
        border: 1px solid $color-border;
        border-radius: $radius-sm;
        color: $color-text;
        font-size: $font-sm;
        font-weight: 500;
        cursor: pointer;
        white-space: nowrap;

        &:hover,
        &:focus {
          border-color: $color-accent;
        }
      }

      .dropdown-menu {
        position: absolute;
        top: calc(100% + $space-xs);
        right: 0;
        min-width: 180px;
        background: $color-surface-1;
        border: 1px solid $color-border;
        border-radius: $radius-md;
        box-shadow: $shadows-4;
        z-index: $layout-z-modal;
        overflow: hidden;

        .dropdown-header {
          padding: $space-md;
          background: $color-surface-2;
          border-bottom: 1px solid $color-border;
          color: $color-text-muted;
          font-size: $font-sm;
          font-weight: 600;
        }

        .dropdown-item {
          display: flex;
          align-items: center;
          gap: $space-sm;
          padding: $space-sm $space-md;
          font-size: $font-sm;
          cursor: pointer;

          &:hover {
            background: $color-surface-2;
          }

          input[type="checkbox"] {
            accent-color: $color-accent;
          }

          .log-level-count {
            min-width: 2.5em;
            margin-left: auto;
            color: $color-placeholder;
            text-align: right;
          }
        }
      }
    }

    .checkbox-label {
      display: flex;
      align-items: center;
      gap: $space-sm;
      font-size: $font-sm;
      cursor: pointer;

      input[type="checkbox"] {
        accent-color: $color-accent;
      }
    }
  }
}
</style>
