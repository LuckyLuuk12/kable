import { type AppearanceSettings, type CategorizedLauncherSettings, type CssTheme, type IconData, type IconTemplate, type SoundSettings, api, app, debug } from "#lib";
import { EVENTS, type EventId, isEventId, isEventOn } from "#lib/events/calendar.js";
import { BUILTIN_SOUNDPACKS, type SoundpackManifest } from "#lib/events/soundpacks.js";
import { MusicPlayer } from "#lib/utils/music.js";
import { untrack } from "svelte";
import { MediaQuery, SvelteDate, SvelteMap } from "svelte/reactivity";
import type { Service } from "./app.svelte";

/** Used when the user did not choose an icon template. */
const DEFAULT_ICON_TEMPLATE = "svg";

type SoundpackListEntry = {
  name: string;
  displayName: string;
  type: "builtin" | "custom";
};

export class CustomizationService implements Service {
  settings = $state<CategorizedLauncherSettings | null>(null);

  loading = $state(false);
  saving = $state(false);

  iconTemplates = $state<IconTemplate[]>([]);
  selectedIconTemplate = $state<string | null>(null);

  cssThemes = $state<CssTheme[]>([]);
  selectedCssTheme = $state<string | null>(null);
  private cssThemesRequestId = 0;
  isCssThemesLoading = $state(false);
  cssThemeError = $state<string | null>(null);

  selectedSoundpack = $state("default");
  availableSoundpacks = $state<SoundpackListEntry[]>([]);
  isSoundsLoading = $state(false);
  soundError = $state<string | null>(null);
  isSoundEnabled = $state(true);
  isMusicEnabled = $state(true);

  private audioContext: AudioContext | null = null;
  private soundBuffers = new SvelteMap<string, AudioBuffer>();
  /** The pack that the user chose. */
  private currentSoundpack = "default";
  /** The pack that is in use, which differs from the chosen one during an event. */
  private loadedSoundpack = "default";
  /** The pack that was asked for last, which may still be loading. */
  private requestedSoundpack = "default";
  private soundpackRevision = 0;
  private soundpackMetadata: SoundpackManifest | null = null;
  private soundInitialized = false;

  private masterVolume = 1.0;
  private soundVolume = 1.0;
  private musicVolume = 0.5;

  private music: MusicPlayer | null = null;

  private readonly defaultSoundpack: SoundpackManifest = {
    name: "default",
    version: "1.0.0",
    author: "Kable",
    sounds: {
      click: "click.mp3",
      hover: "hover.mp3",
      success: "success.mp3",
      error: "error.mp3",
      notification: "notification.mp3",
      launch: "launch.mp3",
    },
    music: {},
  };

  private saveTimer: ReturnType<typeof setTimeout> | undefined;

  private iconTemplatesRequest: Promise<IconTemplate[]> | null = null;
  private cssThemesRequest: Promise<CssTheme[]> | null = null;

  /**
   * Each new selection invalidates pending theme loads.
   * This prevents a slow response from an earlier selection from replacing
   * the CSS belonging to a newer selection.
   */
  private cssThemeRevision = 0;

  scheduleSave(delay = 300) {
    if (this.saveTimer) {
      clearTimeout(this.saveTimer);
    }

    this.saveTimer = setTimeout(() => {
      this.saveTimer = undefined;
      this.saveSettingsAsync();
    }, delay);
  }

  /* Events & Fun */

  /**
   * The value of `advanced.extra.fun`, which replaces the calendar: the ID of an event turns
   * that event on, and anything else turns all events off. Empty means it is not set.
   */
  private get funOverride(): string | null {
    return this.settings?.advanced?.extra?.["fun"]?.trim() || null;
  }

  /** The event in `advanced.extra.fun`, with which testers can try an event on any day. */
  private get forcedEvent(): EventId | null {
    const chosen = this.funOverride;
    return isEventId(chosen) && (this.settings?.misc?.enable_fun ?? true) ? chosen : null;
  }

  /** Whether an event is going on. */
  isEvent(event: EventId): boolean {
    // Until the settings are known, it is unknown whether the user wants this.
    if (!this.settings || !(this.settings.misc?.enable_fun ?? true)) return false;

    return this.funOverride ? this.forcedEvent === event : isEventOn(event, new SvelteDate());
  }

