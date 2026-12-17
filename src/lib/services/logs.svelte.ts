import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { SvelteMap } from "svelte/reactivity";
import type { FrontendLog, LogFilter, LogInstance, LogLevelKind, LogPage } from "../api";
import { api } from "../wrapped_api";
import type { Service } from "./app.svelte";

export type LogLevel = LogLevelKind;
export type { LogEntry, LogInstance, LogInstanceStatus, LogSearchMode } from "../api";

type LogsUpdatedPayload = {
  launcher: boolean;
  instances: string[];
  instanceList: boolean;
};

const MAX_LOG_MESSAGE_CHARS = 16_384;
const FLUSH_INTERVAL_MS = 250;
const MAX_QUEUED_FRONTEND_LOGS = 2_000;

/**
 * Thin client for the backend log store.
 *
 * Logs are stored and filtered in Rust. This service only keeps the instance list
 * (rendered as tabs) and per-stream revision counters that tell views to refetch
 * the rows they display.
 */
export class LogsService implements Service {
  instances = $state<LogInstance[]>([]);

  private launcherRevision = $state(0);
  private instanceRevisions = new SvelteMap<string, number>();

  private listeners: UnlistenFn[] = [];
  private initialized = false;

  async init(): Promise<void> {
    if (this.initialized) return;
    this.initialized = true;

    try {
      this.listeners.push(
        await listen<LogsUpdatedPayload>("logs-updated", (event) => {
          this.handleLogsUpdated(event.payload);
        }),
      );

      startFrontendLogFlushing();
      await this.refreshInstances();
    } catch (cause) {
      this.destroy();
      throw cause;
    }
  }

  destroy(): void {
    for (const unlisten of this.listeners) {
      unlisten();
    }

    this.listeners = [];
    this.instances = [];
    this.instanceRevisions.clear();
    this.initialized = false;
  }

  /** Reactive counter that changes whenever the given stream (null = launcher) changes. */
  revision(instanceId: string | null): number {
    return instanceId === null ? this.launcherRevision : (this.instanceRevisions.get(instanceId) ?? 0);
  }

  isInstanceActive(instance: LogInstance): boolean {
    return instance.status === "launching" || instance.status === "running";
  }

  getInstance(instanceId: string): LogInstance | undefined {
    return this.instances.find((instance) => instance.id === instanceId);
  }

  query(filter: LogFilter, offset: number, limit: number): Promise<LogPage> {
    return api.queryLogs(filter, offset, limit);
  }

  text(filter: LogFilter): Promise<string> {
    return api.getLogsText(filter);
  }

  async clearLogs(instanceId: string | null): Promise<void> {
    try {
      await api.clearLogs(instanceId);
    } catch (cause) {
      console.error("[LogsService] Failed to clear logs:", cause);
    }
  }

  async closeInstance(instanceId: string): Promise<boolean> {
    try {
      const closed = await api.closeLogInstance(instanceId);

      if (closed) {
        this.instances = this.instances.filter((instance) => instance.id !== instanceId);
      }

      return closed;
    } catch (cause) {
      console.error("[LogsService] Failed to close log instance:", cause);
      return false;
    }
  }

  async closeFinishedInstances(): Promise<void> {
    try {
      await api.closeFinishedLogInstances();
      this.instances = this.instances.filter((instance) => this.isInstanceActive(instance));
    } catch (cause) {
      console.error("[LogsService] Failed to close finished log instances:", cause);
    }
  }

  private handleLogsUpdated(payload: LogsUpdatedPayload): void {
    if (payload.launcher) {
      this.launcherRevision++;
    }

    for (const id of payload.instances) {
      this.instanceRevisions.set(id, (this.instanceRevisions.get(id) ?? 0) + 1);
    }

    if (payload.instanceList) {
      void this.refreshInstances();
    }
  }

  private async refreshInstances(): Promise<void> {
    try {
      const instances = await api.listLogInstances();
      this.instances = instances;

      // Drop revision counters of instances that no longer exist.
      for (const id of [...this.instanceRevisions.keys()]) {
        if (!instances.some((instance) => instance.id === id)) {
          this.instanceRevisions.delete(id);
        }
      }
    } catch (cause) {
      // Not logged through the store: that could recurse if the backend is failing.
      console.error("[LogsService] Failed to list log instances:", cause);
    }
  }
}

// #region frontend logging

type ConsoleLogMethod = "log" | "info" | "warn" | "error" | "debug";

let queue: FrontendLog[] = [];
let flushTimer: ReturnType<typeof setInterval> | undefined;
let flushing = false;

function startFrontendLogFlushing(): void {
  flushTimer ??= setInterval(() => void flushFrontendLogs(), FLUSH_INTERVAL_MS);
}

/** Sends queued frontend logs to the backend store in one call. */
async function flushFrontendLogs(): Promise<void> {
  if (flushing || queue.length === 0) return;

  flushing = true;
  const batch = queue;
  queue = [];

  try {
    await api.appendFrontendLogs(batch);
  } catch (cause) {
    console.error("[logs] Failed to send frontend logs to the backend:", cause);
  } finally {
    flushing = false;
  }
}

function formatConsoleArgument(value: unknown): string {
  if (typeof value === "string") return value;
  if (value instanceof Error) return value.stack ?? value.message;
  if (typeof value === "bigint") return `${value}n`;
  if (value === undefined) return "undefined";
  if (value === null) return "null";

  try {
    const serialized = JSON.stringify(value, (_key, nested: unknown) => (typeof nested === "bigint" ? `${nested}n` : nested));
    return serialized === undefined ? String(value) : serialized;
  } catch {
    return String(value);
  }
}

function writeConsoleLog(method: ConsoleLogMethod, args: unknown[], instanceId: string | null = null): void {
  const message = args.map(formatConsoleArgument).join(" ").slice(0, MAX_LOG_MESSAGE_CHARS);
  const level: LogLevel = method === "error" ? "error" : method === "warn" ? "warn" : method === "debug" ? "debug" : "info";

  // Bounded so a broken backend connection cannot grow the queue forever.
  if (queue.length < MAX_QUEUED_FRONTEND_LOGS) {
    queue.push({ level, message, timestamp: Date.now(), instanceId });
  }

  console[method](...args);
}

export function log(...args: unknown[]): void {
  writeConsoleLog("log", args);
}

export function info(...args: unknown[]): void {
  writeConsoleLog("info", args);
}

export function warn(...args: unknown[]): void {
  writeConsoleLog("warn", args);
}

export function error(...args: unknown[]): void {
  writeConsoleLog("error", args);
}

export function debug(...args: unknown[]): void {
  writeConsoleLog("debug", args);
}

export function instanceLog(instanceId: string, ...args: unknown[]): void {
  writeConsoleLog("log", args, instanceId);
}

export function instanceInfo(instanceId: string, ...args: unknown[]): void {
  writeConsoleLog("info", args, instanceId);
}

export function instanceWarn(instanceId: string, ...args: unknown[]): void {
  writeConsoleLog("warn", args, instanceId);
}

export function instanceError(instanceId: string, ...args: unknown[]): void {
  writeConsoleLog("error", args, instanceId);
}

export function instanceDebug(instanceId: string, ...args: unknown[]): void {
  writeConsoleLog("debug", args, instanceId);
}

// #endregion
