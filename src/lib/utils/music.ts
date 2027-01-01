const FADE_SECONDS = 1.5;
const FADE_STEP_MS = 50;

type Options = { shuffle?: boolean; loop?: boolean; volume?: number };

/**
 * Plays a list of tracks one after another.
 * The music fades out while Kable is not in focus, so that it never plays over a game.
 */
export class MusicPlayer {
  private audio = new Audio();
  private tracks: string[] = [];
  private index = 0;
  private options: Options = {};
  private load: (track: string) => Promise<Blob> = () => Promise.reject(new Error("No music was chosen"));

  /** Changes with every new playlist, so that a slow download for an old one is ignored. */
  private session = 0;
  private failures = 0;
  private volume = 1;
  /** Goes from 0 to 1 while fading in. */
  private fade = 0;
  private fadeTimer: ReturnType<typeof setInterval> | undefined;

  constructor() {
    this.audio.addEventListener("ended", this.next);
    window.addEventListener("focus", this.resume);
    window.addEventListener("blur", this.pause);
    // Browsers refuse to play before the user did something.
    window.addEventListener("pointerdown", this.resume);
    window.addEventListener("keydown", this.resume);
  }

  async play(tracks: string[], load: (track: string) => Promise<Blob>, options: Options = {}): Promise<void> {
    this.stop();
    this.tracks = options.shuffle ? shuffled(tracks) : [...tracks];
    this.load = load;
    this.options = options;
    await this.start();
  }

  stop(): void {
    this.session++;
    this.tracks = [];
    this.index = 0;
    this.failures = 0;
    this.fade = 0;
    clearInterval(this.fadeTimer);
    this.audio.pause();
    this.release();
  }

  /** From 0 to 1. */
  setVolume(volume: number): void {
    this.volume = volume;
    this.applyVolume();
  }

  destroy(): void {
    this.stop();
    this.audio.removeEventListener("ended", this.next);
    window.removeEventListener("focus", this.resume);
    window.removeEventListener("blur", this.pause);
    window.removeEventListener("pointerdown", this.resume);
    window.removeEventListener("keydown", this.resume);
  }

  private async start(): Promise<void> {
    const session = this.session;
    const track = this.tracks[this.index];
    if (track === undefined) return;

    try {
      const blob = await this.load(track);
      if (session !== this.session) return;

      this.release();
      this.audio.src = URL.createObjectURL(blob);
      this.failures = 0;
      this.resume();
    } catch (error) {
      if (session !== this.session) return;
      console.error(`[MusicPlayer] Failed to load ${track}:`, error);

      // Stop when no track at all can be loaded.
      if (++this.failures < this.tracks.length) this.next();
      else this.stop();
    }
  }

  private next = () => {
    this.index++;

    if (this.index >= this.tracks.length) {
      if (!(this.options.loop ?? true)) {
        this.stop();
        return;
      }

      this.index = 0;
      if (this.options.shuffle) this.tracks = shuffled(this.tracks);
    }

    void this.start();
  };

  private resume = () => {
    if (!this.audio.src || !document.hasFocus()) return;

    this.fadeTo(1);
    if (!this.audio.paused) return;

    this.audio.play().catch((error: unknown) => {
      // Not allowed yet: the next click or key press tries again.
      if (error instanceof DOMException && ["NotAllowedError", "AbortError"].includes(error.name)) return;
      console.error("[MusicPlayer] Failed to play music:", error);
    });
  };

  private pause = () => {
    if (!this.audio.paused) this.fadeTo(0);
  };

  private fadeTo(target: 0 | 1): void {
    clearInterval(this.fadeTimer);
    this.applyVolume();
    if (this.fade === target) return;

    this.fadeTimer = setInterval(() => {
      const step = FADE_STEP_MS / 1000 / FADE_SECONDS;
      this.fade = target === 1 ? Math.min(1, this.fade + step) : Math.max(0, this.fade - step);
      this.applyVolume();
      if (this.fade !== target) return;

      clearInterval(this.fadeTimer);
      if (target === 0) this.audio.pause();
    }, FADE_STEP_MS);
  }

  private applyVolume(): void {
    this.audio.volume = Math.max(0, Math.min(1, (this.options.volume ?? 1) * this.volume * this.fade));
  }

  private release(): void {
    if (!this.audio.src) return;
    URL.revokeObjectURL(this.audio.src);
    this.audio.removeAttribute("src");
  }
}

function shuffled<T>(items: T[]): T[] {
  const result = [...items];

  for (let index = result.length - 1; index > 0; index--) {
    const other = Math.floor(Math.random() * (index + 1));
    [result[index], result[other]] = [result[other], result[index]];
  }

  return result;
}
