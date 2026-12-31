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
import { getContext } from "svelte";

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

function versions(change: CompatibilityChange): string {
  const parts = change.action === "disable" ? [change.current_version ?? change.filename] : [change.current_version, change.target_version];

  return parts.filter((part) => part !== null).join(" → ");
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

{#snippet row(title: string, iconUrl: string | null, version: string, detail: string | null, label: string, kind: string)}
  <li class="row">
    {#if iconUrl}
      <img src={iconUrl} alt="" loading="lazy" />
    {:else}
      <span class="icon-placeholder"><Icon name="cube" forceType="svg" size="sm" /></span>
    {/if}

    <div class="row-details">
      <div class="row-title">
        <strong>{title}</strong>
        {#if version}<span>{version}</span>{/if}
      </div>
      {#if detail}<p>{detail}</p>{/if}
    </div>

    <span class="label {kind}">{label}</span>
  </li>
{/snippet}

<div class="compatibility-dialog" role="dialog" aria-modal="true" aria-labelledby="compatibility-title">
  <header>
    <h2 id="compatibility-title">Mod compatibility</h2>
    <p>{profile.metadata.name} · {summary}</p>
  </header>

  <div class="content">
    {#if report.loader_notice}
      <p class="notice">{report.loader_notice}</p>
    {/if}

    {#if report.issues.length > 0}
      <section>
        <h3>Current problems</h3>
        <ul>
          {#each report.issues as issue, index (index)}
            {@render row(issue.title, issue.icon_url, "", issue.message, issue.severity === "error" ? "Error" : "Warning", issue.severity)}
          {/each}
        </ul>
      </section>
    {/if}

    {#if report.changes.length > 0}
      <section>
        <h3>Suggested changes</h3>
        <p class="hint">Keeps as many mods as possible, on the newest versions that work together.</p>
        <ul>
          {#each report.changes as change, index (index)}
            {@render row(change.title, change.icon_url, versions(change), change.reason, ACTION_LABELS[change.action], change.action)}
          {/each}
        </ul>
      </section>
    {:else if report.checked > 0}
      <p class="hint">You are already using the best compatible set, there is nothing to change.</p>
    {/if}

    {#if report.held_back.length > 0}
      <details>
        <summary>{plural(report.held_back.length, "mod")} can't use a newer version yet</summary>
        <ul>
          {#each report.held_back as hold, index (index)}
            {@render row(hold.title, hold.icon_url, hold.version, hold.reason, "Held back", "held")}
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
  width: min(44rem, calc(100vw - var(--space-6)));
  max-height: min(48rem, calc(100vh - 1.5 * var(--space-6)));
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
    font-size: 22px;
    font-weight: 650;
  }

  p {
    margin-top: $space-2;
    color: $color-text-muted;
    font-size: 13px;
  }
}

.content {
  display: flex;
  flex: 1 1 auto;
  flex-direction: column;
  gap: $space-5;
  min-height: 0;
  padding: $space-4 $space-5;
  overflow-y: auto;
}

h3 {
  font-size: 14px;
  font-weight: 600;
}

.hint {
  color: $color-text-muted;
  font-size: 12px;
}

.notice {
  padding: $space-3 $space-4;
  background: $color-warning-muted;
  border: 1px solid $color-warning;
  border-radius: $space-2;
  font-size: 12px;
  line-height: 1.5;
}

ul {
  padding: 0;
  list-style: none;
}

details summary {
  color: $color-text-muted;
  font-size: 13px;
  cursor: pointer;
}

.row {
  display: flex;
  align-items: center;
  gap: $space-3;
  padding: $space-2 0;
  border-bottom: 1px solid $color-border-muted;

  &:last-child {
    border-bottom: none;
  }

  img,
  .icon-placeholder {
    display: grid;
    flex: 0 0 auto;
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
}

.row-details {
  flex: 1 1 auto;
  min-width: 0;

  p {
    margin-top: $space-1;
    color: $color-text-muted;
    font-size: 12px;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }
}

.row-title {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  gap: 0 $space-2;
  font-size: 13px;

  span {
    color: $color-text-muted;
    font-size: 11px;
    overflow-wrap: anywhere;
  }
}

.label {
  flex: 0 0 auto;
  padding: $space-1 $space-2;
  color: $color-text;
  background: $color-surface-2;
  border-radius: $space-1;
  font-size: 11px;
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
  font-size: 12px;
}

footer {
  display: flex;
  justify-content: flex-end;
  gap: $space-2;
  padding: $space-4 $space-5;
  border-top: 1px solid $color-border;
}

.button {
  min-height: calc(var(--space-6) + var(--space-1));
  padding: 0 $space-3;
  color: $color-text;
  border: 1px solid $color-border;
  border-radius: calc(var(--space-2) - 1px);
  background: transparent;
  font: inherit;
  font-size: 12px;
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
