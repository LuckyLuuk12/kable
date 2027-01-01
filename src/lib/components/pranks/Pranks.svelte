<!-- @component
Pranks - Everything that appears by itself during April Fools
-->
<script lang="ts">
import { page } from "$app/state";
import { app } from "#lib";
import { pranks } from "#lib/events/pranks.svelte.js";
import { untrack } from "svelte";
import Creeper from "./Creeper.svelte";
import PremiumOffer from "./PremiumOffer.svelte";

const GRASS_AFTER_MS = 900_000;

const isAnimated = $derived(app.customizationService.animateEvents);

$effect(() => {
  const path = page.url.pathname;
  untrack(() => pranks.achievePage(path));
});

$effect(() => {
  if (app.launcherService.lastLaunch) untrack(() => pranks.achieve("launched"));
});

$effect(() => {
  const timer = setTimeout(() => pranks.achieve("grass"), GRASS_AFTER_MS);
  return () => clearTimeout(timer);
});
</script>

<Creeper />
<PremiumOffer />

{#if pranks.achievement}
  <div class="achievement" class:animated={isAnimated} role="status">
    <span class="icon" aria-hidden="true">{pranks.achievement.icon}</span>
    <div>
      <strong>Achievement get!</strong>
      <span>{pranks.achievement.text}</span>
    </div>
  </div>
{/if}

<style lang="scss">
.achievement {
  position: fixed;
  top: 2.5rem;
  left: 50%;
  z-index: 910;
  display: flex;
  align-items: center;
  gap: 0.75rem;
  min-width: 15rem;
  padding: 0.6rem 1rem;
  border: 3px solid #555;
  outline: 2px solid #111;
  border-radius: 4px;
  background: #212121;
  color: #fff;
  font-size: 0.9rem;
  pointer-events: none;
  transform: translateX(-50%);

  &.animated {
    animation: drop 0.35s ease-out;
  }

  .icon {
    font-size: 1.5rem;
  }

  div {
    display: flex;
    flex-direction: column;
  }

  strong {
    color: #ffff55;
  }
}

@keyframes drop {
  from {
    transform: translate(-50%, -6rem);
  }
}
</style>
