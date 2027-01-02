<!-- @component
ProjectCompatibilityModal - shows whether a profile's mods work together, and offers to switch
to the best compatible set.

@example
```ts
void app.show(ProjectCompatibilityModal, { profile, report, onApply: (changes) => applyChanges(changes) });
```
-->
<script lang="ts">
import { type CompatibilityAction, type CompatibilityChange, type CompatibilityReport, Icon, type KableProfile } from "#lib";
import { clickSound } from "#lib/actions/index.js";
import { MODAL_CONTEXT, type ModalContext } from "#lib/utils/modal.js";
import type { VersionInfo } from "#lib/utils/versions.js";
import { getContext } from "svelte";

import VersionChange from "./VersionChange.svelte";

interface Props {
  profile: KableProfile;
  report: CompatibilityReport;
  onApply: (changes: CompatibilityChange[]) => Promise<void>;
}

const modal = getContext<ModalContext>(MODAL_CONTEXT);

let { profile, report, onApply }: Props = $props();

let applying = $state(false);
let errorMessage = $state<string | null>(null);

const errorCount = $derived(report.issues.filter((issue) => issue.severity === "error").length);

const summary = $derived.by(() => {
  if (errorCount > 0) {
    return `${plural(errorCount, "problem")} found in ${plural(report.checked, "enabled mod")}.`;
  }

  return report.checked > 0 ? `No conflicts found in ${plural(report.checked, "enabled mod")}.` : "There are no enabled mods to check.";
});

const ACTION_LABELS: Record<CompatibilityAction, string> = {
  disable: "Disable",
  downgrade: "Downgrade",
  install: "Install",
  enable: "Enable",
  update: "Update",
};

