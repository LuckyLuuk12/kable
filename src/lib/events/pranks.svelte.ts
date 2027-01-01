import { app } from "#lib";
import { pick } from "./effects/pixels";

export const SPLASHES = [
  "Now with 20% more lag!",
  "Also try Notepad!",
  "100% bug-free*",
  "Works on my machine!",
  "Herobrine was removed!",
  "Contains real pixels!",
  "Have you tried turning it off?",
  "It's a feature!",
  "May contain creepers!",
  "Gluten-free since 2024!",
  "Written in Comic Sans!",
  "Punch a tree today!",
  "Slower than ever!",
  "Powered by redstone!",
] as const;

/** Shown in turn with what Kable is really doing. */
export const LOADING_STEPS = [
  "Downloading more RAM…",
  "Untangling kables…",
  "Asking Herobrine…",
  "Waking up the villagers…",
  "Counting all the sand…",
  "Feeding the creepers…",
  "Straightening the cubes…",
  "Bribing the server…",
  "Blaming the mods…",
  "Reticulating chunks…",
] as const;

const ACHIEVEMENTS = {
  accounts: { icon: "🥸", text: "Identity Crisis" },
  advanced: { icon: "🔧", text: "Voiding the Warranty" },
  logs: { icon: "🕶️", text: "Professional Hacker" },
  mods: { icon: "🧩", text: "Just One More Mod" },
  profiles: { icon: "📋", text: "Organised Chaos" },
  resourcepacks: { icon: "🎨", text: "Interior Decorator" },
  settings: { icon: "⚙️", text: "Opened Settings" },
  shaders: { icon: "🔥", text: "Free Space Heater" },
  skins: { icon: "👕", text: "Fashion Police" },
  worlds: { icon: "🌍", text: "Flat Earther" },
  launched: { icon: "🚀", text: "Wait, It Works?" },
  grass: { icon: "🌱", text: "Touch Grass (failed)" },
  upright: { icon: "🙃", text: "Down Under" },
  defused: { icon: "✂️", text: "Bomb Disposal Expert" },
  exploded: { icon: "💥", text: "Free Renovation" },
  premium: { icon: "💎", text: "Financially Responsible" },
} as const;

export type AchievementId = keyof typeof ACHIEVEMENTS;

const ACHIEVEMENT_MS = 5000;
/** Less time than this between two achievements would become annoying. */
const ACHIEVEMENT_PAUSE_MS = 30_000;

/** What happened so far in the pranks of April Fools. Every prank happens once, or only now and then. */
class Pranks {
  achievement = $state.raw<(typeof ACHIEVEMENTS)[AchievementId] | null>(null);

  /** The profile whose card is upside down. It is `undefined` until one is chosen, and `null` once it was turned back. */
  flippedProfile = $state<string | null | undefined>(undefined);

  private achieved: AchievementId[] = [];
  private lastAchievement = -ACHIEVEMENT_PAUSE_MS;
  private achievementTimer: ReturnType<typeof setTimeout> | undefined;

  get isOn(): boolean {
    return app.customizationService.isEvent("apfl");
  }

  /** Whether the user is looking at Kable and not in the middle of something. */
  get isGoodMoment(): boolean {
    return !document.hidden && document.hasFocus() && app.stack.length === 0 && !app.launcherService.launching;
  }

  achieve(id: AchievementId): void {
    const now = performance.now();
    if (!this.isOn || this.achieved.includes(id) || now - this.lastAchievement < ACHIEVEMENT_PAUSE_MS) return;

    this.achieved.push(id);
    this.lastAchievement = now;
    this.achievement = ACHIEVEMENTS[id];
    app.customizationService.playSound("achievement", { optional: true });

    clearTimeout(this.achievementTimer);
    this.achievementTimer = setTimeout(() => (this.achievement = null), ACHIEVEMENT_MS);
  }

  achievePage(path: string): void {
    const page = path.split("/")[1];
    if (Object.hasOwn(ACHIEVEMENTS, page)) this.achieve(page as AchievementId);
  }

  flipOne(profiles: readonly string[]): void {
    if (this.flippedProfile === undefined && profiles.length > 0) this.flippedProfile = pick(profiles);
  }

  turnUpright(profile: string): void {
    if (!this.isOn || this.flippedProfile !== profile) return;
    this.flippedProfile = null;
    this.achieve("upright");
  }
}

export const pranks = new Pranks();

export function ramJoke(megabytes: number, limit: number): string {
  if (megabytes >= limit) return "Your operating system has left the chat.";
  if (megabytes <= 1024) return "Running on a potato.";
  if (megabytes <= 2048) return "Ah, a slideshow enthusiast.";
  if (megabytes <= 4096) return "A perfectly sensible amount. Boring.";
  if (megabytes <= 8192) return "Somewhere, a chunk just loaded faster.";
  if (megabytes <= 16384) return "Chrome would like to know your location.";
  return "NASA called. They want their computer back.";
}