  /** The event that decides the theme, background and sounds. */
  get activeEvent(): EventId | null {
    return EVENTS.find((event) => this.isEvent(event)) ?? null;
  }

  private stopWatchingEvents: (() => void) | null = null;

  /** Applies the theme and sounds of another event as soon as the settings ask for it. */
  private watchEvents(): void {
    const current = () => `${this.activeEvent} ${this.forcedEvent}`;
    let applied = untrack(current);

    this.stopWatchingEvents?.();
    this.stopWatchingEvents = $effect.root(() => {
      $effect(() => {
        const event = current();
        if (event === applied) return;

        applied = event;
        untrack(() => void Promise.allSettled([this.initializeAppearance(), this.reloadEventSounds()]));
      });
    });
  }

  private readonly reducedMotion = new MediaQuery("prefers-reduced-motion: reduce");

  /** Whether event backgrounds and the April Fools title may move. */
  get animateEvents(): boolean {
    const choice = this.settings?.misc?.event_animations ?? "system";
    return choice === "system" ? !this.reducedMotion.current : choice === "always";
  }

  /** The theme that replaces the user's own one. April Fools has none. */
  get activeEventTheme(): string | null {
    const event = this.activeEvent;
    return event && event !== "apfl" ? `builtin:${event}` : null;
  }

  /**
   * Load settings and initialize the persisted appearance.
   */
  async init() {
    if (!this.settings) {
      this.loading = true;

      try {
        this.settings = await api.getSettings();
        console.log("[CustomizationService] Loaded customization settings");
      } catch (error) {
        console.error("[CustomizationService] Failed to load customization settings:", error);
        return;
      } finally {
        this.loading = false;
      }
    }

    this.watchEvents();
    await Promise.allSettled([this.initializeAppearance(), this.initializeSoundSystem()]);
  }

  async restart() {
    await Promise.allSettled([this.initializeAppearance(), this.initializeSoundSystem()]);
  }

  private async initializeAppearance(): Promise<void> {
    await Promise.allSettled([this.getIconTemplates(), this.loadCssThemes()]);

    const appearance = this.settings?.appearance;
    if (!appearance) return;

    this.selectedIconTemplate = appearance.icon_template ?? null;

    const savedThemeId = appearance.theme ?? null;
    const eventThemeId = this.activeEventTheme;

    // A theme that is still loading is outdated now.
    this.cssThemeRevision++;

    // Event themes temporarily override the user's preferred theme.
    const effectiveThemeId = eventThemeId ?? savedThemeId;

    if (!effectiveThemeId) {
      this.selectedCssTheme = null;
      this.removeCustomCSS("No saved theme or active event");
      return;
    }

    const themeExists = this.cssThemes.some((theme) => theme.id === effectiveThemeId);

    if (!themeExists) {
      if (eventThemeId) {
        console.error("[CustomizationService] Event theme not found:", eventThemeId);
      } else {
        console.warn("[CustomizationService] Saved theme not found:", savedThemeId);

        this.settings = {
          ...this.settings!,
          appearance: {
            ...this.settings!.appearance,
            theme: null,
          },
        };

        this.scheduleSave();
      }

      this.selectedCssTheme = null;
      this.removeCustomCSS("Theme not found");
      return;
    }

    try {
      await this.applyCssTheme(effectiveThemeId);
    } catch (error) {
      console.error("[CustomizationService] Failed to apply CSS theme:", error);

      this.selectedCssTheme = null;
      this.removeCustomCSS("Failed to apply CSS theme");
    }
  }

  /**
   * Persist the full settings object.
   */
  async save() {
    if (!this.settings) return;

    this.saving = true;

    try {
      await api.setSettings(this.settings);
    } finally {
      this.saving = false;
    }
  }

  private saveSettingsAsync() {
    void this.save().catch((error) => {
      console.error("[CustomizationService] Failed to save customization settings:", error);
    });
  }

  // #region APPEARANCE

  setLanguage(language: AppearanceSettings["language"]) {
    if (!this.settings?.appearance) return;

    this.settings = {
      ...this.settings,
      appearance: {
        ...this.settings.appearance,
        language,
      },
    };

    this.scheduleSave();
  }

  // #region CSS themes

