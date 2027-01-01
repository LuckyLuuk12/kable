import { Bits, type EffectFactory, disc, hill, paint, pick, random, seeded, sky, sprite, stamp, stars } from "./pixels";

const PASTELS = ["#ffb3c7", "#ffe08a", "#a5e8c8", "#a9cbff", "#d9b8ff"];

const BUNNY = [
  "..........w.w.",
  "..........wpwp",
  "..........wwww",
  ".........wwkww",
  "..wwwwwwwwwwwp",
  ".wwwwwwwwwwww.",
  "twwwwwwwwwww..",
  "twwwwwwwwwww..",
  ".wwwww..www...",
  ".wwww....ww...",
];
const BUNNY_JUMP = [
  "..........w.w.",
  "..........wpwp",
  "..........wwww",
  ".........wwkww",
  "..wwwwwwwwwwwp",
  "twwwwwwwwwwww.",
  "twwwwwwwwwwwww",
  ".wwwwwwwww..ww",
  "www...........",
  "ww............",
];

const EGG = ["..aaa..", ".aaaaa.", ".bbbbb.", "aacacaa", "aaaaaaa", "bbbbbbb", ".acaca.", "..aaa.."];

const FLOWER = [".p.", "pyp", ".p.", ".g.", ".g.", "gg."];

const WINGS = [
  ["a.a", "aba", "a.a"],
  [".a.", ".b.", ".a."],
];

/** Easter: blossom over spring hills, where a bunny hops past painted eggs. */
export const spring: EffectFactory = (width, height) => {
  const ground = (x: number) => height * 0.87 + Math.sin(x / 67) * 6 + Math.sin(x / 21 + 1) * 2;

  const scenery = paint(width, height, (context) => {
    sky(context, width, height, ["#141733", "#1e2146", "#2e2d58", "#4a3a68", "#6f4a70", "#96606f"]);
    stars(context, width, height * 0.35, (width * height) / 2400, ["#8f90c0", "#d7d5f5"]);

    context.globalAlpha = 0.15;
    disc(context, width * 0.22, height * 0.72, 34, "#ffd7a0");
    context.globalAlpha = 1;
    disc(context, width * 0.22, height * 0.72, 22, "#c98a78");

    hill(context, width, height, (x) => height * 0.74 + Math.sin(x / 83 + 1) * 12, "#33526a", "#466c7c");
    hill(context, width, height, (x) => height * 0.81 + Math.sin(x / 49 + 3) * 8, "#2d6257", "#3f7f68");
    hill(context, width, height, ground, "#255a3e", "#4c9a58");

    const next = seeded(17);
    const flowers = PASTELS.map((color) => sprite(FLOWER, { p: color, y: "#ffd24a", g: "#4c9a58" }));
    for (let x = 3; x < width; x += 5 + next() * 15) {
      stamp(context, flowers[Math.floor(next() * flowers.length)], x, ground(x + 1) - 5 + next() * (height * 0.09));
    }

    for (let x = 26; x < width; x += 45 + next() * 70) {
      const color = Math.floor(next() * PASTELS.length);
      const egg = sprite(EGG, { a: PASTELS[color], b: PASTELS[(color + 2) % PASTELS.length], c: "#ffffff" });
      stamp(context, egg, x, ground(x + 3) - 5 + next() * 8);
    }
  });

  const colors = { w: "#f4ece4", p: "#ffb3c7", k: "#3a2b2b", t: "#ffffff" };
  const bunny = [sprite(BUNNY, colors), sprite(BUNNY_JUMP, colors)];
  const wings = PASTELS.map((color) => WINGS.map((rows) => sprite(rows, { a: color, b: "#3a2b4b" })));

  const petals = Array.from({ length: Math.min(130, Math.round((width * height) / 850)) }, () => ({
    x: random(0, width),
    y: random(0, height),
    speed: random(6, 15),
    phase: random(0, 6),
    color: pick(["#ffb3c7", "#ffd3de", "#ff9cb8", "#fff0f4"]),
  }));
  const butterflies = Array.from({ length: 7 }, (_, index) => ({
    x: random(0, width),
    y: random(height * 0.4, height * 0.8),
    phase: random(0, 6),
    look: wings[index % wings.length],
  }));
  const pollen = new Bits(16);

  let clock = 0;
  let bunnyX = -30;
  let wait = 1.5;

  return {
    update(seconds) {
      clock += seconds;
      pollen.update(seconds);

      const wind = 7 + Math.sin(clock * 0.3) * 6;
      for (const petal of petals) {
        petal.x += (wind + Math.sin(clock * 1.6 + petal.phase) * 11) * seconds;
        petal.y += petal.speed * seconds;
        if (petal.y > height || petal.x > width + 5) {
          petal.x = random(-width * 0.2, width);
          petal.y = -2;
        }
      }

      for (const butterfly of butterflies) {
        butterfly.x = (butterfly.x + (Math.sin(clock * 0.5 + butterfly.phase) * 9 + 4) * seconds + width) % width;
        butterfly.y += Math.cos(clock * 1.1 + butterfly.phase * 2) * 8 * seconds;
      }

      // Hops for a while, then sits still.
      wait -= seconds;
      if (wait <= 0) {
        bunnyX += 30 * seconds;
        if (bunnyX > width + 20) {
          bunnyX = -30;
          wait = random(6, 14);
        } else if (wait < -2.4) {
          wait = random(1, 3);
        }
      }
    },

    draw(context) {
      context.drawImage(scenery, 0, 0);

      const hop = wait <= 0 ? Math.abs(Math.sin(wait * 5.236)) : 0;
      stamp(context, bunny[hop > 0.3 ? 1 : 0], bunnyX, ground(bunnyX + 7) - 7 - hop * 8);

      for (const butterfly of butterflies) stamp(context, butterfly.look[Math.sin(clock * 11 + butterfly.phase) > 0 ? 0 : 1], butterfly.x, butterfly.y);

      for (const petal of petals) {
        const turned = Math.sin(clock * 2.2 + petal.phase) > 0;
        context.fillStyle = petal.color;
        context.fillRect(Math.round(petal.x), Math.round(petal.y), turned ? 2 : 1, turned ? 1 : 2);
      }

      pollen.draw(context);
    },

    click(x, y) {
      pollen.burst(x, y, 24, 50, 1.6, PASTELS);
    },
  };
};
