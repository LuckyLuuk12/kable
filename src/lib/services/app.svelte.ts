import { api } from "#lib";
import type { ModalInstance, ModalOptions } from "#lib/utils/modal.js";
import type { Component } from "svelte";
import { ActivityService } from "./activity.svelte";
import { AuthService } from "./auth.svelte";
import { CacheService } from "./cache.svelte";
import { CustomizationService } from "./customization.svelte";
import { DiscordService } from "./discord.svelte";
import { EventsService } from "./events.svelte";
import { LauncherService } from "./launcher.svelte";
import { LogsService } from "./logs.svelte";
import { NotificationService } from "./notification.svelte";
import { ProfilesService } from "./profiles.svelte";
import { ProjectsService } from "./projects.svelte";
import { SkinsService } from "./skins.svelte";
import { SymlinkService } from "./symlink.svelte";
import { UpdaterService } from "./updater.svelte";
import { WorldsService } from "./worlds.svelte";

// type ModalInstance = {
//   id: string;
//   component: Component;
//   props: Record<string, unknown>;
//   resolve: (value: unknown) => void;
// };

export interface Service {
  init(): Promise<void> | void;
  restart?(): Promise<void> | void;
  destroy(): Promise<void> | void;
}

export class AppService {
  notificationService = new NotificationService();
  activityService = new ActivityService();
  authService = new AuthService();
  customizationService = new CustomizationService();
  discordService = new DiscordService();
  logsService = new LogsService();
  launcherService = new LauncherService();
  launcherEventsService = new EventsService(this);
  profilesService = new ProfilesService();
  projectsService = new ProjectsService();
  updaterService = new UpdaterService();
  worldsService = new WorldsService();
  skinsService = new SkinsService();
  symlinkService = new SymlinkService();
  cacheService = new CacheService();

  /// ! note that the order of services here matters, as some services depend on others being initialized first
  get services(): Service[] {
    return [
      this.notificationService,
      this.activityService,
      this.customizationService,
      this.updaterService,
      this.authService,
      this.logsService,
      this.launcherEventsService,
      this.discordService,
      this.launcherService,
      this.profilesService,
      this.projectsService,
      this.worldsService,
      this.skinsService,
      this.symlinkService,
      this.cacheService,
    ];
  }

  constructor() {
    console.log("Creating AppService...");
  }

  private initPromise: Promise<void> | null = null;

  async initAll() {
    if (this.initPromise) {
      return this.initPromise;
    }

    this.initPromise = this.initialize();

    try {
      await this.initPromise;
    } catch (error) {
      this.initPromise = null;
      throw error;
    }
  }

  private async initialize() {
    console.log("[AppService] Initializing all services...");

    for (const service of this.services) {
      await service.init();
    }

    console.log("[AppService] All services initialized.");
  }

  async destroyAll() {
    for (const s of this.services) {
      await s.destroy();
    }
  }

  async restartAll() {
    for (const s of this.services) {
      if (s.restart) {
        await s.restart();
        continue;
      }
      await s.destroy();
      await s.init();
    }
  }

  async isDev(): Promise<boolean> {
    try {
      const result = await api.isDev();
      return result;
    } catch (e) {
      console.error("API call failed: `await api.isDev();`", e);
      return false;
    }
  }

  // ? We also put some "app generic" api methods here like opening urls, etc. that are not specific to any service
  async openUrl(url: string) {
    try {
      await api.openUrl(url);
    } catch (e) {
      console.error("API call failed: `await api.openUrl(url);`", e);
    }
  }

  async openFile(filePath: string) {
    try {
      await api.openPath(filePath);
    } catch (e) {
      console.error("API call failed: `await api.openPath(filePath);`", e);
    }
  }
  /// Returns the maximum RAM available on the system in megabytes.
  async getMaxRam(): Promise<number> {
    try {
      const maxRam = await api.getMaxRam();
      console.log("[AppService] Max RAM:", maxRam);
      return maxRam;
    } catch (e) {
      console.error("API call failed: `await api.getMaxRam();`", e);
      return 0;
    }
  }

  // #region Modal
  public readonly stack = $state<ModalInstance[]>([]);

  public show<TResult = void, TProps extends Record<string, unknown> = Record<string, unknown>>(
    component: Component<TProps>,
    props: TProps = {} as TProps,
    { isPersistent = false }: ModalOptions = {},
  ): Promise<TResult> {
    return new Promise<TResult>((resolve) => {
      this.stack.push({
        id: crypto.randomUUID(),
        component,
        props,
        isPersistent,
        resolve: resolve as (value: unknown) => void,
      });
    });
  }

  public resolve<TResult>(id: string, value: TResult): void {
    const index = this.stack.findIndex((m) => m.id === id);

    if (index === -1) {
      return;
    }

    this.stack[index].resolve(value);
    this.stack.splice(index, 1);
  }

  public dismiss(id: string): void {
    this.resolve(id, undefined);
  }

  public dismissTop(): void {
    const top = this.stack.at(-1);

    if (top) {
      this.dismiss(top.id);
    }
  }

  public clear(): void {
    while (this.stack.length > 0) {
      this.dismissTop();
    }
  }
  // #endregion Modal
}

let app: AppService;

if (import.meta.hot?.data.app) {
  app = import.meta.hot.data.app;
} else {
  app = new AppService();
  // eslint-disable-next-line @typescript-eslint/no-unused-expressions
  import.meta.hot && (import.meta.hot.data.app = app);
}

if (import.meta.hot) {
  import.meta.hot.accept(() => {
    queueMicrotask(async () => {
      await app.restartAll();
    });
  });
}

export { app };
