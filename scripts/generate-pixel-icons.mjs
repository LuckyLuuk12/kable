/**
 * Draws the pixel icon theme, Kable's default one, and writes it to `static/icons/svg.json`.
 *
 * Every icon is drawn with lines of one pixel on a grid of 16 x 16. Most use 1 to 13 in both directions,
 * with 7 as the middle. To change an icon: edit `ICONS`, then run `npm run generate:icons`. The result is committed.
 *
 * An icon is a list of shapes, separated by `;`:
 *   L x y x y ...    line through these points
 *   R x y x y        outline of a rectangle, from corner to corner
 *   C x y x y        the same without its corner pixels
 *   F x y x y        filled rectangle
 *   O x y r          outline of a circle
 *   D x y x y ...    single pixels
 *   X x y x y        clears a rectangle
 *   @name            another icon
 * In front of a shape, `|` also draws its mirror image on the right, `-` the one below, and `+` all four.
 */
import { writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const OUTPUT = join(dirname(fileURLToPath(import.meta.url)), "..", "static/icons/svg.json");
const SIZE = 16;
const MIDDLE = 7;

const ICONS = {
  // Parts that several icons share
  _box: "L 3 1 11 1 13 4 13 13 1 13 1 4 3 1; L 1 4 13 4",
  _file: "L 8 1 2 1 2 13 12 13 12 5 8 1 8 5 12 5",
  _people: "C 2 1 7 6; L 0 13 0 10 1 9 8 9 9 10 9 13",
  _speaker: "L 1 5 3 5 6 2 6 12 3 9 1 9 1 5",
  _tray: "L 1 10 1 13 13 13 13 10",

  activity: "L 1 7 3 7 5 1 9 13 11 7 13 7",
  air: "L 1 4 8 4 9 3 9 2 8 1 6 1; L 1 7 12 7 13 6 13 5 12 4 11 4; L 1 10 9 10 10 11 10 12 9 13 7 13",
  alert: "O 7 7 6; L 7 4 7 8; D 7 10",
  "alert-circle": "@alert",
  analytics: "L 1 1 1 13 13 13; L 5 7 5 10; L 8 3 8 10; L 11 5 11 10",
  archive: "R 1 2 13 5; L 2 6 2 13 12 13 12 6; L 5 8 9 8",
  "arrow-back": "@arrow-left",
  "arrow-down": "L 7 1 7 13; |L 2 8 7 13",
  "arrow-forward": "@arrow-right",
  "arrow-left": "L 1 7 13 7; -L 6 2 1 7",
  "arrow-right": "L 1 7 13 7; -L 8 2 13 7",
  "arrow-up": "L 7 1 7 13; |L 2 6 7 1",
  authenticated: "|L 7 1 5 2 2 3 2 8 4 11 7 13; L 5 7 6 8 9 5",
  avatar: "O 7 7 6; C 5 3 9 7; |L 4 11 5 10 7 10",
  backup: "R 1 9 13 13; D 3 11 5 11; L 7 1 7 7; |L 4 4 7 1",
  ban: "O 7 7 6; L 3 3 11 11",
  block: "R 1 1 13 13; L 1 5 3 5 3 7 5 7 5 5 8 5 8 6 10 6 10 5 13 5; D 4 10 10 9 8 11",
  brightness: "O 7 7 3; D 7 1 7 13 1 7 13 7; +D 3 3",
  browse: "@compass",
  bug: "C 4 4 10 13; L 7 7 7 13; L 5 3 9 3; |D 4 1 5 2; |L 3 6 1 5; |L 3 9 1 9; |L 3 11 1 13",
  calendar: "R 1 2 13 13; L 1 6 13 6; |L 4 0 4 3",
  cape: "R 4 1 10 3; |L 4 3 2 13 7 13",
  chart: "L 1 1 1 13 13 13; L 4 9 7 6 9 8 13 4",
  "chart-no-axes-combined": "L 1 10 1 13; L 5 8 5 13; L 9 10 9 13; L 13 6 13 13; L 1 7 5 3 8 6 13 1",
  check: "L 1 7 5 11 13 3",
  "chevron-down": "|L 2 5 7 10",
  "chevron-left": "-L 9 2 4 7",
  "chevron-right": "-L 5 2 10 7",
  "chevron-up": "|L 2 9 7 4",
  clipboard: "C 2 2 12 13; X 5 1 9 3; R 5 1 9 3",
  clock: "O 7 7 6; L 7 3 7 7 10 7",
  close: "@x",
  cloud: "L 3 12 1 10 1 8 3 6 4 6 4 5 6 3 8 3 10 5 10 6 11 6 13 8 13 10 11 12 3 12",
  code: "|L 4 4 1 7 4 10; L 8 2 6 12",
  coffee: "C 1 5 10 13; L 10 7 13 7 13 10 10 10; L 3 1 3 3; L 6 1 6 3; L 9 1 9 3",
  color: "@palette",
  compass: "O 7 7 6; L 10 4 8 8 4 10 6 6 10 4",
  contrast: "O 7 7 6; F 7 2 10 12; F 11 3 11 11; F 12 5 12 9",
  copy: "C 5 5 13 13; L 3 9 1 9 1 1 9 1 9 3",
  crown: "L 1 11 1 3 4 7 7 2 10 7 13 3 13 11 1 11; L 1 13 13 13",
  cube: "|L 7 1 1 4 1 10 7 13; |L 1 4 7 7; L 7 7 7 13",
  cut: "-C 1 1 4 4; -L 5 5 13 13",
  database: "C 1 1 13 4; |L 1 3 1 12; L 2 13 12 13; L 2 8 12 8",
  date: "@calendar; D 4 8 7 8 10 8 4 11 7 11",
  debug: "@bug",
  delete: "@trash",
  diamond: "|L 7 2 4 2 1 5 7 12; L 1 5 13 5; |L 5 5 7 10",
  download: "L 7 1 7 9; |L 3 5 7 9; @_tray",
  duplicate: "@copy; L 9 7 9 11; L 7 9 11 9",
  edit: "L 10 1 13 4 4 13 1 13 1 10 10 1; L 8 3 11 6",
  emerald: "|L 7 1 5 1 2 4 2 10 5 13 7 13; R 5 4 9 10",
  error: "O 7 7 6; +L 5 5 7 7",
  export: "@_file; L 7 7 7 11; |L 5 9 7 7",
  "external-link": "L 6 2 1 2 1 13 12 13 12 8; L 9 1 13 1 13 5; L 6 8 13 1",
  eye: "|L 7 3 4 3 1 7 4 11 7 11; R 6 6 8 8",
  "eye-off": "|L 7 3 4 3 1 7 4 11 7 11; L 2 12 12 2",
  fabric: "L 4 1 12 1 13 2 13 4 10 4; L 3 2 3 10; L 10 2 10 12 9 13 2 13 1 12 1 10 7 10 7 12; L 5 4 8 4; L 5 7 8 7",
  file: "@_file",
  filter: "L 1 1 13 1 13 2 8 7 8 13 6 11 6 7 1 2 1 1",
  fire: "L 7 1 9 4 11 6 12 9 11 12 9 13 5 13 3 12 2 9 3 6 5 7 6 4 7 1; |L 7 9 5 11 5 13",
  folder: "L 1 12 1 2 5 2 7 4 13 4 13 12 1 12",
  "folder-open": "L 1 12 1 2 5 2 7 4 11 4 11 6; L 1 12 3 7 14 7 12 12 1 12",
  forge: "L 4 2 13 2 13 4 10 6 9 6 9 9 11 11 11 13 3 13 3 11 5 9 5 6 4 6 1 3 1 2 4 2",
  gamepad: "C 1 3 13 11; L 4 6 4 8; L 3 7 5 7; D 11 6 9 8",
  globe: "O 7 7 6; L 1 7 13 7; |L 7 1 5 3 4 5 4 9 5 11 7 13",
  gold: "C 4 1 10 5; C 0 8 6 12; C 8 8 14 12",
  grid: "+R 1 1 5 5",
  hamburger: "@menu",
  hammer: "R 2 1 12 5; R 6 5 8 13",
  "hard-drive": "L 3 2 11 2 13 7 13 12 1 12 1 7 3 2; L 1 7 13 7; D 4 10 7 10",
  heart: "|L 7 4 5 2 3 2 1 4 1 7 7 13",
  help: "O 7 7 6; L 5 5 5 4 6 3 8 3 9 4 9 5 7 7 7 8; D 7 10",
  hide: "@eye-off",
  home: "|L 7 1 1 7; |L 2 7 2 13 7 13; |L 5 13 5 9 7 9",
  image: "R 1 1 13 13; R 3 3 5 5; L 2 12 8 6 13 11",
  import: "@_file; L 7 7 7 11; |L 5 9 7 11",
  info: "O 7 7 6; D 7 4; L 7 6 7 10",
  install: "@_box; L 7 6 7 11; |L 5 9 7 11",
  iris: "O 7 7 6; L 5 1 5 9; L 5 5 13 5; L 9 5 9 13; L 1 9 9 9",
  iris_fabric: "@iris",
  irisfabric: "@iris",
  iron: "|L 7 4 4 4 1 11 7 11; L 5 7 8 7",
  java: "C 1 5 10 13; L 10 7 13 7 13 10 10 10; L 4 1 5 2 4 3; L 7 1 8 2 7 3",
  launch: "@rocket",
  layers: "|L 7 1 1 4 7 7; |L 1 7 7 10; |L 1 10 7 13",
  layout: "R 1 1 13 13; L 1 5 13 5; L 5 5 5 13",
  link: "|L 5 4 2 4 1 5 1 9 2 10 5 10; L 4 7 10 7",
  list: "D 1 3 1 7 1 11; L 4 3 13 3; L 4 7 13 7; L 4 11 13 11",
  load: "@loader-circle",
  loader: "-L 7 1 7 3; |L 1 7 3 7; +L 3 3 4 4",
  "loader-circle": "O 7 7 6; X 9 0 14 5",
  loading: "@loader-circle",
  lock: "R 2 6 12 13; |L 4 5 4 2 5 1 7 1; L 7 9 7 10",
  logout: "L 6 1 1 1 1 13 6 13; L 5 7 13 7; -L 10 4 13 7",
  map: "L 1 3 5 1 9 3 13 1 13 11 9 13 5 11 1 13 1 3; L 5 1 5 11; L 9 3 9 13",
  maps: "@map",
  maximize: "+L 1 5 1 1 5 1",
  memory: "R 1 3 13 10; L 4 5 4 8; L 7 5 7 8; L 10 5 10 8; D 3 12 5 12 7 12 9 12 11 12",
  menu: "L 1 3 13 3; L 1 7 13 7; L 1 11 13 11",
  microsoft: "+R 1 1 6 6",
  minecraft: "R 1 1 13 13; |F 3 4 5 5; F 6 6 8 9; |F 5 8 5 11",
  minimize: "+L 5 1 5 5 1 5",
  mod: "L 1 4 4 4 4 2 5 1 6 1 7 2 7 4 10 4 10 7 12 7 13 8 13 9 12 10 10 10 10 13 1 13 1 4",
  mods: "@mod",
  moon: "L 7 1 4 2 2 4 1 7 2 10 4 12 7 13 10 12 12 10 13 7 11 8 8 8 6 6 6 3 7 1",
  more: "-R 6 1 8 3; R 6 6 8 8",
  "more-horizontal": "|R 1 6 3 8; R 6 6 8 8",
  mute: "@_speaker; L 9 5 13 9; L 13 5 9 9",
  neoforge: "|L 7 4 5 4 1 1 1 8 6 13 7 13; |D 4 7; D 7 11",
  offline: "@wifi; L 1 1 13 13",
  online: "@wifi",
  package: "@_box; L 6 4 6 7 8 7 8 4",
  palette: "O 7 7 6; X 8 9 13 13; L 12 9 9 9 8 10 8 12 7 13; D 4 5 7 3 10 5 4 9",
  paste: "@clipboard; L 5 7 9 7; L 5 10 8 10",
  pause: "|R 2 1 5 13",
  pickaxe: "L 4 1 9 1 13 5 13 10 12 10 11 7 7 3 4 2 4 1; L 8 5 1 12; L 9 6 2 13",
  play: "-L 3 1 12 7; L 3 1 3 13",
  player: "R 5 1 9 5; |L 5 5 2 5 2 9 4 9 4 13 7 13; L 7 10 7 13",
  players: "@_people; L 10 1 11 1 12 2 12 5 11 6 10 6; L 11 9 12 9 13 10 13 13",
  plus: "L 7 2 7 12; L 2 7 12 7",
  preview: "@eye",
  profile: "R 1 1 13 13; L 1 5 3 5 3 4 11 4 11 5 13 5; |F 3 7 4 8; L 5 11 9 11",
  "qr-code": "R 1 1 5 5; R 9 1 13 5; R 1 9 5 13; D 3 3 11 3 3 11 7 1 7 4 7 7 4 7 9 7 13 7 9 9 11 11 13 9 13 13 9 13 7 10 7 13",
  quilt: "R 1 1 13 13; |L 5 1 5 13; -L 1 5 13 5",
  redstone: "R 5 2 9 5; L 6 6 6 13 8 13 8 6; |D 3 1 2 4 3 7",
  refresh: "L 1 6 2 4 4 2 6 1 8 1 10 2 13 5; L 13 1 13 5 9 5; L 13 8 12 10 10 12 8 13 6 13 4 12 1 9; L 1 13 1 9 5 9",
  rocket: "|L 7 0 5 2 4 4 4 10 7 10; R 6 4 8 6; |L 3 7 1 9 1 12 3 10; |D 5 12; L 7 12 7 13",
  save: "L 1 1 10 1 13 4 13 13 1 13 1 1; R 4 8 10 13; L 4 1 4 4 9 4 9 1",
  search: "O 6 6 5; L 10 10 13 13",
  server: "R 1 1 13 6; R 1 8 13 13; L 4 3 4 4; L 4 10 4 11",
  settings: "C 3 3 11 11; R 6 6 8 8; -L 6 2 6 1 8 1 8 2; |L 2 6 1 6 1 8 2 8; +D 2 2 3 3",
  shader: "L 5 3 6 7 9 8 6 9 5 13 4 9 1 8 4 7 5 3; L 11 1 11 5; L 9 3 13 3; D 12 12",
  shaders: "@shader",
  skull: "C 1 1 13 10; |F 3 4 5 6; D 7 8; |L 4 10 4 13 7 13; L 7 11 7 13",
  square: "R 2 2 12 12",
  star: "|L 7 1 5 5 1 5 1 6 4 8 3 13 7 11",
  stop: "C 2 2 12 12",
  success: "O 7 7 6; L 4 7 6 9 10 5",
  sun: "O 7 7 3; -L 7 0 7 2; |L 0 7 2 7; +L 2 2 3 3",
  sword: "L 3 8 10 1 13 1 13 4 6 11; L 2 7 7 12; L 4 10 1 13",
  sync: "@refresh",
  target: "O 7 7 6; O 7 7 3; D 7 7",
  terminal: "L 1 2 6 7 1 12; L 7 12 13 12",
  text: "|L 1 3 1 1 7 1; L 7 1 7 13; L 5 13 9 13",
  time: "@clock",
  timer: "O 7 8 5; L 5 1 9 1; D 7 2; L 7 5 7 8",
  trash: "L 1 3 13 3; |L 5 2 5 1 7 1; |L 2 4 2 13 7 13; |L 5 6 5 10",
  uninstall: "@_box; L 5 7 9 11; L 9 7 5 11",
  unknown: "@help",
  unlock: "R 2 6 12 13; L 4 5 4 2 5 1 9 1 10 2 10 3; L 7 9 7 10",
  upload: "L 7 1 7 9; |L 3 5 7 1; @_tray",
  user: "C 4 1 10 6; |L 1 13 1 11 3 9 7 9",
  "user-plus": "@_people; L 12 4 12 8; L 10 6 14 6",
  vanilla: "@block",
  volume: "@_speaker; L 9 5 9 9; L 12 3 12 11",
  warning: "|L 7 1 1 12 1 13 7 13; L 7 5 7 9; D 7 11",
  water: "|L 7 1 2 8 2 10 5 13 7 13; L 5 9 5 10 6 11",
  wifi: "|L 1 5 4 2 7 2; |L 3 8 5 6 7 6; |L 5 11 6 10 7 10; D 7 13",
  world: "O 7 7 6; F 3 4 6 5; F 2 6 5 6; F 4 7 5 8; D 5 9; F 9 3 10 5; F 11 4 11 5; F 8 8 11 9; F 9 10 10 11",
  wrench: "L 10 1 7 2 6 4 6 6 1 11 1 12 2 13 3 13 8 8 10 8 12 7 13 4; L 10 1 8 3 8 6 11 6 13 4",
  x: "L 2 2 12 12; L 12 2 2 12",
  zap: "L 8 1 2 8 6 8 6 13 12 6 8 6 8 1",
};

/** Icons that the app spins, which therefore need their middle in the middle of the grid. */
const CENTERED = new Set(["load", "loader", "loader-circle", "loading"]);

/** Icons whose inside is filled when they are switched on. */
const FILLABLE = new Set(["heart", "star"]);

const pairs = (numbers) => Array.from({ length: numbers.length / 2 }, (_, index) => [numbers[index * 2], numbers[index * 2 + 1]]);

function linePixels([x, y], [endX, endY]) {
  const steps = Math.max(Math.abs(endX - x), Math.abs(endY - y));

  return Array.from({ length: steps + 1 }, (_, step) => [
    Math.round(x + ((endX - x) * step) / (steps || 1)),
    Math.round(y + ((endY - y) * step) / (steps || 1)),
  ]);
}

function rectanglePixels(x, y, endX, endY) {
  const pixels = [];
  for (let row = y; row <= endY; row++) for (let column = x; column <= endX; column++) pixels.push([column, row]);
  return pixels;
}

function circlePixels(x, y, radius) {
  const pixels = [];

  for (let long = 0; long <= radius; long++) {
    const short = Math.round(Math.sqrt(radius * radius - long * long));
    if (short < long) break;
    for (const [dx, dy] of [[long, short], [short, long]]) {
      pixels.push([x + dx, y + dy], [x - dx, y + dy], [x + dx, y - dy], [x - dx, y - dy]);
    }
  }

  return pixels;
}

function shapePixels(kind, numbers) {
  const [x, y, endX, endY] = numbers;
  const isOnEdge = ([column, row]) => column === x || column === endX || row === y || row === endY;
  const isCorner = ([column, row]) => (column === x || column === endX) && (row === y || row === endY);

  switch (kind) {
    case "L":
      return pairs(numbers).flatMap((point, index, points) => (index > 0 ? linePixels(points[index - 1], point) : []));
    case "R":
      return rectanglePixels(...numbers).filter(isOnEdge);
    case "C":
      return rectanglePixels(...numbers).filter((pixel) => isOnEdge(pixel) && !isCorner(pixel));
    case "F":
    case "X":
      return rectanglePixels(...numbers);
    case "O":
      return circlePixels(...numbers);
    case "D":
      return pairs(numbers);
    default:
      throw new Error(`Unknown shape "${kind}"`);
  }
}

/** Draws an icon on `grid`, a list of rows with `true` for every pixel that is drawn. */
function draw(name, grid = Array.from({ length: SIZE }, () => Array(SIZE).fill(false))) {
  if (!ICONS[name]) throw new Error(`There is no icon named "${name}"`);

  for (const shape of ICONS[name].split(";").map((part) => part.trim())) {
    if (shape.startsWith("@")) {
      draw(shape.slice(1), grid);
      continue;
    }

    const [, mirror, kind, values] = /^([|+-]?)([A-Z]) (.+)$/.exec(shape) ?? [];
    if (!kind) throw new Error(`Icon "${name}" has an invalid shape "${shape}"`);

    for (const [x, y] of shapePixels(kind, values.split(" ").map(Number))) {
      const columns = mirror === "|" || mirror === "+" ? [x, MIDDLE * 2 - x] : [x];
      const rows = mirror === "-" || mirror === "+" ? [y, MIDDLE * 2 - y] : [y];

      for (const row of rows) {
        for (const column of columns) {
          if (!(row >= 0 && row < SIZE && column >= 0 && column < SIZE)) throw new Error(`Icon "${name}" leaves the grid in "${shape}"`);
          grid[row][column] = kind !== "X";
        }
      }
    }
  }

  return grid;
}

/** The pixels that are enclosed by the outline. */
function inside(grid) {
  const result = grid.map((row) => row.map((pixel) => !pixel));
  const queue = [[SIZE - 1, SIZE - 1]];

  while (queue.length > 0) {
    const [x, y] = queue.pop();
    if (!result[y]?.[x]) continue;
    result[y][x] = false;
    queue.push([x + 1, y], [x - 1, y], [x, y + 1], [x, y - 1]);
  }

  return result;
}

/** The outline around the pixels as one path, so that no seams show between them at any size. */
function toPath(grid) {
  const isSet = (x, y) => grid[y]?.[x] ?? false;
  const edges = new Map();
  const addEdge = (from, to) => edges.set(String(from), [...(edges.get(String(from)) ?? []), to]);

  // Clockwise around every pixel, leaving out the sides that two pixels share
  for (let y = 0; y < SIZE; y++) {
    for (let x = 0; x < SIZE; x++) {
      if (!isSet(x, y)) continue;
      if (!isSet(x, y - 1)) addEdge([x, y], [x + 1, y]);
      if (!isSet(x + 1, y)) addEdge([x + 1, y], [x + 1, y + 1]);
      if (!isSet(x, y + 1)) addEdge([x + 1, y + 1], [x, y + 1]);
      if (!isSet(x - 1, y)) addEdge([x, y + 1], [x, y]);
    }
  }

  let path = "";

  while (edges.size > 0) {
    const start = [...edges.keys()][0].split(",").map(Number);
    let point = start;
    let direction = "";
    let length = 0;
    path += `M${start.join(" ")}`;

    do {
      const key = String(point);
      const [next, ...rest] = edges.get(key);
      if (rest.length > 0) edges.set(key, rest);
      else edges.delete(key);

      const step = next[0] - point[0] || next[1] - point[1];
      const nextDirection = next[0] === point[0] ? "v" : "h";

      if (nextDirection === direction && Math.sign(length) === step) {
        length += step;
      } else {
        if (length) path += `${direction}${length}`;
        direction = nextDirection;
        length = step;
      }
      point = next;
    } while (String(point) !== String(start));

    path += "z";
  }

  return path;
}

function toSvg(name) {
  const grid = draw(name);
  const fill = FILLABLE.has(name) ? `<path d='${toPath(inside(grid))}'/>` : "";

  const origin = CENTERED.has(name) ? "-0.5 -0.5" : "0 0";

  return `<svg viewBox='${origin} ${SIZE} ${SIZE}' fill='none'>${fill}<path fill='currentColor' d='${toPath(grid)}'/></svg>`;
}

const names = Object.keys(ICONS).filter((name) => !name.startsWith("_"));

const theme = {
  id: "svg",
  name: "Pixel Icons",
  version: "2.0.0",
  type: "builtin",
  default_icon_type: "svg",
  author: ["Kable"],
  description: "Blocky outline icons that match Minecraft's pixel font",
  icon_type: "svg",
  fallback_icon: toSvg("unknown"),
  icons: Object.fromEntries(names.map((name) => [name, toSvg(name)])),
};

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  writeFileSync(OUTPUT, `${JSON.stringify(theme, null, 2)}\n`);
  console.log(`Wrote ${names.length} pixel icons`);
}
