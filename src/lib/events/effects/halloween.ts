import { Bits, type EffectFactory, disc, dot, hill, paint, pick, random, seeded, sky, sprite, stamp, stars } from "./pixels";

type Bat = { x: number; y: number; vx: number; vy: number; phase: number };

const BAT_UP = ["x.......x", "xx.x.x.xx", ".xxxxxxx.", "...xxx...", "....x...."];
const BAT_DOWN = ["...x.x...", "..xxxxx..", ".xxxxxxx.", "xx..x..xx", "x.......x"];

const PUMPKIN = [
  ".....gg.....",
  "....gg......",
  "..ooOooOoo..",
  ".ooOoooOooo.",
  "ooyyooooyyoo",
  "oyyyooooyyyo",
  "ooooooyooooo",
  "ooyoooooooyo",
  ".oyyyoyyyyo.",
  "..oooyyyoo..",
];

const GHOST = [
  "...wwww...",
  "..wwwwww..",
  ".wwwwwwww.",
  ".wwkwwkww.",
  ".wwkwwkww.",
  ".wwwwwwww.",
  ".wwwkkwww.",
  ".wwwkkwww.",
  ".wwwwwwww.",
  ".wwwwwwww.",
  ".ww.ww.ww.",
  ".w..w...w.",
];

const GRAVES = [
  ["..ssss..", ".ssssss.", "ssssssss", "ssddddss", "ssssssss", "sssddsss", "ssssssss", "ssssssss"],
  ["...ss...", "...ss...", ".ssssss.", "...ss...", "...ss...", "...ss...", "...ss...", "..ssss.."],
];

const TREE = [
  "....x.........x....",
  ".x...x...x...x.....",
  "..x..x..x...x...x..",
  "...x.xx.x..xx..x...",
  "x...xxx.xx.x..x....",
  ".xx..xxx.xxx.xx..xx",
  "...xx.xxxxxxxx.xx..",
  ".....xxxxxxx..x....",
  ".......xxxxxx......",
  ".......xxxx........",
  ".......xxxx........",
  ".......xxx.........",
  ".......xxxx........",
  ".......xxxx........",
  "......xxxxx........",
  ".....xxxxxxxx......",
];

