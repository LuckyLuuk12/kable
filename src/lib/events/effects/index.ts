import type { EventId } from "../calendar";
import { birthday } from "./birthday";
import { fireworks } from "./fireworks";
import { halloween } from "./halloween";
import type { EffectFactory } from "./pixels";
import { snow } from "./snow";
import { spring } from "./spring";

/** The background per event. April Fools has pranks instead, see `pranks.svelte.ts`. */
export const EFFECTS: Partial<Record<EventId, EffectFactory>> = {
  brtd: birthday,
  crstms: snow,
  est: spring,
  hlwn: halloween,
  nwyr: fireworks,
};
