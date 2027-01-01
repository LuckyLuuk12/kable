<!-- @component
PremiumOffer - An offer nobody can accept, shown once per session during April Fools
-->
<script lang="ts">
import { app, clickSound } from "#lib";
import { pranks } from "#lib/events/pranks.svelte.js";

const OFFER_AFTER_MS = 240_000;
const RETRY_MS = 31_000;
const TRIAL_MS = 3000;
const THANKS_MS = 6000;

let stage = $state<"waiting" | "offer" | "thanks" | "done">("waiting");
let isDark = $state(false);

const isAnimated = $derived(app.customizationService.animateEvents);

$effect(() => {
  let timer: ReturnType<typeof setTimeout>;

  const offer = () => {
    if (pranks.isGoodMoment) stage = "offer";
    else timer = setTimeout(offer, RETRY_MS);
  };

  timer = setTimeout(offer, OFFER_AFTER_MS);
  return () => clearTimeout(timer);
});

$effect(() => {
  if (stage !== "thanks") return;

  isDark = true;
  const light = setTimeout(() => (isDark = false), TRIAL_MS);
  const done = setTimeout(() => (stage = "done"), THANKS_MS);

  return () => {
    clearTimeout(light);
    clearTimeout(done);
  };
});

function decline() {
  stage = "thanks";
  pranks.achieve("premium");
}
</script>

<div class="darkness" class:dark={isDark} class:animated={isAnimated} aria-hidden="true"></div>

{#if stage === "offer" || stage === "thanks"}
  <aside class="offer" aria-live="polite">
    {#if stage === "offer"}
      <h3>💎 Kable Premium™</h3>
      <p class="price">0 emeralds <span>/ month</span></p>
      <ul>
        <li>Darker dark mode</li>
        <li>Up to 0% more FPS</li>
        <li>A sense of pride and accomplishment</li>
      </ul>
      <button use:clickSound onclick={decline}>No thanks</button>
    {:else}
      <h3>Excellent choice.</h3>
      <p>Enjoy this free 3-second trial of Darker Dark Mode.</p>
    {/if}
  </aside>
{/if}

<style lang="scss">
.darkness {
  position: fixed;
  inset: 0;
  z-index: 890;
  background: #000;
  opacity: 0;
  pointer-events: none;

  &.animated {
    transition: opacity 0.5s ease;
  }

  &.dark {
    opacity: 0.55;
  }
}

.offer {
  position: fixed;
  bottom: 1rem;
  left: 4.5rem;
  z-index: 895;
  width: 16rem;
  padding: 1rem;
  border: 1px solid #d9a92b;
  border-radius: $radius-md;
  background: $color-surface-2;
  color: $color-text;
  box-shadow: 0 0.5rem 1.5rem rgba(0, 0, 0, 0.35);
  font-size: 0.85rem;

  h3 {
    margin: 0 0 0.25rem;
    color: #f2c14a;
    font-size: 1rem;
  }

  p {
    margin: 0;
  }

  .price {
    font-size: 1.15rem;
    font-weight: 700;

    span {
      color: $color-text-muted;
      font-size: 0.8rem;
      font-weight: 400;
    }
  }

  ul {
    margin: 0.5rem 0 0.75rem;
    padding-left: 1.1rem;
    color: $color-text-muted;
  }

  button {
    width: 100%;
    padding: 0.45rem;
    border: 1px solid $color-border;
    border-radius: $radius-sm;
    background: $color-surface-3;
    color: $color-text;
    font: inherit;
    cursor: pointer;

    &:hover {
      border-color: #d9a92b;
    }
  }
}
</style>
