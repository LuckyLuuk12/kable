import { Bits, type EffectFactory, disc, dot, hill, paint, pick, random, seeded, sky, sprite, stamp, stars } from "./pixels";

type Flake = { x: number; y: number; depth: number; phase: number };

const LIGHTS = ["#ff5565", "#f4c96b", "#48d597", "#76c7f5", "#e9a8ff"];

const PINE = [
  ".......w.......",
  "......www......",
  ".....wgggw.....",
  "....wggggdw....",
  "......ggd......",
  "....wwggddw....",
  "...wggggggdw...",
  "..wgggggggddw..",
  ".....ggggd.....",
  "...wwgggggdw...",
  "..wggggggggdw..",
  ".wggggggggdddw.",
  "wgggggggggddddw",
  "......tttt.....",
  "......tttt.....",
];

const CABIN = [
  "................ww......",
  "...wwwwwwwwwwwwwbbw.....",
  "..wwwwwwwwwwwwwwbbww....",
  ".wwwwwwwwwwwwwwwwwwww...",
  "wwwwwwwwwwwwwwwwwwwwww..",
  ".sssssssssssssssssssss..",
  ".lllllllllllllllllllll..",
  ".dddyydddyydddddkkkddd..",
  ".lllyylllyylllllkkklll..",
  ".dddyydddyydddddkkoddd..",
  ".lllllllllllllllkkklll..",
  ".dddddddddddddddkkkddd..",
];

const SLEIGH = [
  ".x....x.........x....x......................xx...",
  "..x.xx...........x.xx.......................xxx..",
  "...xxx............xxx...........x....xx....xxxx..",
  "...xxxxxxxxx......xxxxxxxxx......x..xxxx..xxxxxx.",
  ".....xxxxxxxxxxxxxxxxxxxxxxxxxxxxxx.xxxxxxxxxxx..",
  ".....xxxxxxx.......xxxxxxx........xxxxxxxxxxxx...",
  "....x.....x.x.....x.....x.x........x..x.....x....",
  "...x.......x.....x.......x.......xxxxxxxxxxxxxx..",
];

