<!-- @component
EventBackground - Animated pixel-art background of the current event

Fills its positioned parent, behind the page. It stands still when Kable is not in focus,
so that it never takes performance from a running game, and when event animations are turned off.
-->
<script lang="ts">
import { app } from "#lib";
import { EFFECTS } from "#lib/events/effects/index.js";
import type { Effect } from "#lib/events/effects/pixels.js";
import type { EventId } from "#lib/events/calendar.js";

let { event }: { event: EventId } = $props();

/** Size of one drawn pixel on the screen. */
const PIXEL = 3;
const FRAME_MS = 1000 / 30;

let canvas = $state<HTMLCanvasElement>();

$effect(() => {
  const context = canvas?.getContext("2d");
  const create = EFFECTS[event];
  if (!canvas || !context || !create) return;

  const element = canvas;
  const isAnimated = app.customizationService.animateEvents;
  let effect: Effect | undefined;
  let frame = 0;
  let last = 0;

  const draw = (time: number) => {
    frame = requestAnimationFrame(draw);

    const passed = time - last;
    if (passed < FRAME_MS - 2) return;
    last = time;

    // A long pause must not make everything jump.
    effect?.update(Math.min(passed, 100) / 1000);
    effect?.draw(context);
  };

  const start = () => {
    cancelAnimationFrame(frame);
    if (document.hidden || !document.hasFocus() || !isAnimated) return;

    last = performance.now();
    frame = requestAnimationFrame(draw);
  };

  const stop = () => cancelAnimationFrame(frame);

  const resize = () => {
    const width = Math.ceil(element.clientWidth / PIXEL);
    const height = Math.ceil(element.clientHeight / PIXEL);
    if (width === 0 || height === 0 || (effect && element.width === width && element.height === height)) return;

    element.width = width;
    element.height = height;
    effect = create(width, height);

    // Start in the middle of the action. This is also the picture that is shown while nothing moves.
    for (let step = 0; step < 75; step++) effect.update(1 / 30);
    effect.draw(context);
  };

  const click = (pointer: PointerEvent) => {
    // Buttons, text fields and cards are not the background.
    const content = element.parentElement;
    const target = pointer.target as Element;
    const control = target.closest("button, a, input, select, textarea, label, [role], [tabindex]");
    if (!content?.contains(target) || (control && content.contains(control))) return;

    const bounds = element.getBoundingClientRect();
    effect?.click?.((pointer.clientX - bounds.left) / PIXEL, (pointer.clientY - bounds.top) / PIXEL);
  };

  const observer = new ResizeObserver(resize);
  observer.observe(element);
  resize();
  start();

  window.addEventListener("focus", start);
  window.addEventListener("blur", stop);
  window.addEventListener("pointerdown", click);
  document.addEventListener("visibilitychange", start);

  return () => {
    stop();
    observer.disconnect();
    window.removeEventListener("focus", start);
    window.removeEventListener("blur", stop);
    window.removeEventListener("pointerdown", click);
    document.removeEventListener("visibilitychange", start);
  };
});
</script>

<canvas bind:this={canvas} aria-hidden="true"></canvas>

<style lang="scss">
canvas {
  position: absolute;
  inset: 0;
  z-index: -1;
  width: 100%;
  height: 100%;
  image-rendering: pixelated;
  pointer-events: none;
}
</style>
