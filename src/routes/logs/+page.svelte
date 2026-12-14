<script lang="ts">
import { app, LogsInstanceTabs, LogsToolbar, LogsViewer } from "#lib";
import type { LogEvent } from "#lib/services/logs.svelte.js";
import { page } from "$app/state";

let selectedInstanceId = $state<string | null>(null);

// Select the game instance requested via `?instance=<runtimeId>` (e.g. by the
// "open logs on launch/close/crash" behaviour), also when already on this page.
$effect(() => {
  const requested = page.url.searchParams.get("instance");

  if (requested !== null) {
    selectedInstanceId = requested;
  }
});
let searchTerm = $state("");
let searchMode = $state<"normal" | "regex" | "fuzzy">("fuzzy");
let autoScroll = $state(true);

let logLevelFilters = $state<Record<LogEvent["level"], boolean>>({
  error: true,
  warn: true,
  info: true,
  debug: true,
});

const selectedLogs = $derived.by(() => {
  if (selectedInstanceId === null) {
    return app.logsService.launcherLogs;
  }

  return app.logsService.gameLogs.get(selectedInstanceId) ?? [];
});

const instances = $derived(Array.from(app.logsService.gameInstances.values()));
</script>

<div class="page">
  <div class="page-body">
    <LogsToolbar bind:searchTerm bind:searchMode bind:autoScroll bind:logLevelFilters {selectedInstanceId} logs={selectedLogs} />

    <LogsInstanceTabs {instances} bind:selectedInstanceId />

    <LogsViewer logs={selectedLogs} {searchTerm} {searchMode} bind:autoScroll bind:logLevelFilters />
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
</style>