/** Christmas: snow that piles up in front of a cabin, with fairy lights and now and then a visitor in the sky. */
export const snow: EffectFactory = (width, height) => {
  const moonX = width * 0.8;
  const moonY = height * 0.24;
  const cabinX = Math.round(width * 0.68);

  const back = (x: number) => height * 0.78 + Math.sin(x / 47) * 8 + Math.sin(x / 19 + 2) * 3;
  const front = (x: number) => height * 0.89 + Math.sin(x / 61 + 1) * 6 + Math.sin(x / 23) * 2;

  const scenery = paint(width, height, (context) => {
    sky(context, width, height, ["#0a1222", "#0d182c", "#111f37", "#162943", "#1d3550", "#28455f"]);
    stars(context, width, height * 0.6, (width * height) / 1100, ["#91a6bd", "#f4f8ff", "#49647d"]);

    context.globalAlpha = 0.12;
    disc(context, moonX, moonY, 24, "#dcefff");
    context.globalAlpha = 1;
    disc(context, moonX, moonY, 16, "#b4c6d8");
    disc(context, moonX - 5, moonY - 4, 3, "#97abc0");
    disc(context, moonX + 6, moonY + 5, 2, "#97abc0");

    const tree = sprite(PINE, { w: "#dcebf7", g: "#1e5a45", d: "#17463a", t: "#4a3428" });
    const farTree = sprite(PINE, { w: "#8aa5bd", g: "#1b4048", d: "#17363f", t: "#2b3340" });
    const next = seeded(31);

    hill(context, width, height, back, "#34506a", "#5d7c96");
    for (let x = 0; x < width; x += 14 + next() * 26) stamp(context, farTree, x, back(x + 7) - 13);

    hill(context, width, height, front, "#547390", "#a3bfd6");
    for (let x = 4; x < width; x += 40 + next() * 70) if (Math.abs(x - cabinX) > 32) stamp(context, tree, x, front(x + 7) - 12);

    stamp(
      context,
      sprite(CABIN, { w: "#eef6fd", b: "#70402f", s: "#3b271f", l: "#7a4c33", d: "#68402b", y: "#ffd774", k: "#40281d", o: "#f4c96b" }),
      cabinX,
      front(cabinX + 12) - 10,
    );
  });

  const sleigh = sprite(SLEIGH, { x: "#5b7694" });
  const puffs = new Bits(30);
  const flakes: Flake[] = Array.from({ length: Math.min(420, Math.round((width * height) / 260)) }, () => ({
    x: random(0, width),
    y: random(0, height),
    depth: pick([0, 0, 1, 1, 2]),
    phase: random(0, 6),
  }));

  // How much snow fell on each column, in pixels.
  const pile = new Float32Array(Math.ceil(width) + 1);
  const smoke: { x: number; y: number; age: number }[] = [];
  let clock = 0;
  let nextSmoke = 0;
  let sleighX: number | null = null;
  let nextSleigh = 6;

  return {
    update(seconds) {
      clock += seconds;
      puffs.update(seconds);

      const wind = Math.sin(clock * 0.13) * 14 + Math.sin(clock * 0.41) * 6;

      for (const flake of flakes) {
        const speed = 11 + flake.depth * 13;
        flake.x += (wind * (0.4 + flake.depth * 0.4) + Math.sin(clock * 1.3 + flake.phase) * 5) * seconds;
        flake.y += speed * seconds;

        if (flake.x < 0) flake.x += width;
        if (flake.x >= width) flake.x -= width;

        const column = Math.floor(flake.x);

        if (flake.y > height - 2 - pile[column]) {
          for (let offset = -3; offset <= 3; offset++) {
            const near = column + offset;
            if (near >= 0 && near < pile.length) pile[near] = Math.min(11 + Math.sin(near / 17) * 4, pile[near] + 0.05 * (4 - Math.abs(offset)));
          }

          flake.y = -2;
          flake.x = random(0, width);
        }
      }

      nextSmoke -= seconds;
      if (nextSmoke <= 0) {
        nextSmoke = 0.5;
        smoke.push({ x: cabinX + 17, y: front(cabinX + 12) - 11, age: 0 });
      }
      for (const puff of smoke) {
        puff.age += seconds;
        puff.x += (wind * 0.25 + 1) * seconds;
        puff.y -= 7 * seconds;
      }
      if (smoke[0]?.age > 4) smoke.shift();

      if (sleighX === null) {
        nextSleigh -= seconds;
        if (nextSleigh <= 0) sleighX = width + 5;
      } else {
        sleighX -= 34 * seconds;
        if (Math.random() < 0.3) puffs.burst(sleighX + 46, moonY + 2, 1, 6, 1.4, ["#f4c96b", "#fff3d0"]);
        if (sleighX < -60) {
          sleighX = null;
          nextSleigh = random(35, 70);
        }
      }
    },

    draw(context) {
      context.drawImage(scenery, 0, 0);

      for (const puff of smoke) {
        context.globalAlpha = 0.35 * (1 - puff.age / 4);
        disc(context, puff.x, puff.y, 1 + Math.floor(puff.age), "#c9d8e6");
      }
      context.globalAlpha = 1;

      if (sleighX !== null) {
        const y = moonY - 5 + Math.sin(clock * 1.7) * 3;
        stamp(context, sleigh, sleighX, y);
        // A red nose in front
        dot(context, sleighX, y + 2, Math.sin(clock * 8) > 0 ? "#ff5565" : "#c83245");
      }

      for (const flake of flakes) {
        context.globalAlpha = 0.35 + flake.depth * 0.25;
        dot(context, flake.x, flake.y, "#f4f8ff", flake.depth === 2 ? 2 : 1);
      }
      context.globalAlpha = 1;

      for (let x = 0; x < width; x++) {
        const depth = Math.round(pile[x]);
        if (depth === 0) continue;
        context.fillStyle = "#86a5bf";
        context.fillRect(x, height - depth, 1, depth);
        dot(context, x, height - depth, "#c3d8e9");
      }

      puffs.draw(context);

      // Fairy lights along the top
      const span = 44;
      for (let x = 0; x < width; x++) {
        const sag = Math.round(Math.sin(((x % span) / span) * Math.PI) * 6);
        dot(context, x, sag, "#23513f");

        if (x % 11 !== 5) continue;
        const bulb = Math.floor(x / 11);
        const color = LIGHTS[bulb % LIGHTS.length];
        const lit = (bulb + Math.floor(clock * 1.5)) % 3 !== 0;

        if (lit) {
          context.globalAlpha = 0.22;
          disc(context, x + 1, sag + 2, 4, color);
        }
        context.globalAlpha = lit ? 1 : 0.35;
        context.fillStyle = color;
        context.fillRect(x, sag + 1, 2, 3);
        context.globalAlpha = 1;
      }
    },

    click(x, y) {
      puffs.burst(x, y, 26, 45, 1, ["#ffffff", "#dcebf7", "#b9d3e8"]);
    },
  };
};