  /**
   * Retrieve built-in and custom CSS theme metadata.
   * Concurrent requests share a single promise.
   */
  async loadCssThemes(forceRefresh = false): Promise<CssTheme[]> {
    if (!forceRefresh && this.cssThemesRequest) {
      return this.cssThemesRequest;
    }

    this.isCssThemesLoading = true;
    this.cssThemeError = null;

    const requestId = ++this.cssThemesRequestId;

    const request = (async (): Promise<CssTheme[]> => {
      try {
        const themes = await api.listCssThemes();

        if (requestId === this.cssThemesRequestId) {
          this.cssThemes = themes;
        }

        return themes;
      } catch (error) {
        if (requestId === this.cssThemesRequestId) {
          this.cssThemeError = String(error);
          console.error("[CustomizationService] Failed to load CSS themes:", error);
        }

        throw error;
      } finally {
        if (requestId === this.cssThemesRequestId) {
          this.isCssThemesLoading = false;
          this.cssThemesRequest = null;
        }
      }
    })();

    this.cssThemesRequest = request;
    return request;
  }

  /**
   * Save a custom theme and refresh the available theme list.
   * Returns the stable ID produced by the backend.
   */
  async saveCssTheme(name: string, css: string): Promise<string> {
    const themeId = await api.saveCssTheme(name, css);
    await this.loadCssThemes(true);
    return themeId;
  }

  /**
   * Alias for callers that use the previous load* naming convention.
   */
  async getCssThemes(): Promise<CssTheme[]> {
    return this.loadCssThemes();
  }

  /**
   * Apply a theme by stable ID, or clear the custom stylesheet when null.
   *
   * Selection is persisted only after a valid ID is supplied. A null
   * selection means Kable's default styling, not a CSS file.
   */
  async setTheme(themeId: string | null): Promise<void> {
    if (!this.settings?.appearance) return;

    const revision = ++this.cssThemeRevision;

    if (themeId === null || themeId.trim() === "") {
      this.selectedCssTheme = null;
      this.removeCustomCSS("No theme selected");

      this.settings = {
        ...this.settings,
        appearance: {
          ...this.settings.appearance,
          theme: null,
        },
      };

      this.scheduleSave();
      return;
    }

    let themes = this.cssThemes;

    if (!themes.some((entry) => entry.id === themeId)) {
      themes = await this.loadCssThemes(true);
    }

    if (revision !== this.cssThemeRevision) return;

    const theme = themes.find((entry) => entry.id === themeId);

    if (!theme) {
      console.error("[CustomizationService] Unknown CSS theme ID:", themeId);
      throw new Error(`Unknown CSS theme ID: ${themeId}`);
    }

    // Keep the old stylesheet until the new CSS is successfully fetched.
    console.debug("[CustomizationService] Loading CSS theme:", themeId);

    const cssContent = await api.loadCss(themeId);

    console.debug("[CustomizationService] CSS loaded:", {
      themeId,
      length: cssContent.length,
      preview: cssContent.slice(0, 150),
    });

    if (revision !== this.cssThemeRevision) return;

    this.injectCustomCSS(cssContent);

    console.debug("[CustomizationService] Style injected:", document.getElementById("user-custom-css") !== null);
    this.selectedCssTheme = themeId;

    this.settings = {
      ...this.settings,
      appearance: {
        ...this.settings.appearance,
        theme: themeId,
      },
    };

    this.scheduleSave();
  }

  /**
   * Load and apply a CSS theme without changing the selected ID.
   * Used when restoring persisted settings during initialization.
   */
  private async applyCssTheme(themeId: string): Promise<void> {
    const revision = ++this.cssThemeRevision;
    const effectiveThemeId = this.activeEventTheme ?? themeId;

    debug("[CustomizationService] Applying CSS theme:", effectiveThemeId);

    const cssContent = await api.loadCss(effectiveThemeId);
    debug("[CustomizationService] CSS theme loaded:", effectiveThemeId, "length:", cssContent.length);
    if (revision !== this.cssThemeRevision) return;

    this.injectCustomCSS(cssContent);
    debug("[CustomizationService] Applied CSS theme:", effectiveThemeId);
    this.selectedCssTheme = effectiveThemeId;
  }

