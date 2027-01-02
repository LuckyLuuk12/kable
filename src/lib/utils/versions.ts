import type { ProjectVersion } from "#lib";

const LOADERS = ["fabric", "forge", "neoforge", "quilt", "iris", "optifine"];

/** What is needed to tell the version of a project apart from the Minecraft versions and loaders it supports. */
export type VersionInfo = Pick<ProjectVersion, "version_number" | "loaders" | "game_versions">;

/** A part of a version number, and whether it's different from the other version. */
export interface VersionPart {
  text: string;
  isChanged: boolean;
}

/**
 * The version of the project itself, without the Minecraft versions and loaders that many authors add to it.
 *
 * For example `0.8.14` for `mc1.21.1-0.8.14-fabric`. Returns the whole version number when no version would be left.
 */
export function ownVersion(version: VersionInfo): string {
  const loaders = new Set([...LOADERS, ...version.loaders.map((loader) => loader.toLowerCase())]);
  // Each word, together with the separators in front of it.
  const words = version.version_number.match(/[-+_\s[\]()]*[^-+_\s[\]()]+/g) ?? [];

  const own = words
    .filter((word) => {
      const text = word.replace(/^[-+_\s[\]()]+/, "").toLowerCase();
      return text !== "mc" && !loaders.has(text) && !isGameVersion(text, version.game_versions);
    })
    .join("")
    .replace(/^[-+_\s[\]()]+/, "");

  return /^v?\d/i.test(own) ? own : version.version_number;
}

/** Recognizes `1.21.1`, `mc1.21.1` and `1.21.x`, but not versions that the project doesn't support. */
function isGameVersion(text: string, gameVersions: string[]): boolean {
  const number = text.replace(/^mc/, "");
  const series = number.replace(/\.x$/, "");

  return (
    gameVersions.includes(number) ||
    (series !== number && gameVersions.some((version) => version === series || version.startsWith(`${series}.`))) ||
    // Such as `1.21`, for versions that only support 1.21.1.
    gameVersions.some((version) => version.startsWith(`${number}.`))
  );
}

/**
 * Splits `to` into the parts that are equal to `from` and the part that isn't.
 *
 * Numbers are compared as a whole, so only the `15` is different between `0.8.14` and `0.8.15`.
 */
export function compareVersions(from: string, to: string): VersionPart[] {
  const split = (version: string) => version.split(/([.\-+_\s])/);
  const [before, after] = [split(from), split(to)];

  let start = 0;
  while (start < after.length && start < before.length && before[start] === after[start]) start++;

  let end = after.length;
  // The ends are only comparable when both versions are built the same way.
  while (before.length === after.length && end > start && before[end - 1] === after[end - 1]) end--;

  return [
    { text: after.slice(0, start).join(""), isChanged: false },
    { text: after.slice(start, end).join(""), isChanged: true },
    { text: after.slice(end).join(""), isChanged: false },
  ].filter((part) => part.text !== "");
}
