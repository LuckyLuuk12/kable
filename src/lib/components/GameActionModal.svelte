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
  gap: 1rem;
  box-sizing: border-box;
  width: min(92vw, 30rem);
  padding: 1.25rem;

  color: $color-text;
  background: $color-surface-1;
  border-radius: $radius-md;
  box-shadow: 0 0.5rem 2rem rgba(0, 0, 0, 0.3);

  .modal-header {
    padding-bottom: 0.9rem;
    border-bottom: 1px solid color-mix(in srgb, $color-text-muted 22%, transparent);

    h2 {
      margin: 0;
      font-size: 1.2rem;
      font-weight: 650;
    }
  }

  .message {
    margin: 0;
    color: $color-text-muted;
    line-height: 1.45;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 0.5rem;
  }

  .btn {
    padding: 0.55rem 1rem;
    border: 1px solid color-mix(in srgb, $color-text-muted 30%, transparent);
    border-radius: $radius-md;
    background: color-mix(in srgb, $color-text-muted 10%, transparent);
    color: $color-text;
    font: inherit;
    cursor: pointer;
    transition:
      background 120ms ease,
      border-color 120ms ease,
      transform 120ms ease;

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
