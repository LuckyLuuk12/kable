<!-- @component
GameActionModal - asks the user what to do after a game launch, close or crash.

Resolves with the chosen `OnGameAction`, or `undefined` when dismissed.

@example
```ts
const action = await app.show<OnGameAction | undefined>(GameActionModal, { title, message, choices });
```
-->
<script lang="ts">
import type { OnGameAction } from "#lib";
import { clickSound } from "#lib/actions/index.js";
import { MODAL_CONTEXT, type ModalContext } from "#lib/utils/modal.js";
import { getContext } from "svelte";

export type GameActionChoice = { label: string; action: OnGameAction };

const modal = getContext<ModalContext>(MODAL_CONTEXT);

let { title, message, choices }: { title: string; message: string; choices: GameActionChoice[] } = $props();
</script>

<div class="game-action-modal">
  <div class="modal-header">
    <h2>{title}</h2>
  </div>

  <p class="message">{message}</p>

  <div class="actions">
    {#each choices as choice, index (choice.label)}
      <button use:clickSound type="button" class="btn {index === 0 ? 'btn-primary' : 'btn-secondary'}" onclick={() => modal.resolve(choice.action)}>
        {choice.label}
      </button>
    {/each}
  </div>
</div>

<style lang="scss">
.game-action-modal {
  display: flex;
  flex-direction: column;
  gap: $space-lg;
  box-sizing: border-box;
  width: min(92vw, $layout-container-3);
  padding: $space-lg;

  color: $color-text;
  background: $color-surface-1;
  border-radius: $radius-md;
  box-shadow: $shadows-5;

  .modal-header {
    padding-bottom: $space-lg;
    border-bottom: 1px solid color-mix(in srgb, $color-text-muted 22%, transparent);

    h2 {
      margin: 0;
      font-size: $font-xl;
      font-weight: 650;
    }
  }

  .message {
    margin: 0;
    color: $color-text-muted;
    line-height: $font-line-normal;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: $space-sm;
  }

  .btn {
    padding: $space-sm $space-lg;
    border: 1px solid color-mix(in srgb, $color-text-muted 30%, transparent);
    border-radius: $radius-md;
    background: color-mix(in srgb, $color-text-muted 10%, transparent);
    color: $color-text;
    font: inherit;
    cursor: pointer;
    transition:
      background $motion-sm $motion-ease-in-out,
      border-color $motion-sm $motion-ease-in-out,
      transform $motion-sm $motion-ease-in-out;

    &:hover {
      background: color-mix(in srgb, $color-text-muted 18%, transparent);
    }

    &:active {
      transform: translateY(1px);
    }
  }

  .btn-primary {
    border-color: color-mix(in srgb, $color-success 70%, transparent);
    background: color-mix(in srgb, $color-success 85%, transparent);

    &:hover {
      background: $color-success;
    }
  }
}
</style>
