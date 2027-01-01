import { api, error } from "#lib";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { Activity } from "../api";
import type { Service } from "./app.svelte";

/**
 * Mirrors the backend's list of activities: operations the user started, such as
 * launching a profile, with their progress. All tracking happens in Rust.
 */
export class ActivityService implements Service {
  /** Newest first, including recently finished activities. */
  activities = $state.raw<Activity[]>([]);

  running = $derived(this.activities.filter((activity) => activity.state === "running"));

  /** The average progress of the running activities, or null while none can be measured. */
  progress = $derived.by(() => {
    const known = this.running.map((activity) => activity.progress).filter((progress) => progress !== null);

    return known.length > 0 ? known.reduce((sum, progress) => sum + progress, 0) / known.length : null;
  });

  private unlisten: UnlistenFn | null = null;
  private initialized = false;

  async init() {
    if (this.initialized) return;
    this.initialized = true;

    try {
      this.unlisten = await listen<Activity[]>("activities-updated", (event) => {
        this.activities = event.payload;
      });

      // Activities may have started before this page was loaded.
      this.activities = await api.listActivities();
    } catch (cause) {
      this.destroy();
      throw cause;
    }
  }

  destroy() {
    this.unlisten?.();
    this.unlisten = null;
    this.activities = [];
    this.initialized = false;
  }

  async clearFinished() {
    try {
      await api.clearFinishedActivities();
    } catch (cause) {
      error("Failed to clear finished activities:", cause);
    }
  }
}
