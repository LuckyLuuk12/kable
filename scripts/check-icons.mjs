/**
 * Checks that every built-in icon theme has an icon for every key, and that those icons exist.
 *
 * A key is anything that a theme defines or that the app uses.
 */
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const THEMES = ["lucide", "svg", "fa", "emoji"];

/** The names in `<Icon name="a">`, `<Icon name={on ? "a" : "b"}>`, `icon: "a"` and functions such as `getStatusIcon`. */
function usedKeys(source) {
  const keys = [];
  const strings = (code) => [...code.matchAll(/"([a-z][a-z0-9_-]*)"/g)].map((match) => match[1]);

  for (const [, literal, expression] of source.matchAll(/<Icon\s[^>]*?name=(?:"([^"]+)"|\{([^}]*)\})/g)) {
    if (literal) keys.push(literal);
    // Only the outcomes of a condition, not what it compares with
    else keys.push(...strings(expression.replace(/[=!]==?\s*"[^"]*"/g, "")));
  }

  for (const [, key] of source.matchAll(/\bicon: "([a-z][a-z0-9_-]*)"/g)) keys.push(key);

  for (const [, body] of source.matchAll(/\bget\w*Icon\([^)]*\)(?:: string)? \{([\s\S]*?)\n {0,2}\}/g)) {
    for (const [, key] of body.matchAll(/return "([^"]+)"/g)) keys.push(key);
  }

  for (const [, body] of source.matchAll(/\biconMap = \{([\s\S]*?)\}/g)) {
    for (const [, key] of body.matchAll(/^\s*\w+: "([^"]+)"/gm)) keys.push(key);
  }

  return keys;
}

const files = readdirSync(join(ROOT, "src"), { recursive: true }).filter((file) => /\.(svelte|ts)$/.test(file));
const used = new Set(files.flatMap((file) => usedKeys(readFileSync(join(ROOT, "src", file), "utf8"))));
const themes = THEMES.map((name) => JSON.parse(readFileSync(join(ROOT, `static/icons/${name}.json`), "utf8")));
const keys = new Set([...used, ...themes.flatMap((theme) => Object.keys(theme.icons))]);

const fontAwesome = readFileSync(join(ROOT, "node_modules/@fortawesome/fontawesome-free/css/all.css"), "utf8");
const fontAwesomeClasses = new Set([...fontAwesome.matchAll(/\.(fa[a-z0-9-]*)/g)].map((match) => match[1]));

const problems = themes.flatMap((theme) => [
  ...[...keys].filter((key) => !theme.icons[key]).map((key) => `${theme.id}: "${key}" is missing`),
  ...Object.entries(theme.icons)
    .filter(([, icon]) => theme.default_icon_type === "css_class" && icon.split(" ").some((name) => !fontAwesomeClasses.has(name)))
    .map(([key, icon]) => `${theme.id}: "${key}" uses "${icon}", which the free Font Awesome does not have`),
]);

if (problems.length > 0) {
  console.error(problems.join("\n"));
  process.exit(1);
}

console.log(`All ${themes.length} icon themes have all ${keys.size} icons, of which the app uses ${used.size}`);
