<!-- @component
ProjectUpdatesModal - shows which projects can be updated, from and to what version, before updating them.

@example
```ts
void app.show(ProjectUpdatesModal, { profile, updates, label: "mods", onUpdate: () => updateAll() });
```
-->
<script lang="ts">
import type { KableProfile, UpdateMap } from "#lib";
import { clickSound } from "#lib/actions/index.js";
import { MODAL_CONTEXT, type ModalContext } from "#lib/utils/modal.js";
import { getContext } from "svelte";

import ProjectUpdateRow from "./ProjectUpdateRow.svelte";

interface Props {
  profile: KableProfile;
  updates: UpdateMap[];
  /** What the projects are called, such as "mods". */
  label: string;
  onUpdate: () => void;
}

const modal = getContext<ModalContext>(MODAL_CONTEXT);

let { profile, updates, label, onUpdate }: Props = $props();

const rows = $derived(
  updates
    .flatMap(({ kable_project: project, update }) => (update?.versions[0] ? [{ project, target: update.versions[0] }] : []))
    .sort((a, b) => a.project.project.title.localeCompare(b.project.project.title)),
);

function updateAll(): void {
  modal.dismiss();
  onUpdate();
}
</script>

<div class="updates-dialog" role="dialog" aria-modal="true" aria-labelledby="updates-title">
  <header>
    <h2 id="updates-title">Available updates</h2>
    <p>{profile.metadata.name} · {rows.length} {rows.length === 1 ? "update" : "updates"} for your {label}</p>
  </header>

  <ul>
    {#each rows as row (row.project.filename)}
      <ProjectUpdateRow {profile} project={row.project} target={row.target} />
    {/each}
  </ul>

  <footer>
    <button use:clickSound class="button secondary" type="button" onclick={() => modal.dismiss()}>Cancel</button>
    <button use:clickSound class="button primary" type="button" onclick={updateAll}>
      {rows.length === 1 ? "Update" : `Update all (${rows.length})`}
    </button>
  </footer>
</div>

<style lang="scss">
.updates-dialog {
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

ul {
  display: grid;
  flex: 1 1 auto;
  grid-template-columns: auto minmax(7rem, 1fr) fit-content(10rem) auto fit-content(13rem) auto;
  column-gap: $space-3;
  align-content: start;
  min-height: 0;
  padding: $space-3 $space-5;
  overflow-y: auto;
  list-style: none;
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

  &:hover {
    background: $color-hover;
  }

  &:focus-visible {
    outline: 2px solid $color-focus;
    outline-offset: 2px;
  }

  &.primary {
    background: $color-accent;
    border-color: $color-accent;

    &:hover {
      background: $color-accent-hover;
    }
  }
}
</style>
