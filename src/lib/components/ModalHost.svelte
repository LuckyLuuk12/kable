<script lang="ts">
import { app } from "#lib";

import type { ModalInstance } from "#lib/utils/modal.js";

import ModalContent from "./ModalContent.svelte";

function dismissFromBackdrop(instance: ModalInstance): void {
  if (!instance.isPersistent) app.dismiss(instance.id);
}
</script>

<div
  role="dialog"
  tabindex="-1"
  class="modal-root"
  onkeydown={(e) => {
    if (e.key === "Escape") {
      e.preventDefault();
      app.dismissTop();
    }
  }}
>
  {#each app.stack as instance, index (instance.id)}
    <div
      class="modal-backdrop"
      style:z-index={5000 + index * 2}
      onclick={() => dismissFromBackdrop(instance)}
      onkeydown={(e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          dismissFromBackdrop(instance);
        }
      }}
      role="button"
      tabindex="0"
    ></div>

    <div class="modal-container" style:z-index={5001 + index * 2}>
      <ModalContent {instance} />
    </div>
  {/each}
</div>

<style lang="scss">
.modal-root {
  position: fixed;
  inset: 0;
  z-index: 2147483647;
  isolation: isolate;
  pointer-events: none;
}

.modal-backdrop {
  position: fixed;
  inset: 0;
  background: $color-overlay;
  pointer-events: auto;
}

.modal-container {
  position: fixed;
  inset: 0;

  display: flex;
  align-items: center;
  justify-content: center;

  pointer-events: none;
}

.modal-container > :global(*) {
  pointer-events: auto;
}
</style>