  /**
   * Delete a custom theme by stable ID.
   * If it is currently selected, return to the default appearance first.
   */
  async deleteCssTheme(themeId: string): Promise<void> {
    const theme = this.cssThemes.find((entry) => entry.id === themeId);

    if (theme?.type === "builtin" || themeId.startsWith("builtin:")) {
      throw new Error("Built-in CSS themes cannot be deleted.");
    }

    if (this.selectedCssTheme === themeId) {
      await this.setTheme(null);
    }

    try {
      await api.deleteCssTheme(themeId);
      await this.loadCssThemes();
    } catch (e) {
      app.notificationService.error(`Failed to delete CSS theme: ${e}`);
    }
  }

  async openCssThemesDirectory(): Promise<void> {
    try {
      await api.openCssThemesDirectory();
    } catch (e) {
      app.notificationService.error(`Failed to open CSS themes directory: ${e}`);
    }
  }

  private customCssObserver: MutationObserver | null = null;
  /**
   * Inject CSS after removing the previously injected stylesheet.
   */
  private injectCustomCSS(cssContent: string): void {
    let styleElement = document.getElementById("user-custom-css") as HTMLStyleElement | null;

    if (!styleElement) {
      styleElement = document.createElement("style");
      styleElement.id = "user-custom-css";
      styleElement.type = "text/css";
    }

    styleElement.textContent = cssContent;
    document.head.appendChild(styleElement);

    this.customCssObserver?.disconnect();

    this.customCssObserver = new MutationObserver(() => {
      const currentStyle = document.getElementById("user-custom-css");

      if (currentStyle && currentStyle.parentElement === document.head && document.head.lastElementChild !== currentStyle) {
        document.head.appendChild(currentStyle);
      }
    });

    this.customCssObserver.observe(document.head, {
      childList: true,
    });
  }

  /**
   * Remove the injected stylesheet and restore the application's default CSS.
   */
  private removeCustomCSS(reason: string = "Irrelevant"): void {
    this.customCssObserver?.disconnect();
    this.customCssObserver = null;
    const existingStyle = document.getElementById("user-custom-css");

    console.trace("[CustomizationService] Removing custom CSS", {
      reason,
      exists: existingStyle !== null,
      selectedTheme: this.selectedCssTheme,
      savedTheme: this.settings?.appearance?.theme,
    });

    existingStyle?.remove();
  }

  // #endregion CSS themes

  // #region icons

  async getIconTemplates(): Promise<IconTemplate[]> {
    if (this.iconTemplatesRequest) {
      return this.iconTemplatesRequest;
    }

    this.iconTemplatesRequest = (async () => {
      console.log("[CustomizationService] Fetching icon templates...");

      try {
        this.iconTemplates = await api.getIconTemplates();
        return this.iconTemplates;
      } catch (error) {
        console.error("[CustomizationService] Failed to load icon templates:", error);
        throw error;
      } finally {
        this.iconTemplatesRequest = null;
      }
    })();

    return this.iconTemplatesRequest;
  }

  async saveCustomIconTemplate(template: IconTemplate) {
    try {
      return await api.saveCustomIconTemplate(template);
    } catch (error) {
      console.error("[CustomizationService] Failed to save icon template:", error);
      throw error;
    }
  }

  async deleteCustomIconTemplate(templateName: string) {
    try {
      return await api.deleteCustomIconTemplate(templateName);
    } catch (error) {
      console.error("[CustomizationService] Failed to delete icon template:", error);
      throw error;
    }
  }

  async openIconsDirectory() {
    try {
      return await api.openIconsDirectory();
    } catch (error) {
      console.error("[CustomizationService] Failed to open icons directory:", error);
      throw error;
    }
  }

  /**
   * Resolve an icon from the selected template, or from the default one when none is selected.
   * The default one also fills in the icons that a template does not have.
   */
  async getIcon(key: string): Promise<IconData | undefined> {
    if (this.iconTemplates.length === 0) {
      await this.getIconTemplates();
    }

    const selectedId = this.settings?.appearance?.icon_template;
    const standard = this.iconTemplates.find((template) => template.id === DEFAULT_ICON_TEMPLATE);
    const template = this.iconTemplates.find((entry) => entry.id === selectedId) ?? standard;

    if (!template) return undefined;

    // Templates write their fallback either as the name of an icon or as the icon itself.
    return template.icons[key] ?? standard?.icons[key] ?? template.icons[template.fallback_icon] ?? template.fallback_icon;
  }

  // #endregion icons

  // #endregion APPEARANCE

  // #region SOUNDS

