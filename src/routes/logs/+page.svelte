<script lang="ts">
import { app, LogsInstanceTabs, LogsToolbar, LogsViewer } from "#lib";
import type { LogStats } from "#lib/components/logs/LogsViewer.svelte";
import type { LogLevel } from "#lib/services/logs.svelte.js";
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

let stats = $state<LogStats>({ total: 0, matching: 0, counts: { error: 0, warn: 0, info: 0, debug: 0 } });

let logLevelFilters = $state<Record<LogLevel, boolean>>({
  error: true,
  warn: true,
  info: true,
  debug: true,
});

const instances = $derived(app.logsService.instances);
</script>

<div class="page">
  <div class="page-body">
    <LogsToolbar bind:searchTerm bind:searchMode bind:autoScroll bind:logLevelFilters {selectedInstanceId} counts={stats.counts} />

    <LogsInstanceTabs {instances} bind:selectedInstanceId />

    <LogsViewer instanceId={selectedInstanceId} {searchTerm} {searchMode} bind:autoScroll bind:logLevelFilters bind:stats />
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
