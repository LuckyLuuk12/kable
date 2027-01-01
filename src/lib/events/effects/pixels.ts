/** An animated background. It is drawn on a small canvas whose pixels are shown enlarged, like pixel art. */
export interface Effect {
  /** Moves everything forward by `seconds`. */
  update(seconds: number): void;
  draw(context: CanvasRenderingContext2D): void;
  /** Reacts to a click on the background. */
  click?(x: number, y: number): void;
}

export type EffectFactory = (width: number, height: number) => Effect;

/** Colors by the character that stands for them in a sprite. Other characters are transparent. */
export type Palette = Record<string, string>;

export const TAU = Math.PI * 2;

export function random(min: number, max: number): number {
  return min + Math.random() * (max - min);
}

export function pick<T>(items: readonly T[]): T {
  return items[Math.floor(Math.random() * items.length)];
}

/** Repeatable "random" numbers from 0 to 1, for scenery that must look the same after resizing. */
export function seeded(seed: number): () => number {
  let state = seed;

  return () => {
    state = (state * 16807) % 2147483647;
    return state / 2147483647;
  };
}

/** Draws on a separate canvas once, so that scenery costs a single copy per frame. */
export function paint(width: number, height: number, draw: (context: CanvasRenderingContext2D) => void): HTMLCanvasElement {
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.ceil(width));
  canvas.height = Math.max(1, Math.ceil(height));

  const context = canvas.getContext("2d");
  if (context) draw(context);

  return canvas;
}

export function dot(context: CanvasRenderingContext2D, x: number, y: number, color: string, size = 1): void {
  context.fillStyle = color;
  context.fillRect(Math.round(x), Math.round(y), size, size);
}

/** Turns rows of characters into an image. */
export function sprite(rows: readonly string[], palette: Palette): HTMLCanvasElement {
  return paint(Math.max(...rows.map((row) => row.length)), rows.length, (context) => {
    rows.forEach((row, y) =>
      [...row].forEach((character, x) => {
        if (palette[character]) dot(context, x, y, palette[character]);
      }),
    );
  });
}

/** Draws an image on whole pixels, mirrored when `flipped`. */
export function stamp(context: CanvasRenderingContext2D, image: HTMLCanvasElement, x: number, y: number, flipped = false): void {
  if (!flipped) {
    context.drawImage(image, Math.round(x), Math.round(y));
    return;
  }

  context.save();
  context.translate(Math.round(x) + image.width, Math.round(y));
  context.scale(-1, 1);
  context.drawImage(image, 0, 0);
  context.restore();
}

/** Fills the background with bands of color, from top to bottom, that blend with a checkered edge. */
export function sky(context: CanvasRenderingContext2D, width: number, height: number, colors: readonly string[]): void {
  const band = height / colors.length;

  colors.forEach((color, index) => {
    const top = Math.round(index * band);
    context.fillStyle = color;
    context.fillRect(0, top, width, Math.ceil(band) + 1);

    if (index === 0) return;

    for (let row = 1; row <= 3; row++) {
      for (let x = row % 2; x < width; x += row === 1 ? 2 : row * 2) context.fillRect(x, top - row, 1, 1);
    }
  });
}

export function stars(context: CanvasRenderingContext2D, width: number, height: number, count: number, colors: readonly string[], seed = 7): void {
  const next = seeded(seed);

  for (let index = 0; index < count; index++) {
    dot(context, next() * width, next() * height, colors[Math.floor(next() * colors.length)]);
  }
}

export function disc(context: CanvasRenderingContext2D, centerX: number, centerY: number, radius: number, color: string): void {
  context.fillStyle = color;

  for (let y = -radius; y <= radius; y++) {
    const half = Math.round(Math.sqrt(radius * radius - y * y));
    context.fillRect(Math.round(centerX) - half, Math.round(centerY) + y, half * 2, 1);
  }
}

/** Fills everything below a height per column, with a differently colored edge. */
export function hill(context: CanvasRenderingContext2D, width: number, height: number, top: (x: number) => number, color: string, edge: string): void {
  for (let x = 0; x < width; x++) {
    const y = Math.round(top(x));
    context.fillStyle = color;
    context.fillRect(x, y, 1, height - y);
    context.fillStyle = edge;
    context.fillRect(x, y, 1, 2);
  }
}

/** Small bits that fly away and fade. */
export class Bits {
  private bits: { x: number; y: number; vx: number; vy: number; age: number; life: number; color: string }[] = [];

  constructor(
    private gravity: number,
    private limit = 400,
  ) {}

  burst(x: number, y: number, count: number, speed: number, life: number, colors: readonly string[]): void {
    for (let index = 0; index < count && this.bits.length < this.limit; index++) {
      const angle = random(0, TAU);
      const velocity = random(speed * 0.3, speed);

      this.bits.push({ x, y, vx: Math.cos(angle) * velocity, vy: Math.sin(angle) * velocity, age: 0, life: random(life * 0.6, life), color: pick(colors) });
    }
  }

  update(seconds: number): void {
    for (const bit of this.bits) {
      bit.age += seconds;
      bit.vx *= 1 - 1.5 * seconds;
      bit.vy += (this.gravity - bit.vy * 1.5) * seconds;
      bit.x += bit.vx * seconds;
      bit.y += bit.vy * seconds;
    }

    this.bits = this.bits.filter((bit) => bit.age < bit.life);
  }

  draw(context: CanvasRenderingContext2D): void {
    for (const bit of this.bits) {
      context.globalAlpha = Math.min(1, 2 * (1 - bit.age / bit.life));
      dot(context, bit.x, bit.y, bit.color);
    }

    context.globalAlpha = 1;
  }
}