  private async initializeSoundSystem(): Promise<void> {
    if (this.isSoundsLoading) return;

    if (this.soundInitialized) {
      // An event may have started or ended, which changes the sounds.
      await this.loadSoundpack(this.currentSoundpack);
      return;
    }

    this.isSoundsLoading = true;
    this.soundError = null;

    try {
      this.audioContext = new AudioContext();
      this.music = new MusicPlayer();

      this.applySoundSettings(this.settings?.appearance?.sound_settings);

      await this.updateAvailableSoundpacks();

      try {
        await this.loadSoundpack(this.currentSoundpack);
      } catch (error) {
        console.warn(`[CustomizationService] Failed to load soundpack "${this.currentSoundpack}", falling back to default:`, error);

        if (this.currentSoundpack !== "default") {
          await this.loadSoundpack("default");
        }
      }

      this.soundInitialized = true;
      console.log("[CustomizationService] Sound system initialized with soundpack:", this.currentSoundpack);
    } catch (error) {
      console.error("[CustomizationService] Failed to initialize sounds:", error);
      this.soundError = `Failed to initialize sounds: ${error}`;
      this.selectedSoundpack = "default";
    } finally {
      this.isSoundsLoading = false;
    }

    // The event may have changed while the sounds were loading.
    await this.reloadEventSounds();
  }

  /** Loads the sounds again if the current event needs others than the ones in use. */
  private async reloadEventSounds(): Promise<void> {
    if (!this.soundInitialized || this.effectiveSoundpack(this.currentSoundpack) === this.requestedSoundpack) return;
    await this.loadSoundpack(this.currentSoundpack);
  }

  private applySoundSettings(soundSettings?: SoundSettings): void {
    this.isSoundEnabled = soundSettings?.enabled ?? true;
    this.isMusicEnabled = soundSettings?.music_enabled ?? true;
    this.masterVolume = (soundSettings?.master_volume ?? 100) / 100;
    this.soundVolume = (soundSettings?.sound_volume ?? 100) / 100;
    this.musicVolume = (soundSettings?.music_volume ?? 50) / 100;
    this.music?.setVolume(this.musicVolume * this.masterVolume);

    // The pack of an event can't be chosen, it only plays during that event.
    const chosen = soundSettings?.selected_soundpack ?? "default";
    this.currentSoundpack = BUILTIN_SOUNDPACKS.some((pack) => pack.event && pack.id === chosen) ? "default" : chosen;
    this.selectedSoundpack = this.currentSoundpack;
  }

  private async updateAvailableSoundpacks(): Promise<void> {
    let custom: string[] = [];

    try {
      custom = (await api.listSoundpacks()).filter((pack) => pack !== "default");
    } catch (error) {
      console.error("[CustomizationService] Failed to list soundpacks:", error);
    }

    this.availableSoundpacks = [
      { name: "default", displayName: "Default", type: "builtin" },
      ...BUILTIN_SOUNDPACKS.filter((pack) => !pack.event).map(({ id, displayName }) => ({ name: id, displayName, type: "builtin" as const })),
      ...custom.map((pack) => ({ name: pack, displayName: pack.charAt(0).toUpperCase() + pack.slice(1), type: "custom" as const })),
    ];
  }

  /**
   * Returns the pack that is really used. During an event, its pack replaces the default one.
   * A pack that the user chose is kept, unless a tester forces an event.
   */
  private effectiveSoundpack(packName: string): string {
    if (packName !== "default" && !this.forcedEvent) return packName;
    return BUILTIN_SOUNDPACKS.find((pack) => pack.event && this.isEvent(pack.event))?.id ?? packName;
  }

  private async loadSoundpackManifest(packName: string): Promise<SoundpackManifest> {
    if (packName === "default") {
      return this.defaultSoundpack;
    }

    try {
      const manifestText = await (await this.loadPackFile(packName, "soundpack.json")).text();
      const parsed = JSON.parse(manifestText) as Partial<SoundpackManifest>;

      if (!parsed.sounds) {
        throw new Error(`soundpack.json missing sounds map for ${packName}`);
      }

      return {
        name: parsed.name ?? packName,
        version: parsed.version,
        author: parsed.author,
        sounds: parsed.sounds,
        music: parsed.music ?? {},
      };
    } catch (error) {
      console.error(`[CustomizationService] Failed to read soundpack manifest for ${packName}:`, error);
      throw error;
    }
  }

