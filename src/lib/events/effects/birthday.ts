import { Bits, type EffectFactory, disc, dot, paint, pick, random, sky, sprite, stamp, stars } from "./pixels";

type Balloon = { x: number; y: number; speed: number; phase: number; color: number };

const COLORS = ["#ff6b81", "#ffd166", "#5fe0a8", "#6fb8ff", "#c38bff", "#ff9d5c"];

const BALLOON = [
  "...xxxxx...",
  "..xxxxxxx..",
  ".xxhhxxxxx.",
  ".xhhxxxxxx.",
  ".xhxxxxxxx.",
  ".xxxxxxxxx.",
  ".xxxxxxxxd.",
  "..xxxxxxd..",
  "..xxxxxxd..",
  "...xxxxd...",
  "....xxd....",
  ".....x.....",
  "....xxx....",
];

// A Minecraft cake
const CAKE = [
  ".wwwwwwwwwwwwwwwwwwwwwwwwww.",
  "wwrrwwwwwwwwrrwwwwwwwwwrrwww",
  "wwrrwwwrrwwwwwwwwrrwwwwrrwww",
  "wwwwwwwrrwwwwwwwwrrwwwwwwwww",
  "wwwwwwwwwwwwwwwwwwwwwwwwwwww",
  "wbwwbbwwwbbwwbwwwbbwwbwwbbww",
  "bbbbbbbbbbbbbbbbbbbbbbbbbbbb",
  "bbBbbbbBbbbbbBbbbbbBbbbbBbbb",
  "bbbbbBbbbbBbbbbbBbbbbbBbbbbb",
  "bbBbbbbbbbbbBbbbbbbBbbbbbbBb",
  "BBBBBBBBBBBBBBBBBBBBBBBBBBBB",
];

/** Kable's birthday: balloons to pop, confetti and a cake. */
export const birthday: EffectFactory = (width, height) => {
  const cakeX = Math.round(width / 2) - 14;
  const cakeY = height - 15;

  const scenery = paint(width, height, (context) => {
    sky(context, width, height, ["#150f2b", "#1c1438", "#251a47", "#302155", "#3d2962", "#4b316c"]);
    stars(context, width, height, (width * height) / 1300, ["#6d5aa0", "#a892dd", "#4b3a78"]);

    context.fillStyle = "#2a1a44";
    context.fillRect(0, height - 4, width, 4);
    context.fillStyle = "#e8e2f4";
    context.fillRect(cakeX - 5, height - 5, 38, 2);
    stamp(context, sprite(CAKE, { w: "#fdf6f0", r: "#e33b4b", b: "#b0673a", B: "#8a4c29" }), cakeX, cakeY);

    COLORS.slice(0, 5).forEach((color, index) => {
      context.fillStyle = color;
      context.fillRect(cakeX + 3 + index * 5, cakeY - 6, 2, 7);
      dot(context, cakeX + 3 + index * 5, cakeY - 4, "#ffffff");
      dot(context, cakeX + 4 + index * 5, cakeY - 2, "#ffffff");
    });
  });

  const looks = COLORS.map((color) => sprite(BALLOON, { x: color, h: "#ffffff", d: "#00000055" }));
  const launch = (y: number): Balloon => ({ x: random(0, width - 11), y, speed: random(9, 20), phase: random(0, 6), color: Math.floor(random(0, COLORS.length)) });

  const balloons = Array.from({ length: Math.min(18, 6 + Math.round(width / 45)) }, () => launch(random(0, height * 1.2)));
  const confetti = Array.from({ length: Math.min(160, Math.round((width * height) / 750)) }, () => ({
    x: random(0, width),
    y: random(0, height),
    speed: random(12, 28),
    phase: random(0, 6),
    color: pick(COLORS),
  }));
  const scraps = new Bits(45);

  let clock = 0;
  let nextCannon = 3;

  const pop = (balloon: Balloon) => {
    scraps.burst(balloon.x + 5, balloon.y + 5, 26, 70, 1.3, [COLORS[balloon.color], "#ffffff", ...COLORS]);
    Object.assign(balloon, launch(height + random(5, 60)));
  };

  return {
    update(seconds) {
      clock += seconds;
      scraps.update(seconds);

      for (const balloon of balloons) {
        balloon.y -= balloon.speed * seconds;
        balloon.x += Math.sin(clock * 0.9 + balloon.phase) * 4 * seconds;
        if (balloon.y < -32) Object.assign(balloon, launch(height + random(5, 40)));
      }

      for (const piece of confetti) {
        piece.y += piece.speed * seconds;
        piece.x += Math.sin(clock * 2 + piece.phase) * 8 * seconds;
        if (piece.y > height) {
          piece.y = -2;
          piece.x = random(0, width);
        }
      }

      nextCannon -= seconds;
      if (nextCannon <= 0) {
        nextCannon = random(3, 7);
        scraps.burst(pick([width * 0.08, width * 0.92]), height * random(0.55, 0.75), 60, 130, 2.2, COLORS);
      }
    },

    draw(context) {
      context.drawImage(scenery, 0, 0);

      for (let index = 0; index < 5; index++) {
        const x = cakeX + 3 + index * 5;
        const sway = Math.sin(clock * 7 + index * 2) > 0.3 ? 1 : 0;
        context.globalAlpha = 0.14;
        disc(context, x + 1, cakeY - 8, 6, "#ffd166");
        context.globalAlpha = 1;
        context.fillStyle = "#ff9d3b";
        context.fillRect(x, cakeY - 9, 2, 3);
        dot(context, x + sway, cakeY - 10, "#ffe9a8");
      }

      for (const piece of confetti) {
        const flat = Math.sin(clock * 5 + piece.phase) > 0;
        context.globalAlpha = 0.75;
        context.fillStyle = piece.color;
        context.fillRect(Math.round(piece.x), Math.round(piece.y), flat ? 2 : 1, flat ? 1 : 2);
      }
      context.globalAlpha = 1;

      for (const balloon of balloons) {
        for (let length = 0; length < 14; length++) {
          dot(context, balloon.x + 5 + Math.sin(clock * 2 + balloon.phase + length / 3), balloon.y + 13 + length, "#a892dd");
        }
        stamp(context, looks[balloon.color], balloon.x, balloon.y);
      }

      scraps.draw(context);

      // Bunting along the top
      const span = 60;
      for (let x = 0; x < width; x++) {
        const sag = Math.round(Math.sin(((x % span) / span) * Math.PI) * 7);
        dot(context, x, sag, "#e8e2f4");
        const offset = x % 10;
        if (offset === 0) continue;
        const long = 7 - Math.abs(offset - 5) * 1.5;
        context.fillStyle = COLORS[Math.floor(x / 10) % COLORS.length];
        context.fillRect(x, sag + 1, 1, Math.max(1, Math.round(long)));
      }
    },

    click(x, y) {
      const hit = balloons.find((balloon) => x >= balloon.x && x <= balloon.x + 11 && y >= balloon.y && y <= balloon.y + 13);

      if (hit) pop(hit);
      else scraps.burst(x, y, 30, 75, 1.5, COLORS);
    },
  };
};
