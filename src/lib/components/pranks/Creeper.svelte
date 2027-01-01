<!-- @component
Creeper - Walks in now and then during April Fools, and blows a hole in the window unless it is clicked in time

Clicks on buttons and other controls always reach them, also when the creeper stands in front.
-->
<script lang="ts">
import { app } from "#lib";
import { Bits, dot, random, sprite, stamp } from "#lib/events/effects/pixels.js";
import { pranks } from "#lib/events/pranks.svelte.js";

/** Size of one drawn pixel on the screen. */
const PIXEL = 3;
const FRAME_MS = 1000 / 30;

const FIRST_VISIT_MS = [60_000, 120_000] as const;
const NEXT_VISIT_MS = [300_000, 600_000] as const;
const RETRY_MS = 31_000;

const WALK_SPEED = 20;
const FLEE_SPEED = 75;
const FUSE_SECONDS = 1.6;
const BLOCK = 6;
/** When the blocks start to fly back, and how long that takes. */
const REPAIR_AFTER = 1.5;
const REPAIR_SECONDS = 0.7;

const HEAD_AND_BODY = [
  "GgGGgGGG",
  "gGGGGgGG",
  "GDDGGDDG",
  "GDDGGDDG",
  "GGGDDGGG",
  "gGDDDDGG",
  "GGDDDDgG",
  "GGDGGDGG",
  "  GgGG  ",
  "  GGGg  ",
  "  gGGG  ",
  "  GGgG  ",
  "  GGGG  ",
  "  GgGG  ",
  "  GGGg  ",
  "  gGGG  ",
];
const PALETTE = { G: "#4fae45", g: "#7ed071", D: "#10240f" };
const WHITE = { G: "#ffffff", g: "#ffffff", D: "#9fb59c" };
const STEPS = [
  ["GGGgGGgG", "GgGGGGGG", "GGG  GGG", "DGD  DGD"],
  ["GGGgGGgG", "GgGGGGGG", "GGG  DGD", "DGD     "],
  ["GGGgGGgG", "GgGGGGGG", "DGD  GGG", "     DGD"],
];

type Visit = { update(seconds: number): boolean; draw(context: CanvasRenderingContext2D): void; click(x: number, y: number): boolean };

let canvas = $state<HTMLCanvasElement>();
let isVisiting = $state(false);
let hasVisited = false;

const isAnimated = $derived(app.customizationService.animateEvents);

/** `update` returns false when the visit is over. */
function createVisit(width: number, height: number): Visit {
  const frames = STEPS.map((feet) => sprite([...HEAD_AND_BODY, ...feet], PALETTE));
  const flash = sprite([...HEAD_AND_BODY, ...STEPS[0]], WHITE);
  const fromLeft = Math.random() < 0.5;
  const target = width * random(0.25, 0.75);
  const top = height - frames[0].height - 1;
  const bits = new Bits(60);
  const blocks: { x: number; y: number; vx: number; vy: number; color: string }[] = [];

  let state: "walk" | "fuse" | "flee" | "exploded" = "walk";
  let x = fromLeft ? -10 : width + 2;
  let age = 0;

  const explode = () => {
    state = "exploded";
    age = 0;

    const centerX = x + 4;
    const centerY = top + 10;
    bits.burst(centerX, centerY, 130, 110, 1.1, ["#ffffff", "#ffd75e", "#ff8a3d", "#9a9a9a", "#555555"]);

    for (let row = -3; row <= 3; row++) {
      for (let column = -4; column <= 4; column++) {
        if (Math.hypot(column, row) > random(2.6, 4)) continue;

        blocks.push({
          x: Math.round(centerX + (column - 0.5) * BLOCK),
          y: Math.round(centerY + (row - 0.5) * BLOCK),
          vx: column * random(8, 18),
          vy: random(-120, -45),
          color: row <= -2 ? "#5fa548" : row > 1 ? "#7d7d7d" : Math.random() < 0.5 ? "#8a6040" : "#775237",
        });
      }
    }

    app.customizationService.playSound("explosion", { optional: true });
    document.querySelector(".app-layout")?.animate(
      [0, 7, -8, 6, -5, 3, -2, 0].map((offset, index) => ({ transform: `translate(${offset}px, ${index % 2 ? -offset / 2 : offset / 2}px)` })),
      { duration: 500 },
    );
    pranks.achieve("exploded");
  };

  return {
    update(seconds) {
      age += seconds;
      bits.update(seconds);

      if (state === "walk") {
        x += (fromLeft ? 1 : -1) * WALK_SPEED * seconds;

        if (fromLeft ? x >= target : x <= target) {
          state = "fuse";
          age = 0;
          app.customizationService.playSound("hiss", { optional: true });
        }
      } else if (state === "fuse") {
        if (age >= FUSE_SECONDS) explode();
      } else if (state === "flee") {
        x += (fromLeft ? -1 : 1) * FLEE_SPEED * seconds;
        return x > -12 && x < width + 4;
      }

      return state !== "exploded" || age < REPAIR_AFTER + REPAIR_SECONDS + 0.1;
    },

    draw(context) {
      context.clearRect(0, 0, width, height);

      if (state === "exploded") {
        const back = Math.min(1, Math.max(0, (age - REPAIR_AFTER) / REPAIR_SECONDS));
        const flown = Math.min(age, REPAIR_AFTER);

        if (back < 1) for (const block of blocks) dot(context, block.x, block.y, "#050505", BLOCK);

        for (const block of blocks) {
          const away = (1 - back) ** 2;
          // They stay on the floor until they fly back.
          const offsetY = Math.min(height - BLOCK - block.y, block.vy * flown + 130 * flown * flown);
          const blockX = block.x + block.vx * flown * away;
          const blockY = block.y + offsetY * away;
          dot(context, blockX, blockY, "#1b1b1b", BLOCK);
          dot(context, blockX, blockY, block.color, BLOCK - 1);
        }

        bits.draw(context);
        return;
      }

      const step = state === "fuse" ? 0 : 1 + (Math.floor(age * (state === "flee" ? 14 : 5)) % 2);
      const isFlashing = state === "fuse" && Math.floor(age * 7) % 2 === 1;
      const tremble = state === "fuse" ? random(-0.6, 0.6) : 0;
      stamp(context, isFlashing ? flash : frames[step], x + tremble, top - (step === 1 ? 1 : 0));
    },

    click(clickX, clickY) {
      if ((state !== "walk" && state !== "fuse") || Math.abs(clickX - x - 4) > 8 || clickY < top - 4) return false;

      state = "flee";
      age = 0;
      pranks.achieve("defused");
      return true;
    },
  };
}