  /** Reads a file of a soundpack. Built-in ones are part of the frontend, the others come from the backend. */
  private async loadPackFile(packName: string, file: string): Promise<Blob> {
    const builtin = BUILTIN_SOUNDPACKS.find((pack) => pack.id === packName);

    if (builtin || packName === "default") {
      const response = await fetch(builtin ? `/sounds/packs/${builtin.folder}/${file}` : `/sounds/${file}`);
      if (!response.ok) throw new Error(`${file} of soundpack ${packName} not found: ${response.status}`);
      return response.blob();
    }

    return new Blob([new Uint8Array(await api.loadSoundpackFile(packName, file))]);
  }

  private async loadSound(packName: string, file: string): Promise<AudioBuffer> {
    if (!this.audioContext) throw new Error("AudioContext not initialized");
    return this.audioContext.decodeAudioData(await (await this.loadPackFile(packName, file)).arrayBuffer());
  }

  get sound(): SoundSettings | undefined {
    return this.settings?.appearance?.sound_settings;
  }

  set sound(value: SoundSettings | undefined) {
    if (!this.settings) return;

    this.settings = {
      ...this.settings,
      appearance: {
        ...this.settings.appearance,
        sound_settings: value,
      },
    };

    this.scheduleSave();
  }

  async listSoundpacks() {
    await this.updateAvailableSoundpacks();
    return this.availableSoundpacks.map((pack) => pack.name);
  }

  getSoundpackMetadata(): SoundpackManifest | null {
    return this.soundpackMetadata;
  }

  async loadSoundpack(packName: string): Promise<void> {
    const revision = ++this.soundpackRevision;
    const source = this.effectiveSoundpack(packName);
    this.requestedSoundpack = source;

    try {
      const metadata = await this.loadSoundpackManifest(source);

      // Built-in packs only contain the sounds that differ from the default ones.
      const defaults = source.startsWith("builtin:") ? Object.entries(this.defaultSoundpack.sounds).filter(([key]) => !(key in metadata.sounds)) : [];
      const files = [...defaults.map(([key, file]) => [key, "default", file]), ...Object.entries(metadata.sounds).map(([key, file]) => [key, source, file])];

      const loaded = await Promise.all(
        files.map(async ([key, pack, file]): Promise<[string, AudioBuffer] | null> => {
          try {
            return [key, await this.loadSound(pack, file)];
          } catch (error) {
            console.warn(`[CustomizationService] Failed to load sound ${key}: ${error}`);
            return null;
          }
        }),
      );

      // Another pack was chosen in the meantime.
      if (revision !== this.soundpackRevision) return;

      this.soundBuffers.clear();
      for (const entry of loaded) if (entry) this.soundBuffers.set(...entry);

      this.soundpackMetadata = metadata;
      this.loadedSoundpack = source;
      this.currentSoundpack = packName;
      this.selectedSoundpack = packName;
      this.playPackMusic();

      console.log(`[CustomizationService] Loaded ${this.soundBuffers.size} sounds from ${source}`);
    } catch (error) {
      console.error(`[CustomizationService] Failed to load soundpack ${source}:`, error);
      throw error;
    }
  }

  /** With `optional`, nothing is logged when the current pack does not have the sound. */
  playSound(key: string, options: { volume?: number; loop?: boolean; optional?: boolean } = {}): void {
    if (!this.isSoundEnabled || !this.audioContext) return;

    const buffer = this.soundBuffers.get(key);

    if (!buffer) {
      if (!options.optional) console.warn(`[CustomizationService] Sound not found: ${key}`);
      return;
    }

    try {
      const source = this.audioContext.createBufferSource();
      source.buffer = buffer;

      const gainNode = this.audioContext.createGain();
      const volume = options.volume ?? 1.0;
      gainNode.gain.value = volume * this.soundVolume * this.masterVolume;

      source.connect(gainNode);
      gainNode.connect(this.audioContext.destination);

      if (options.loop) {
        source.loop = true;
      }

      source.start(0);
      console.log(`[CustomizationService] Playing sound: ${key}`);

      if (!options.loop) {
        source.onended = () => {
          source.disconnect();
          gainNode.disconnect();
        };
      }
    } catch (error) {
      console.error(`[CustomizationService] Failed to play sound ${key}:`, error);
    }
  }

