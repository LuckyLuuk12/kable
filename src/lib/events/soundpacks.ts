import type { EventId } from "./calendar";

export type SoundpackManifest = {
  name: string;
  version?: string;
  author?: string;
  sounds: Record<string, string>;
  music?: Record<string, string[]>;
};

/**
 * Soundpacks that ship with Kable, each in its own folder in `static/sounds/packs` with a `soundpack.json`.
 * Sounds that a pack does not have come from the default one.
 *
 * To add one: create the folder and add a line here. A pack with an `event` is a surprise:
 * it plays by itself during that event, and is not shown in the settings.
 */
export const BUILTIN_SOUNDPACKS: { id: string; folder: string; displayName: string; event?: EventId }[] = [
  { id: "builtin:retro", folder: "retro", displayName: "Retro" },
  { id: "builtin:cozy", folder: "cozy", displayName: "Cozy" },
  { id: "builtin:stargazer", folder: "stargazer", displayName: "Stargazer" },
  { id: "builtin:mechanical", folder: "mechanical", displayName: "Mechanical" },

  { id: "builtin:christmas", folder: "christmas", displayName: "Christmas", event: "crstms" },
  { id: "builtin:new-year", folder: "new-year", displayName: "New Year", event: "nwyr" },
  { id: "builtin:halloween", folder: "halloween", displayName: "Halloween", event: "hlwn" },
  // Before Easter, which is often at the same time.
  { id: "builtin:april-fools", folder: "april-fools", displayName: "April Fools", event: "apfl" },
  { id: "builtin:easter", folder: "easter", displayName: "Easter", event: "est" },
  { id: "builtin:birthday", folder: "birthday", displayName: "Birthday", event: "brtd" },
];
