import { type EffectFactory, TAU, dot, paint, pick, random, seeded, sky, stars } from "./pixels";

type Rocket = { x: number; y: number; vx: number; vy: number; fuse: number; colors: string[] };

type Spark = { x: number; y: number; vx: number; vy: number; drag: number; gravity: number; age: number; life: number; color: string; twinkle: boolean; trail: number };

type Flash = { x: number; y: number; age: number; color: string };

const COLORS = [
  ["#ffe9a8", "#f5c451", "#ff9d3b"],
  ["#d9fff8", "#53d6c5", "#2f9fb8"],
  ["#dfe7ff", "#7e9fff", "#5564ff"],
  ["#fbe3ff", "#e9a8ff", "#c05cff"],
  ["#ffe0e4", "#ff7c8f", "#ff3f5e"],
  ["#e6ffd9", "#8df07a", "#38c46a"],
];

const CREEPER = ["XX....XX", "XX....XX", "...XX...", "..XXXX..", "..XXXX..", "..X..X.."];

const DIGITS: Record<string, string[]> = {
  "0": ["XXX", "X.X", "X.X", "X.X", "XXX"],
  "1": [".X.", "XX.", ".X.", ".X.", "XXX"],
  "2": ["XXX", "..X", "XXX", "X..", "XXX"],
  "3": ["XXX", "..X", ".XX", "..X", "XXX"],
  "4": ["X.X", "X.X", "XXX", "..X", "..X"],
  "5": ["XXX", "X..", "XXX", "..X", "XXX"],
  "6": ["XXX", "X..", "XXX", "X.X", "XXX"],
  "7": ["XXX", "..X", ".X.", ".X.", ".X."],
  "8": ["XXX", "X.X", "XXX", "X.X", "XXX"],
  "9": ["XXX", "X.X", "XXX", "..X", "XXX"],
};

const MAX_SPARKS = 1400;

/** The year that is being celebrated: the next one while it is still December. */
function yearRows(): string[] {
  const now = new Date();
  const digits = [...String(now.getFullYear() + (now.getMonth() === 11 ? 1 : 0))].map((digit) => DIGITS[digit]);

  return digits[0].map((_, row) => digits.map((digit) => digit[row]).join("."));
}

