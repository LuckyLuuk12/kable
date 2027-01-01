<!-- @component
LoadingText - What Kable is busy with, taking turns with nonsense during April Fools

The real text is always in the tooltip.
-->
<script lang="ts">
import { LOADING_STEPS, pranks } from "#lib/events/pranks.svelte.js";
import { pick } from "#lib/events/effects/pixels.js";

let { text }: { text: string } = $props();

const TURN_MS = 2500;

let joke = $state<string | null>(null);

$effect(() => {
  if (!pranks.isOn) {
    joke = null;
    return;
  }

  let isJoking = true;
  joke = pick(LOADING_STEPS);

  const timer = setInterval(() => {
    isJoking = !isJoking;
    joke = isJoking ? pick(LOADING_STEPS) : null;
  }, TURN_MS);

  return () => clearInterval(timer);
});
</script>

<span title={joke ? text : undefined}>{joke ?? text}</span>