  async playBackgroundMusic(playlistKey: string, options: { shuffle?: boolean; loop?: boolean; volume?: number } = {}): Promise<void> {
    if (!this.isMusicEnabled || !this.music || !this.soundpackMetadata) return;

    const playlist = this.soundpackMetadata.music?.[playlistKey];

    if (!playlist || playlist.length === 0) {
      console.warn(`[CustomizationService] Music playlist not found: ${playlistKey}`);
      this.stopBackgroundMusic();
      return;
    }

    const pack = this.loadedSoundpack;
    await this.music.play(playlist, (track) => this.loadPackFile(pack, track), options);
  }

  /** Plays the `menu` music of the current pack, or else its first playlist. */
  private playPackMusic(): void {
    const playlists = this.soundpackMetadata?.music ?? {};
    const key = playlists.menu ? "menu" : Object.keys(playlists)[0];

    if (key) void this.playBackgroundMusic(key, { shuffle: true });
    else this.stopBackgroundMusic();
  }

  stopBackgroundMusic(): void {
    this.music?.stop();
  }

  setMasterVolume(volume: number): void {
    this.masterVolume = Math.max(0, Math.min(100, volume)) / 100;
    this.music?.setVolume(this.musicVolume * this.masterVolume);
  }

  setSoundVolume(volume: number): void {
    this.soundVolume = Math.max(0, Math.min(100, volume)) / 100;
  }

  setMusicVolume(volume: number): void {
    this.musicVolume = Math.max(0, Math.min(100, volume)) / 100;
    this.music?.setVolume(this.musicVolume * this.masterVolume);
  }

  setSoundEnabled(enabled: boolean): void {
    this.isSoundEnabled = enabled;

    if (this.settings?.appearance?.sound_settings) {
      this.settings = {
        ...this.settings,
        appearance: {
          ...this.settings.appearance,
          sound_settings: {
            ...this.settings.appearance.sound_settings,
            enabled,
          },
        },
      };

      this.scheduleSave();
    }
  }

  setMusicEnabled(enabled: boolean): void {
    this.isMusicEnabled = enabled;

    if (this.settings?.appearance?.sound_settings) {
      this.settings = {
        ...this.settings,
        appearance: {
          ...this.settings.appearance,
          sound_settings: {
            ...this.settings.appearance.sound_settings,
            music_enabled: enabled,
          },
        },
      };

      this.scheduleSave();
    }

    if (enabled) this.playPackMusic();
    else this.stopBackgroundMusic();
  }

  async importSoundpackZip(path: string) {
    try {
      const packName = await api.importSoundpackZip(path);
      await this.updateAvailableSoundpacks();
      return packName;
    } catch (error) {
      console.error("[CustomizationService] Failed to import soundpack:", error);
      throw error;
    }
  }

  async openSoundsDirectory() {
    try {
      return await api.openSoundsDirectory();
    } catch (error) {
      console.error("[CustomizationService] Failed to open sounds directory:", error);
      throw error;
    }
  }

  // #endregion SOUNDS

  /**
   * Clean up service-owned resources.
   */
  async destroy() {
    this.stopWatchingEvents?.();
    this.stopWatchingEvents = null;

    if (this.saveTimer) {
      clearTimeout(this.saveTimer);
      this.saveTimer = undefined;
    }

    // Invalidate outstanding CSS requests.
    this.cssThemeRevision++;
    this.removeCustomCSS("Service destroy");

    this.music?.destroy();
    this.music = null;

    if (this.audioContext) {
      try {
        await this.audioContext.close();
      } catch (error) {
        console.warn("[CustomizationService] Error closing AudioContext:", error);
      }

      this.audioContext = null;
    }

    this.soundBuffers.clear();
    this.soundpackMetadata = null;
    this.soundInitialized = false;
    this.currentSoundpack = "default";
    this.loadedSoundpack = "default";
    this.requestedSoundpack = "default";
    this.selectedSoundpack = "default";
    this.availableSoundpacks = [];
    this.isSoundsLoading = false;
    this.soundError = null;
    this.isSoundEnabled = true;
    this.isMusicEnabled = true;

    this.iconTemplates = [];
    this.selectedIconTemplate = null;
    this.cssThemes = [];
    this.selectedCssTheme = null;
    this.cssThemeError = null;

    this.settings = null;
    this.loading = false;
    this.saving = false;
  }
}
