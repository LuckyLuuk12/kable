<!-- @component
AppTitle - The launcher's name in the title bar, which breaks down during April Fools
-->
<script lang="ts">
import { app } from "#lib";
import { pick } from "#lib/events/effects/pixels.js";
import { SPLASHES } from "#lib/events/pranks.svelte.js";

const BROKEN_NAMES = ["Cursle", "Bugle", "Crashle", "Glitchle", "Lagle"];
const NOISE = "#%&@$?!<>/\\|=+*";
const NEXT_NAME_MS = 20_000;
const GLITCH_MS = 700;

const isAnimated = $derived(app.customizationService.animateEvents);
const isBroken = $derived(app.customizationService.isEvent("apfl"));

let name = $state("Kable");
let isGlitching = $state(false);
let splash = $state<string | null>(null);

$effect(() => {
  if (!isBroken) {
    name = "Kable";
    splash = null;
    return;
  }

  const animated = isAnimated;
  let current = "";
  let scramble: ReturnType<typeof setInterval> | undefined;
  let settle: ReturnType<typeof setTimeout> | undefined;

  const breakDown = () => {
    splash = pick(SPLASHES);

    const others = BROKEN_NAMES.filter((other) => other !== current);
    const next = pick(others);
    const finish = () => {
      clearInterval(scramble);
      current = next;
      name = next;
      isGlitching = false;
    };

    if (!animated) {
      finish();
      return;
    }

    isGlitching = true;
    scramble = setInterval(() => {
      name = [...next].map((letter) => (Math.random() < 0.4 ? pick([...NOISE]) : letter)).join("");
    }, 60);
    settle = setTimeout(finish, GLITCH_MS);
  };

  breakDown();
  const timer = setInterval(breakDown, NEXT_NAME_MS);

  return () => {
    clearInterval(timer);
    clearInterval(scramble);
    clearTimeout(settle);
    isGlitching = false;
  };
});
</script>

<span class="app-title" class:glitching={isGlitching}>{name} Launcher</span>
{#if splash}
  <span class="splash" class:bouncing={isAnimated}>{splash}</span>
{/if}

<style lang="scss">
.app-title {
  font-size: $font-lg;
  font-weight: 600;
  color: $color-text;
  letter-spacing: $font-tracking-wide;
  margin-left: $space-xs;
  white-space: nowrap;
}

.splash {
  color: #ffff55;
  font-size: $font-xs;
  font-weight: 700;
  text-shadow: 1px 1px 0 #3f3f15;
  white-space: nowrap;
  transform: rotate(-4deg);

  &.bouncing {
    animation: bounce 0.5s $motion-ease-in-out infinite alternate;
  }

  @media (max-width: 600px) {
    display: none;
  }
}

@keyframes bounce {
  to {
    transform: rotate(-4deg) scale(1.08);
  }
}

.glitching {
  animation: glitch 0.18s steps(2) infinite;
}

@keyframes glitch {
  0% {
    transform: translate(0, 0);
    text-shadow:
      2px 0 #ff3f5e,
      -2px 0 #53d6ff;
  }

  50% {
    transform: translate(-2px, 1px) skewX(-8deg);
    text-shadow:
      -3px 0 #ff3f5e,
      2px 1px #53d6ff;
  }

  100% {
    transform: translate(2px, -1px) skewX(6deg);
    text-shadow:
      3px 0 #ff3f5e,
      -3px -1px #53d6ff;
  }
}
</style>
