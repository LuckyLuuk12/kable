import { api, error, GameActionModal, info, warn, type KableProfile, type OnGameAction } from "#lib";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { AppService, Service } from "./app.svelte";

type GameActionChoice = { label: string; action: OnGameAction };

type GameTrigger = "launch" | "close" | "crash";

/** A crash sooner than this after launch is not restarted automatically, to avoid a crash loop. */
const MIN_RUNTIME_FOR_AUTO_RESTART_MS = 30_000;

type RunningGame = { profile: KableProfile; launchedAt: number };

type GameActionPrompt = { title: string; message: string; choices: GameActionChoice[] };

type GameLaunchedPayload = {
  runtimeId: string;
  profile: KableProfile;
};

type GameProcessEventPayload = {
  runtimeId: string;
  type: string;
  data?: { exitCode?: number };
};

/**
 * Applies the "On Game Launch / Close / Crash" settings when the backend reports
 * a game launch (`game-launched`) or exit (`game-process-event` of type `exit`).
 */
export class EventsService implements Service {
  private initialized = false;
  private unlisteners: UnlistenFn[] = [];

  /** Profiles of running games by runtime ID, needed to restart a game after it exits. */
  // Not rendered anywhere, so it does not need to be reactive.
  // eslint-disable-next-line svelte/prefer-svelte-reactivity
  private runningGames = new Map<string, RunningGame>();

  constructor(private app: AppService) {}

  async init() {
    if (this.initialized) return;
    this.initialized = true;

    try {
      this.unlisteners.push(
        await listen<GameLaunchedPayload>("game-launched", (event) => {
          void this.handleGameLaunched(event.payload);
        }),
        await listen<GameProcessEventPayload>("game-process-event", (event) => {
          if (event.payload.type === "exit") {
            void this.handleGameExited(event.payload);
          }
        }),
      );
    } catch (cause) {
      await this.destroy();
      throw cause;
    }
  }

  private async handleGameLaunched(payload: GameLaunchedPayload) {
    this.runningGames.set(payload.runtimeId, { profile: payload.profile, launchedAt: Date.now() });

    const action = this.app.customizationService.settings?.general?.on_game_launch ?? "nothing";

    await this.run("launch", action, payload.runtimeId, payload.profile);
  }

  private async handleGameExited(payload: GameProcessEventPayload) {
    const game = this.runningGames.get(payload.runtimeId);
    this.runningGames.delete(payload.runtimeId);

    const profile = game?.profile ?? null;

    const exitCode = payload.data?.exitCode ?? -1;
    const crashed = exitCode !== 0;

    const general = this.app.customizationService.settings?.general;
    let action = (crashed ? general?.on_game_crash : general?.on_game_close) ?? "nothing";

    if (crashed && action === "restart" && game && Date.now() - game.launchedAt < MIN_RUNTIME_FOR_AUTO_RESTART_MS) {
      warn("[EventsService] Game crashed shortly after launch; not restarting automatically.");
      this.app.notificationService.warning("The game crashed right after launching, so it was not restarted automatically.");
      action = { open: "logs" };
    }

    await this.run(crashed ? "crash" : "close", action, payload.runtimeId, profile, exitCode);
  }

  private async run(trigger: GameTrigger, action: OnGameAction, runtimeId: string, profile: KableProfile | null, exitCode?: number) {
    try {
      if (action === "ask") {
        // The window may be minimized or in the tray; the question must be visible.
        await this.restoreWindow();

        const chosen = await this.ask(trigger, profile, exitCode);
        if (chosen === undefined || chosen === "ask") return;

        action = chosen;
      }

      await this.perform(trigger, action, runtimeId, profile);
    } catch (cause) {
      error(`[EventsService] Failed to apply on-game-${trigger} action:`, cause);
    }
  }

  private async perform(trigger: GameTrigger, action: OnGameAction, runtimeId: string, profile: KableProfile | null) {
    if (typeof action === "object") {
      await this.restoreWindow();
      await this.openPage(action.open, runtimeId);
      return;
    }

    switch (action) {
      case "nothing":
      case "ask":
        return;

      case "minimize":
        await getCurrentWindow().minimize();
        return;

      case "minimize_to_tray":
        try {
          await api.minimizeToTray();
        } catch (cause) {
          // Fall back to a regular minimize so the action still has an effect.
          warn("[EventsService] Failed to minimize to tray, minimizing instead:", cause);
          await getCurrentWindow().minimize();
        }
        return;

      case "exit":
        if (trigger === "launch") {
          info("[EventsService] Closing Kable after game launch; play time for this session will not be recorded.");
        }

        // Closing the main window runs the regular shutdown handler.
        await getCurrentWindow().close();
        return;

      case "restart":
        if (trigger === "launch") return;

        if (!profile) {
          warn("[EventsService] Cannot restart the game: its profile is unknown.");
          return;
        }

        await this.app.launcherService.launch(profile);
        return;
    }
  }

  private async openPage(page: string, runtimeId: string) {
    const { goto } = await import("$app/navigation");

    switch (page) {
      case "logs":
      case "open_logs":
        await goto(`/logs?instance=${encodeURIComponent(runtimeId)}`);
        return;

      case "home":
      case "open_home":
        await goto("/");
        return;

      default:
        await goto(`/${page.replace(/^\/+/, "")}`);
    }
  }

  private async restoreWindow() {
    try {
      await api.restoreFromTray();
    } catch (cause) {
      warn("[EventsService] Failed to restore the main window:", cause);
    }
  }

  private ask(trigger: GameTrigger, profile: KableProfile | null, exitCode?: number): Promise<OnGameAction | undefined> {
    const name = profile ? `"${profile.metadata.name}"` : "The game";

    const prompts: Record<GameTrigger, GameActionPrompt> = {
      launch: {
        title: "Game launched",
        message: `${name} is starting. What should Kable do?`,
        choices: [
          { label: "Keep open", action: "nothing" },
          { label: "Open logs", action: { open: "logs" } },
          { label: "Minimize", action: "minimize" },
          { label: "Minimize to tray", action: "minimize_to_tray" },
          { label: "Close Kable", action: "exit" },
        ],
      },
      close: {
        title: "Game closed",
        message: `${name} was closed. What should Kable do?`,
        choices: [
          { label: "Keep open", action: "nothing" },
          { label: "Open logs", action: { open: "logs" } },
          { label: "Go home", action: { open: "home" } },
          { label: "Play again", action: "restart" },
          { label: "Close Kable", action: "exit" },
        ],
      },
      crash: {
        title: "Game crashed",
        message: `${name} exited unexpectedly (exit code ${exitCode ?? "unknown"}). What should Kable do?`,
        choices: [
          { label: "Open logs", action: { open: "logs" } },
          { label: "Restart game", action: "restart" },
          { label: "Keep open", action: "nothing" },
          { label: "Close Kable", action: "exit" },
        ],
      },
    };

    return this.app.show<OnGameAction | undefined, GameActionPrompt>(GameActionModal, prompts[trigger]);
  }

  async destroy() {
    for (const unlisten of this.unlisteners) {
      unlisten();
    }

    this.unlisteners = [];
    this.runningGames.clear();
    this.initialized = false;
  }
}