/** Halloween: a graveyard under a big moon, with bats that flee from clicks. */
export const halloween: EffectFactory = (width, height) => {
  const moonX = width * 0.74;
  const moonY = height * 0.3;
  const ground = (x: number) => height * 0.88 + Math.sin(x / 53) * 5 + Math.sin(x / 17) * 1.5;

  const pumpkins: { x: number; y: number }[] = [];
  const eyes: { x: number; y: number; phase: number }[] = [];

  const scenery = paint(width, height, (context) => {
    sky(context, width, height, ["#0c0812", "#130b1a", "#1d0f22", "#2b1426", "#401b25", "#5c2721"]);
    stars(context, width, height * 0.5, (width * height) / 1500, ["#786b6b", "#b5a5a5"]);

    context.globalAlpha = 0.1;
    disc(context, moonX, moonY, 42, "#ff8533");
    disc(context, moonX, moonY, 35, "#ff8533");
    context.globalAlpha = 1;
    disc(context, moonX, moonY, 28, "#bd7c3c");
    disc(context, moonX - 9, moonY - 8, 5, "#9f642f");
    disc(context, moonX + 10, moonY + 4, 7, "#9f642f");
    disc(context, moonX - 6, moonY + 13, 3, "#9f642f");

    hill(context, width, height, (x) => height * 0.8 + Math.sin(x / 71 + 2) * 9, "#2a1724", "#3b2130");

    const tree = sprite(TREE, { x: "#120b10" });
    const next = seeded(13);
    for (let x = 10; x < width; x += 70 + next() * 80) {
      stamp(context, tree, x, ground(x + 9) - 15, next() > 0.5);
      eyes.push({ x: x + 28, y: ground(x + 28) - 6, phase: next() * 20 });
    }

    hill(context, width, height, ground, "#100a0e", "#25341d");

    const graves = GRAVES.map((rows) => sprite(rows, { s: "#4b444d", d: "#2f2a33" }));
    for (let x = 34; x < width; x += 24 + next() * 50) stamp(context, graves[next() > 0.35 ? 0 : 1], x, ground(x + 4) - 7);
    for (let x = 18; x < width; x += 70 + next() * 90) pumpkins.push({ x, y: ground(x + 6) - 7 });
  });

  const pumpkin = [
    sprite(PUMPKIN, { o: "#e85f0c", O: "#b94606", g: "#4b7a2c", y: "#ffd24a" }),
    sprite(PUMPKIN, { o: "#d9560a", O: "#a93f05", g: "#4b7a2c", y: "#ff9a2e" }),
  ];
  const wings = [sprite(BAT_UP, { x: "#09060b" }), sprite(BAT_DOWN, { x: "#09060b" })];
  const ghost = sprite(GHOST, { w: "#e8e2f4", k: "#1d0f22" });

  const bats: Bat[] = Array.from({ length: Math.min(16, 5 + Math.round(width / 50)) }, () => ({
    x: random(0, width),
    y: random(height * 0.08, height * 0.6),
    vx: random(14, 30) * pick([-1, 1]),
    vy: 0,
    phase: random(0, 6),
  }));
  const fog = Array.from({ length: 9 }, (_, index) => ({ x: random(0, width), y: height * (0.8 + index * 0.022), wide: random(70, 150), speed: random(3, 9) }));
  const wisps = new Bits(-14);

  let clock = 0;
  let ghostX = -40;
  let nextGhost = 8;

  return {
    update(seconds) {
      clock += seconds;
      wisps.update(seconds);

      for (const bat of bats) {
        const cruise = Math.sign(bat.vx) * 22;
        bat.vx += (cruise - bat.vx) * 0.6 * seconds;
        bat.vy *= 1 - 0.9 * seconds;
        bat.x += bat.vx * seconds;
        bat.y += (bat.vy + Math.sin(clock * 2 + bat.phase) * 9) * seconds;
        bat.y = Math.max(4, Math.min(height * 0.75, bat.y));
        if (bat.x < -12) bat.x = width + 10;
        if (bat.x > width + 12) bat.x = -10;
      }

      for (const bank of fog) {
        bank.x += bank.speed * seconds;
        if (bank.x > width) bank.x = -bank.wide;
      }

      if (Math.random() < seconds * 1.2 && pumpkins.length > 0) {
        const source = pick(pumpkins);
        wisps.burst(source.x + 6, source.y + 2, 2, 5, 2.2, ["#ff8533", "#ffd24a"]);
      }

      nextGhost -= seconds;
      if (nextGhost <= 0) {
        ghostX += 13 * seconds;
        if (ghostX > width + 20) {
          ghostX = -40;
          nextGhost = random(20, 45);
        }
      }
    },

    draw(context) {
      context.drawImage(scenery, 0, 0);

      for (const pair of eyes) {
        if (Math.sin(clock * 0.6 + pair.phase) < 0.35 || Math.sin(clock * 3.1 + pair.phase) > 0.97) continue;
        dot(context, pair.x, pair.y, "#ff4545");
        dot(context, pair.x + 3, pair.y, "#ff4545");
      }

      if (nextGhost <= 0) {
        context.globalAlpha = 0.4 + Math.sin(clock * 1.9) * 0.15;
        stamp(context, ghost, ghostX, height * 0.66 + Math.sin(clock * 1.2) * 7);
        context.globalAlpha = 1;
      }

      pumpkins.forEach((place, index) => {
        const flicker = Math.sin(clock * 9 + index * 4) + Math.sin(clock * 23 + index);
        context.globalAlpha = 0.1 + flicker * 0.02;
        disc(context, place.x + 6, place.y + 5, 13, "#ff8a1f");
        context.globalAlpha = 1;
        stamp(context, pumpkin[flicker > 0.9 ? 1 : 0], place.x, place.y);
      });

      for (const bank of fog) {
        context.globalAlpha = 0.07;
        context.fillStyle = "#c9a9c9";
        context.fillRect(Math.round(bank.x), Math.round(bank.y), Math.round(bank.wide), 5);
        context.fillRect(Math.round(bank.x + 9), Math.round(bank.y) - 2, Math.round(bank.wide - 26), 9);
      }
      context.globalAlpha = 1;

      wisps.draw(context);
      for (const bat of bats) stamp(context, wings[Math.floor(clock * 7 + bat.phase) % 2], bat.x - 4, bat.y);
    },

    click(x, y) {
      wisps.burst(x, y, 14, 30, 1.3, ["#ff8533", "#b08cba", "#65b85a"]);

      for (const bat of bats) {
        const distance = Math.hypot(bat.x - x, bat.y - y);
        if (distance > 90) continue;
        bat.vx = ((bat.x - x) / (distance + 1)) * 130 || 60;
        bat.vy = ((bat.y - y) / (distance + 1)) * 90;
      }
    },
  };
};