// Decides when the creeper comes.
$effect(() => {
  if (!isAnimated || isVisiting) return;

  let timer: ReturnType<typeof setTimeout>;
  const visit = () => {
    if (pranks.isGoodMoment) isVisiting = true;
    else timer = setTimeout(visit, RETRY_MS);
  };

  const [soonest, latest] = hasVisited ? NEXT_VISIT_MS : FIRST_VISIT_MS;
  timer = setTimeout(visit, random(soonest, latest));
  return () => clearTimeout(timer);
});

$effect(() => {
  const element = canvas;
  const context = element?.getContext("2d");
  if (!element || !context) return;

  hasVisited = true;
  element.width = Math.ceil(element.clientWidth / PIXEL);
  element.height = Math.ceil(element.clientHeight / PIXEL);

  const visit = createVisit(element.width, element.height);
  const leave = () => (isVisiting = false);
  let last = performance.now();
  let swallowClick = false;
  let frame = 0;

  const draw = (time: number) => {
    frame = requestAnimationFrame(draw);

    const passed = time - last;
    if (passed < FRAME_MS - 2) return;
    last = time;

    if (visit.update(Math.min(passed, 100) / 1000)) visit.draw(context);
    else leave();
  };

  const press = (event: PointerEvent) => {
    const bounds = element.getBoundingClientRect();
    const isHit = visit.click((event.clientX - bounds.left) / PIXEL, (event.clientY - bounds.top) / PIXEL);
    swallowClick = isHit && !(event.target as Element).closest("button, a, input, select, textarea, label");
  };

  // Otherwise a click on the creeper would also open the profile behind it.
  const click = (event: MouseEvent) => {
    if (!swallowClick) return;
    swallowClick = false;
    event.preventDefault();
    event.stopPropagation();
  };

  frame = requestAnimationFrame(draw);
  window.addEventListener("pointerdown", press, true);
  window.addEventListener("click", click, true);
  window.addEventListener("blur", leave);

  return () => {
    cancelAnimationFrame(frame);
    window.removeEventListener("pointerdown", press, true);
    window.removeEventListener("click", click, true);
    window.removeEventListener("blur", leave);
  };
});
</script>

{#if isVisiting}
  <canvas bind:this={canvas} aria-hidden="true"></canvas>
{/if}

<style lang="scss">
canvas {
  position: fixed;
  top: 2rem;
  left: 0;
  z-index: 900;
  width: 100vw;
  height: calc(100vh - 2rem);
  image-rendering: pixelated;
  pointer-events: none;
}
</style>