function plural(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? "" : "s"}`;
}

/** Adds what the mods were checked for, which authors often repeat in their version numbers. */
function versionInfo(version: string | null): VersionInfo | null {
  const { loader, minecraft_version } = profile.version;

  return version === null ? null : { version_number: version, loaders: [loader], game_versions: minecraft_version ? [minecraft_version] : [] };
}

async function apply(): Promise<void> {
  if (applying) return;

  applying = true;
  errorMessage = null;

  try {
    await onApply(report.changes);
    modal.dismiss();
  } catch (err) {
    errorMessage = err instanceof Error ? err.message : String(err);
  } finally {
    applying = false;
  }
}
</script>

{#snippet icon(url: string | null)}
  {#if url}
    <img src={url} alt="" loading="lazy" />
  {:else}
    <span class="icon-placeholder"><Icon name="cube" size="sm" /></span>
  {/if}
{/snippet}

<div class="compatibility-dialog" role="dialog" aria-modal="true" aria-labelledby="compatibility-title">
  <header>
    <h2 id="compatibility-title">Mod compatibility</h2>
    <p>{profile.metadata.name} · {summary}</p>
  </header>

  <div class="results">
    {#if report.loader_notice}
      <p class="notice">{report.loader_notice}</p>
    {/if}

    {#if report.issues.length > 0}
      <section>
        <h3>Current problems</h3>
        <ul class="issues">
          {#each report.issues as issue, index (index)}
            <li>
              {@render icon(issue.icon_url)}
              <div>
                <strong class="title">{issue.title}</strong>
                <p class="reason">{issue.message}</p>
              </div>
              <span class="label {issue.severity}">{issue.severity === "error" ? "Error" : "Warning"}</span>
            </li>
          {/each}
        </ul>
      </section>
    {/if}

    {#if report.changes.length > 0}
      <section>
        <h3>Suggested changes</h3>
        <p class="hint">Keeps as many mods as possible, on the newest versions that work together.</p>
        <ul class="changes">
          {#each report.changes as change, index (index)}
            <li>
              {@render icon(change.icon_url)}
              <strong class="title">{change.title}</strong>
              <VersionChange from={versionInfo(change.current_version)} to={change.action === "disable" ? null : versionInfo(change.target_version)} />
              <span class="label {change.action}">{ACTION_LABELS[change.action]}</span>
              {#if change.reason}<p class="reason">{change.reason}</p>{/if}
            </li>
          {/each}
        </ul>
      </section>
    {:else if report.checked > 0}
      <p class="hint">You are already using the best compatible set, there is nothing to change.</p>
    {/if}

    {#if report.held_back.length > 0}
      <details>
        <summary>{plural(report.held_back.length, "mod")} can't use a newer version yet</summary>
        <ul class="changes">
          {#each report.held_back as hold, index (index)}
            <li>
              {@render icon(hold.icon_url)}
              <strong class="title">{hold.title}</strong>
              <VersionChange from={versionInfo(hold.version)} to={null} />
              <span class="label">Held back</span>
              <p class="reason">{hold.reason}</p>
            </li>
          {/each}
        </ul>
      </details>
    {/if}
  </div>

  {#if errorMessage}
    <div class="error-message" role="alert">
      <strong>The changes were not applied</strong>
      <p>{errorMessage}</p>
    </div>
  {/if}

  <footer>
    <button use:clickSound class="button secondary" type="button" disabled={applying} onclick={() => modal.dismiss()}>
      {report.changes.length > 0 ? "Cancel" : "Close"}
    </button>

    {#if report.changes.length > 0}
      <button use:clickSound class="button primary" type="button" disabled={applying} onclick={apply}>
        {applying ? "Applying…" : `Apply ${plural(report.changes.length, "change")}`}
      </button>
    {/if}
  </footer>
</div>

<style lang="scss">
.compatibility-dialog {
  display: flex;
  flex-direction: column;
  width: min($layout-container-5, calc(100vw - $space-6));
  max-height: min(48rem, calc(100vh - 1.5 * $space-6));
  overflow: hidden;
  color: $color-text;
  background: $color-surface-1;
  border: 1px solid $color-border;
  border-radius: $space-3;
  box-shadow: 0 $space-5 $space-8 $color-overlay;
}

h2,
h3,
p,
ul {
  margin: 0;
}

header {
  padding: $space-5;
  border-bottom: 1px solid $color-border;

  h2 {
    font-size: $font-2xl;
    font-weight: 650;
  }

  p {
    margin-top: $space-2;
    color: $color-text-muted;
    font-size: $font-sm;
  }
}

.results {
  display: flex;
  flex: 1 1 auto;
  flex-direction: column;
  gap: $space-5;
  min-height: 0;
  padding: $space-4 $space-5;
  overflow-y: auto;
}

h3 {
  font-size: $font-sm;
  font-weight: 600;
}

.hint {
  color: $color-text-muted;
  font-size: $font-xs;
}

.notice {
  padding: $space-3 $space-4;
  background: $color-warning-muted;
  border: 1px solid $color-warning;
  border-radius: $space-2;
  font-size: $font-xs;
  line-height: $font-line-normal;
}

// The columns are shared by all rows, so that the versions line up.
ul {
  display: grid;
  column-gap: $space-3;
  padding: 0;
  list-style: none;
}

.issues {
  grid-template-columns: auto minmax(0, 1fr) auto;
}

.changes {
  grid-template-columns: auto minmax(7rem, 1fr) fit-content(10rem) auto fit-content(13rem) auto;
}

details summary {
  color: $color-text-muted;
  font-size: $font-sm;
  cursor: pointer;
}

li {
  display: grid;
  grid-column: 1 / -1;
  grid-template-columns: subgrid;
  align-items: center;
  padding: $space-2 0;
  border-bottom: 1px solid $color-border-muted;

  &:last-child {
    border-bottom: none;
  }
}

img,
.icon-placeholder {
  display: grid;
  width: 32px;
  height: 32px;
  place-items: center;
  border-radius: $radius-md;
  object-fit: cover;
}

.icon-placeholder {
  color: $color-text-muted;
  background: $color-surface-2;
}

.title {
  min-width: 0;
  font-size: $font-sm;
  overflow-wrap: anywhere;
}

.reason {
  color: $color-text-muted;
  font-size: $font-xs;
  line-height: $font-line-normal;
  overflow-wrap: anywhere;

  // Below the title, next to the icon.
  .changes & {
    grid-column: 2 / -1;
  }
}

.label {
  justify-self: end;
  padding: $space-1 $space-2;
  color: $color-text;
  background: $color-surface-2;
  border-radius: $space-1;
  font-size: $font-2xs;
  font-weight: 600;

  &.error,
  &.disable {
    background: $color-error-muted;
  }

  &.warning,
  &.downgrade {
    background: $color-warning-muted;
  }

  &.install,
  &.enable {
    background: $color-info-muted;
  }

  &.update {
    background: $color-success-muted;
  }
}

.error-message {
  margin: 0 $space-5 $space-4;
  padding: $space-3 $space-4;
  color: $color-error;
  background: $color-error-muted;
  border: 1px solid $color-error;
  border-radius: $space-2;
  font-size: $font-xs;
}

footer {
  display: flex;
  justify-content: flex-end;
  gap: $space-2;
  padding: $space-4 $space-5;
  border-top: 1px solid $color-border;
}

.button {
  min-height: calc($space-6 + $space-1);
  padding: 0 $space-3;
  color: $color-text;
  border: 1px solid $color-border;
  border-radius: calc($space-2 - $radius-sm);
  background: transparent;
  font: inherit;
  font-size: $font-xs;
  font-weight: 600;
  cursor: pointer;

  &:hover:not(:disabled) {
    background: $color-hover;
  }

  &:focus-visible {
    outline: 2px solid $color-focus;
    outline-offset: 2px;
  }

  &:disabled {
    cursor: not-allowed;
    opacity: 0.55;
  }

  &.primary {
    background: $color-accent;
    border-color: $color-accent;

    &:hover:not(:disabled) {
      background: $color-accent-hover;
    }
  }
}
</style>