/** New year: fireworks above a city. A click on the background launches a rocket to that place. */
export const fireworks: EffectFactory = (width, height) => {
  const ground = Math.round(height * 0.13);
  const windows: { x: number; y: number; color: string }[] = [];

  const scenery = paint(width, height, (context) => {
    sky(context, width, height, ["#050817", "#080d1f", "#0b1329", "#101a35", "#172242", "#22294e"]);
    stars(context, width, height * 0.7, (width * height) / 900, ["#7e8da8", "#b6c2d8", "#f7f8ff", "#465675"]);

    for (const [scale, color, lights, seed] of [
      [1.7, "#111a33", 0.12, 11],
      [1, "#0a1023", 0.3, 23],
    ] as const) {
      const next = seeded(seed);

      for (let x = -4; x < width;) {
        const wide = 10 + Math.floor(next() * 18);
        const tall = Math.round(ground * scale * (0.45 + next() * 0.6));
        const top = height - tall;
        context.fillStyle = color;
        context.fillRect(x, top, wide, tall);

        if (next() > 0.6) context.fillRect(x + (wide >> 1), top - 6, 1, 6);
        if (next() > 0.6) context.fillRect(x + 2, top - 2, wide - 4, 2);

        for (let row = top + 3; row < height - 2; row += 4) {
          for (let column = x + 2; column < x + wide - 2; column += 3) {
            const light = next();
            if (light > lights) continue;

            const window = { x: column, y: row, color: light < lights / 3 ? "#7e9fff" : "#f5c451" };
            context.globalAlpha = scale > 1 ? 0.35 : 0.75;
            dot(context, window.x, window.y, window.color);
            context.globalAlpha = 1;
            if (scale === 1) windows.push(window);
          }
        }

        x += wide + (next() > 0.7 ? 3 : 0);
      }
    }
  });

  let rockets: Rocket[] = [];
  let sparks: Spark[] = [];
  let flashes: Flash[] = [];
  let nextLaunch = 0.3;
  let nextYear = 4;
  let clock = 0;

  const launch = (targetX: number, targetY: number) => {
    const fuse = random(0.9, 1.3);
    const startX = targetX + random(-25, 25);
    const startY = height - ground * 0.6;
    const gravity = 45;

    rockets.push({
      x: startX,
      y: startY,
      vx: (targetX - startX) / fuse,
      vy: (targetY - startY) / fuse - (gravity * fuse) / 2,
      fuse,
      colors: pick(COLORS),
    });
  };

  const spark = (x: number, y: number, vx: number, vy: number, color: string, options: Partial<Spark> = {}) => {
    if (sparks.length < MAX_SPARKS) {
      sparks.push({ x, y, vx, vy, drag: 1.4, gravity: 14, age: 0, life: random(1.1, 1.7), color, twinkle: false, trail: 0.06, ...options });
    }
  };

  /** Blows up into a picture made of sparks, which hang still for a moment. */
  const picture = (x: number, y: number, rows: string[], scale: number, colors: string[]) => {
    const middleX = (rows[0].length - 1) / 2;
    const middleY = (rows.length - 1) / 2;

    rows.forEach((row, rowIndex) =>
      [...row].forEach((character, column) => {
        if (character !== "X") return;

        for (const half of [0, 0.5]) {
          const drag = 2.6;
          const speedX = (column + half - middleX) * scale * drag;
          const speedY = (rowIndex + half - middleY) * scale * drag;
          spark(x, y, speedX, speedY, pick(colors), { drag, gravity: 5, life: random(2, 2.6), trail: 0.02 });
        }
      }),
    );
  };

  const explode = ({ x, y, colors }: Rocket) => {
    flashes.push({ x, y, age: 0, color: colors[1] });

    const size = random(0.75, 1.25) * Math.min(1.3, Math.max(0.7, height / 260));
    const kind = Math.random();

    if (nextYear <= 0) {
      nextYear = random(16, 24);
      picture(x, y, yearRows(), 4.5, ["#ffe9a8", "#f5c451"]);
    } else if (kind < 0.08) {
      picture(x, y, CREEPER, 5, ["#8df07a", "#38c46a"]);
    } else if (kind < 0.25) {
      // Ring
      const tilt = random(0.35, 1);
      for (let index = 0; index < 54; index++) {
        const angle = (index / 54) * TAU;
        spark(x, y, Math.cos(angle) * 75 * size, Math.sin(angle) * 75 * size * tilt, colors[index % 2], { trail: 0.04 });
        if (index % 3 === 0) spark(x, y, Math.cos(angle) * 28 * size, Math.sin(angle) * 28 * size, "#ffffff");
      }
    } else if (kind < 0.45) {
      // Willow: long golden trails that hang down
      for (let index = 0; index < 70; index++) {
        const angle = random(0, TAU);
        const speed = random(20, 75) * size;
        spark(x, y, Math.cos(angle) * speed, Math.sin(angle) * speed - 12, pick(COLORS[0]), { gravity: 26, life: random(2, 2.9), trail: 0.16 });
      }
    } else {
      // Ball, often with a second color and a crackling end
      const second = pick(COLORS);
      const twinkle = Math.random() < 0.5;
      for (let index = 0; index < 110; index++) {
        const angle = random(0, TAU);
        const inner = index % 3 === 0;
        const speed = (inner ? random(10, 45) : random(72, 88)) * size;
        spark(x, y, Math.cos(angle) * speed, Math.sin(angle) * speed, pick(inner ? second : colors), { twinkle });
      }
    }
  };

  return {
    update(seconds) {
      clock += seconds;
      nextLaunch -= seconds;
      nextYear -= seconds;

      if (nextLaunch <= 0) {
        nextLaunch = random(0.5, 1.6);
        const volley = Math.random() < 0.15 ? 4 : 1;
        for (let index = 0; index < volley; index++) launch(random(width * 0.08, width * 0.92), random(height * 0.12, height * 0.5));
      }

      for (const rocket of rockets) {
        rocket.fuse -= seconds;
        rocket.vy += 45 * seconds;
        rocket.x += rocket.vx * seconds;
        rocket.y += rocket.vy * seconds;
        spark(rocket.x, rocket.y, random(-4, 4), random(8, 20), "#ffb45c", { life: random(0.2, 0.5), trail: 0 });
      }

      for (const rocket of rockets) if (rocket.fuse <= 0) explode(rocket);
      rockets = rockets.filter((rocket) => rocket.fuse > 0);

      for (const item of sparks) {
        const slow = Math.exp(-item.drag * seconds);
        item.age += seconds;
        item.vx *= slow;
        item.vy = item.vy * slow + item.gravity * seconds;
        item.x += item.vx * seconds;
        item.y += item.vy * seconds;
      }

      sparks = sparks.filter((item) => item.age < item.life);
      for (const flash of flashes) flash.age += seconds;
      flashes = flashes.filter((flash) => flash.age < 0.5);
    },

    draw(context) {
      context.drawImage(scenery, 0, 0);
      context.globalCompositeOperation = "lighter";

      // Each explosion lights up the sky around it.
      for (const flash of flashes) {
        const radius = height * 0.45;
        const glow = context.createRadialGradient(flash.x, flash.y, 0, flash.x, flash.y, radius);
        glow.addColorStop(0, flash.color);
        glow.addColorStop(1, "transparent");
        context.globalAlpha = 0.24 * (1 - flash.age / 0.5);
        context.fillStyle = glow;
        context.fillRect(flash.x - radius, flash.y - radius, radius * 2, radius * 2);
      }

      for (const item of sparks) {
        const left = 1 - item.age / item.life;
        if (item.twinkle && left < 0.5 && Math.random() < 0.5) continue;

        const fade = Math.min(1, left * 2.5);

        for (let step = 3; step > 0 && item.trail > 0; step--) {
          context.globalAlpha = (fade * 0.6) / step;
          dot(context, item.x - item.vx * item.trail * step, item.y - item.vy * item.trail * step, item.color);
        }

        context.globalAlpha = fade;
        // Bright and big right after the explosion, then a fading ember
        dot(context, item.x, item.y, item.age < 0.15 ? "#ffffff" : item.color, left > 0.55 && item.trail > 0 ? 2 : 1);
      }

      context.globalAlpha = 1;
      for (const rocket of rockets) dot(context, rocket.x, rocket.y, "#fff3d0", 2);
      context.globalCompositeOperation = "source-over";

      // A few windows go dark and light up again.
      windows.forEach((window, index) => {
        if (Math.sin(clock * 0.25 + index * 12.9) > 0.8) dot(context, window.x, window.y, "#0a1023");
      });
    },

    click(x, y) {
      if (rockets.length < 12) launch(x, Math.min(y, height - ground));
    },
  };
};
