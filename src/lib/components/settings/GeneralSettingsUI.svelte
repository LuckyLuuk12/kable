<!-- @component
GeneralSettingsUI - General launcher settings panel

Core launcher configuration including all fields of:
```
export type GeneralSettings = {
  java_path?: string | null;
  game_directory?: string | null;
  on_game_close?: OnGameAction;
  on_game_crash?: OnGameAction;
  on_game_launch?: OnGameAction;
  update_mode?: UpdateMode;
  update_detection?: UpdateDetection;
  update_notification_style?: UpdateNotificationStyle;
};
```

@example
```svelte
◄GeneralSettingsUI /►
```
-->
<script lang="ts">
import { AutoUpdater, app, warn, type GeneralSettings, type OnGameAction, type UpdateDetection, type UpdateMode, type UpdateNotificationStyle } from "#lib";
import { onMount } from "svelte";

let isWideScreen = $state(true);
let detectedJavaPath = $state("");

function checkScreen() {
  isWideScreen = window.innerWidth >= 700;
}

function updateSetting<K extends keyof GeneralSettings>(field: K, value: GeneralSettings[K]) {
  const general = app.customizationService.settings?.general;
  if (!general) return;

  app.customizationService.settings!.general = {
    ...general,
    [field]: value,
  };

  app.customizationService.scheduleSave();
}

function getActionValue(event: Event): OnGameAction {
  const value = (event.currentTarget as HTMLSelectElement).value;

  switch (value) {
    case "ask":
    case "exit":
    case "minimize":
    case "minimize_to_tray":
    case "nothing":
    case "restart":
      return value;
    default:
      return { open: value };
  }
}

/** The `<select>`/radio value for an action: page name for `{ open }`, otherwise the action itself. */
function actionKey(action: OnGameAction | undefined): string {
  if (action === undefined) return "nothing";
  // Older settings stored page names with an "open_" prefix.
  return typeof action === "object" ? action.open.replace(/^open_/, "") : action;
}

function getUpdateDetectionValue(event: Event): UpdateDetection {
  const value = (event.currentTarget as HTMLSelectElement).value;

  switch (value) {
    case "on_startup":
    case "on_close":
    case "manual":
      return value;
    default:
      return "manual";
  }
}

function getUpdateModeValue(event: Event): UpdateMode {
  return (event.currentTarget as HTMLSelectElement).value as UpdateMode;
}

function getUpdateNotificationStyleValue(event: Event): UpdateNotificationStyle {
  return (event.currentTarget as HTMLSelectElement).value as UpdateNotificationStyle;
}

onMount(() => {
  checkScreen();
  window.addEventListener("resize", checkScreen);

  app.launcherService
    .autoDetectJava()
    .then((path) => {
      detectedJavaPath = path;
    })
    .catch((error) => {
      warn("Failed to auto-detect Java:", error);
      detectedJavaPath = "Java not found";
    });

  return () => window.removeEventListener("resize", checkScreen);
});
</script>

<div class="settings-tab">
  <h2>General Settings</h2>
  <p>Configure general settings for the application.</p>

  <form>
    <div class="setting-item">
      <div class="setting-info">
        <label for="java-path">Java Path</label>
        <p class="setting-description">Path to the Java executable</p>
      </div>
      <div class="setting-control">
        <input
          type="text"
          id="java-path"
          value={app.customizationService.settings?.general?.java_path ?? ""}
          placeholder={detectedJavaPath || "Path to Java executable"}
          onchange={(event) => updateSetting("java_path", (event.currentTarget as HTMLInputElement).value || null)}
        />
      </div>
    </div>

    <div class="setting-item">
      <div class="setting-info">
        <label for="game-directory">Game Directory</label>
        <p class="setting-description">Path to your .minecraft folder. Kable's own data stays in the default one.</p>
      </div>
      <div class="setting-control">
        <input
          type="text"
          id="game-directory"
          value={app.customizationService.settings?.general?.game_directory ?? ""}
          placeholder="C:/Users/user/AppData/Roaming/.minecraft"
          onchange={(event) => updateSetting("game_directory", (event.currentTarget as HTMLInputElement).value || null)}
        />
      </div>
    </div>

    <div class="setting-item">
      <div class="setting-info">
        <label for="on-game-close">On Game Close</label>
        <p class="setting-description">What should happen when the game closes?</p>
      </div>

      <div class="setting-control">
        {#if isWideScreen}
          <div class="radio-group">
            <label>
              <input
                type="radio"
                name="on-game-close"
                checked={actionKey(app.customizationService.settings?.general?.on_game_close) === "logs"}
                onchange={(event) => updateSetting("on_game_close", getActionValue(event))}
                value="logs"
              />
              Open Logs
            </label>

            <label>
              <input
                type="radio"
                name="on-game-close"
                checked={actionKey(app.customizationService.settings?.general?.on_game_close) === "home"}
                onchange={(event) => updateSetting("on_game_close", getActionValue(event))}
                value="home"
              />
              Open Home
            </label>

            <label>
              <input
                type="radio"
                name="on-game-close"
                checked={app.customizationService.settings?.general?.on_game_close === "exit"}
                onchange={(event) => updateSetting("on_game_close", getActionValue(event))}
                value="exit"
              />
              Exit Application
            </label>

            <label>
              <input
                type="radio"
                name="on-game-close"
                checked={app.customizationService.settings?.general?.on_game_close === "minimize"}
                onchange={(event) => updateSetting("on_game_close", getActionValue(event))}
                value="minimize"
              />
              Minimize
            </label>

            <label>
              <input
                type="radio"
                name="on-game-close"
                checked={app.customizationService.settings?.general?.on_game_close === "minimize_to_tray"}
                onchange={(event) => updateSetting("on_game_close", getActionValue(event))}
                value="minimize_to_tray"
              />
              Minimize to Tray
            </label>

            <label>
              <input
                type="radio"
                name="on-game-close"
                checked={app.customizationService.settings?.general?.on_game_close === "nothing"}
                onchange={(event) => updateSetting("on_game_close", getActionValue(event))}
                value="nothing"
              />
              Do Nothing
            </label>

            <label>
              <input
                type="radio"
                name="on-game-close"
                checked={app.customizationService.settings?.general?.on_game_close === "ask"}
                onchange={(event) => updateSetting("on_game_close", getActionValue(event))}
                value="ask"
              />
              Ask
            </label>
          </div>
        {:else}
          <select
            id="on-game-close"
            value={actionKey(app.customizationService.settings?.general?.on_game_close)}
            onchange={(event) => updateSetting("on_game_close", getActionValue(event))}
          >
            <option value="logs">Open Logs</option>
            <option value="home">Open Home</option>
            <option value="exit">Exit Application</option>
            <option value="minimize">Minimize</option>
            <option value="minimize_to_tray">Minimize to Tray</option>
            <option value="nothing">Do Nothing</option>
            <option value="ask">Ask</option>
          </select>
        {/if}
      </div>
    </div>

    <div class="setting-item">
      <div class="setting-info">
        <label for="">On Game Crash</label>
        <p class="setting-description">What should happen when the game crashes?</p>
      </div>

      <div class="setting-control">
        {#if isWideScreen}
          <div class="radio-group">
            <label>
              <input
                type="radio"
                name="on-game-crash"
                checked={app.customizationService.settings?.general?.on_game_crash === "restart"}
                onchange={(event) => updateSetting("on_game_crash", getActionValue(event))}
                value="restart"
              />
              Restart Game
            </label>

            <label>
              <input
                type="radio"
                name="on-game-crash"
                checked={actionKey(app.customizationService.settings?.general?.on_game_crash) === "logs"}
                onchange={(event) => updateSetting("on_game_crash", getActionValue(event))}
                value="logs"
              />
              Open Logs
            </label>

            <label>
              <input
                type="radio"
                name="on-game-crash"
                checked={actionKey(app.customizationService.settings?.general?.on_game_crash) === "home"}
                onchange={(event) => updateSetting("on_game_crash", getActionValue(event))}
                value="home"
              />
              Open Home
            </label>

            <label>
              <input
                type="radio"
                name="on-game-crash"
                checked={app.customizationService.settings?.general?.on_game_crash === "exit"}
                onchange={(event) => updateSetting("on_game_crash", getActionValue(event))}
                value="exit"
              />
              Exit Application
            </label>

            <label>
              <input
                type="radio"
                name="on-game-crash"
                checked={app.customizationService.settings?.general?.on_game_crash === "minimize"}
                onchange={(event) => updateSetting("on_game_crash", getActionValue(event))}
                value="minimize"
              />
              Minimize
            </label>

            <label>
              <input
                type="radio"
                name="on-game-crash"
                checked={app.customizationService.settings?.general?.on_game_crash === "minimize_to_tray"}
                onchange={(event) => updateSetting("on_game_crash", getActionValue(event))}
                value="minimize_to_tray"
              />
              Minimize to Tray
            </label>

            <label>
              <input
                type="radio"
                name="on-game-crash"
                checked={app.customizationService.settings?.general?.on_game_crash === "nothing"}
                onchange={(event) => updateSetting("on_game_crash", getActionValue(event))}
                value="nothing"
              />
              Do Nothing
            </label>

            <label>
              <input
                type="radio"
                name="on-game-crash"
                checked={app.customizationService.settings?.general?.on_game_crash === "ask"}
                onchange={(event) => updateSetting("on_game_crash", getActionValue(event))}
                value="ask"
              />
              Ask
            </label>
          </div>
        {:else}
          <select
            id="on-game-crash"
            value={actionKey(app.customizationService.settings?.general?.on_game_crash)}
            onchange={(event) => updateSetting("on_game_crash", getActionValue(event))}
          >
            <option value="restart">Restart Game</option>
            <option value="logs">Open Logs</option>
            <option value="home">Open Home</option>
            <option value="exit">Exit Application</option>
            <option value="minimize">Minimize</option>
            <option value="minimize_to_tray">Minimize to Tray</option>
            <option value="nothing">Do Nothing</option>
            <option value="ask">Ask</option>
          </select>
        {/if}
      </div>
    </div>

    <div class="setting-item">
      <div class="setting-info">
        <!-- svelte-ignore a11y_label_has_associated_control -->
        <label>On Game Launch</label>
        <p class="setting-description">What should happen when the game launches?</p>
      </div>

      <div class="setting-control">
        {#if isWideScreen}
          <div class="radio-group">
            <label>
              <input
                type="radio"
                name="on-game-launch"
                checked={app.customizationService.settings?.general?.on_game_launch === "nothing"}
                onchange={(event) => updateSetting("on_game_launch", getActionValue(event))}
                value="nothing"
              />
              Keep Application Open
            </label>

            <label>
              <input
                type="radio"
                name="on-game-launch"
                checked={app.customizationService.settings?.general?.on_game_launch === "exit"}
                onchange={(event) => updateSetting("on_game_launch", getActionValue(event))}
                value="exit"
              />
              Exit Application
            </label>

            <label>
              <input
                type="radio"
                name="on-game-launch"
                checked={actionKey(app.customizationService.settings?.general?.on_game_launch) === "logs"}
                onchange={(event) => updateSetting("on_game_launch", getActionValue(event))}
                value="logs"
              />
              Open Logs
            </label>

            <label>
              <input
                type="radio"
                name="on-game-launch"
                checked={app.customizationService.settings?.general?.on_game_launch === "minimize"}
                onchange={(event) => updateSetting("on_game_launch", getActionValue(event))}
                value="minimize"
              />
              Minimize
            </label>

            <label>
              <input
                type="radio"
                name="on-game-launch"
                checked={app.customizationService.settings?.general?.on_game_launch === "minimize_to_tray"}
                onchange={(event) => updateSetting("on_game_launch", getActionValue(event))}
                value="minimize_to_tray"
              />
              Minimize to Tray
            </label>

            <label>
              <input
                type="radio"
                name="on-game-launch"
                checked={app.customizationService.settings?.general?.on_game_launch === "ask"}
                onchange={(event) => updateSetting("on_game_launch", getActionValue(event))}
                value="ask"
              />
              Ask
            </label>
          </div>
        {:else}
          <select
            id="on-game-launch"
            value={actionKey(app.customizationService.settings?.general?.on_game_launch)}
            onchange={(event) => updateSetting("on_game_launch", getActionValue(event))}
          >
            <option value="nothing">Keep Application Open</option>
            <option value="exit">Exit Application</option>
            <option value="logs">Open Logs</option>
            <option value="minimize">Minimize</option>
            <option value="minimize_to_tray">Minimize to Tray</option>
            <option value="ask">Ask</option>
          </select>
        {/if}
      </div>
    </div>

    <div class="setting-item">
      <div class="setting-info">
        <label for="update-detection">Update Detection</label>
        <p class="setting-description">When should the launcher check for updates?</p>
      </div>

      <div class="setting-control">
        <select
          id="update-detection"
          value={typeof app.customizationService.settings?.general?.update_detection === "string"
            ? app.customizationService.settings?.general.update_detection
            : "manual"}
          onchange={(event) => updateSetting("update_detection", getUpdateDetectionValue(event))}
        >
          <option value="manual">Manual</option>
          <option value="on_startup">On Startup</option>
          <option value="on_close">On Close</option>
        </select>
      </div>
    </div>

    <div class="setting-item">
      <div class="setting-info">
        <label for="update-mode">Update Mode</label>
        <p class="setting-description">Choose how updates should be applied: install automatically, manually handle updates, or ask for confirmation.</p>
      </div>

      <div class="setting-control">
        <select
          id="update-mode"
          value={app.customizationService.settings?.general?.update_mode ?? "manual"}
          onchange={(event) => updateSetting("update_mode", getUpdateModeValue(event))}
        >
          <option value="automatic">Automatic</option>
          <option value="manual">Manually</option>
          <option value="on_confirm">Update on Confirm</option>
        </select>
      </div>
    </div>

    <div class="setting-item">
      <div class="setting-info">
        <label for="update-notification-style">Update Notification Style</label>
        <p class="setting-description">Choose how update notifications are displayed.</p>
      </div>

      <div class="setting-control">
        <select
          id="update-notification-style"
          value={app.customizationService.settings?.general?.update_notification_style ?? "notification"}
          onchange={(event) => updateSetting("update_notification_style", getUpdateNotificationStyleValue(event))}
        >
          <option value="notification">Notification Toast</option>
          <option value="modal">Modal Dialog</option>
        </select>
      </div>
    </div>
  </form>

  <AutoUpdater />
</div>

<!-- svelte-ignore css_unused_selector -->
<style lang="scss">
.settings-tab {
  width: 100%;

  display: flex;
  flex-direction: column;
  gap: $space-xl;

  padding: $space-2xl $space-2xl;
  margin-bottom: $space-2xl;

  background: $color-surface-1;
  border: 1px solid $color-border-muted;
  border-radius: $radius-2xl;
  box-shadow: $shadows-2;
}

.settings-tab h2 {
  margin: 0;

  color: $color-text;
  font-size: $font-2xl;
  font-weight: 600;
  line-height: $font-line-tight;
  letter-spacing: $font-tracking-wide;

  background: linear-gradient(to right, $color-accent, $color-accent-secondary);
  background-clip: text;
  -webkit-background-clip: text;
  -webkit-text-fill-color: transparent;
}

.settings-tab > p {
  margin: calc(-1 * $space-lg) 0 0;

  color: $color-text-muted;
  font-size: $font-md;
  line-height: $font-line-normal;
}

form {
  display: flex;
  flex-direction: column;
  gap: 0;
}

.setting-item {
  display: flex;
  align-items: center;
  gap: $space-2xl;

  min-width: 0;
  padding: $space-lg 0;

  border-bottom: 1px solid $color-border-muted;

  &:last-child {
    border-bottom: none;
  }
}

.setting-info {
  flex: 1 1 16rem;
  min-width: 13rem;

  display: flex;
  flex-direction: column;
  gap: $space-xs;
}

.setting-info label {
  margin: 0;

  color: $color-text;
  font-size: $font-md;
  font-weight: 500;
  line-height: $font-line-normal;
}

.setting-description {
  margin: 0;

  color: $color-text-muted;
  font-size: $font-sm;
  line-height: $font-line-normal;
}

.setting-control {
  flex: 1 1 $layout-container-1;
  min-width: 12rem;

  display: flex;
  align-items: center;
  justify-content: flex-start;
  gap: $space-md;
}

.radio-group {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: $space-sm;
  width: 100%;
  max-width: 20rem;
}

.radio-group label {
  display: flex;
  align-items: center;
  gap: $space-sm;

  width: 100%;

  color: $color-text;
  cursor: pointer;
}

.radio-group input[type="radio"] {
  appearance: none;

  width: 1rem;
  height: 1rem;
  flex: 0 0 1rem;

  margin: 0;

  border: 2px solid $color-surface-3;
  border-radius: 50%;

  background: $color-surface-2;

  cursor: pointer;

  transition:
    border-color $motion-md $motion-ease-in-out,
    background $motion-md $motion-ease-in-out,
    box-shadow $motion-md $motion-ease-in-out;

  &:hover {
    border-color: $color-accent-muted;
  }

  &:checked {
    border-color: $color-accent;
    background: $color-accent;
    box-shadow: inset 0 0 0 3px $color-surface-3;
  }

  &:focus-visible {
    outline: none;
    box-shadow:
      inset 0 0 0 3px $color-surface-3,
      0 0 0 3px color-mix(in srgb, $color-focus 20%, transparent);
  }
}

/* Inputs */

input[type="text"],
select {
  width: 100%;
  max-width: 20rem;

  padding: $space-sm $space-md;

  border: 1px solid $color-border;
  border-radius: $radius-md;

  background: $color-surface-2;
  color: $color-text;

  font: inherit;
  font-size: $font-sm;

  outline: none;

  transition:
    border-color $motion-md $motion-ease-in-out,
    background $motion-md $motion-ease-in-out,
    box-shadow $motion-md $motion-ease-in-out;

  &:hover {
    border-color: $color-accent-muted;
    background: $color-surface-3;
  }

  &:focus {
    border-color: $color-focus;
    box-shadow: 0 0 0 3px color-mix(in srgb, $color-focus 20%, transparent);
  }
}

select {
  cursor: pointer;
}

/* Radio buttons */

input[type="radio"] {
  width: 1rem;
  height: 1rem;

  margin: 0;

  accent-color: $color-accent;
  cursor: pointer;
}

/* Checkbox */

input[type="checkbox"] {
  width: 1.1rem;
  height: 1.1rem;

  margin: 0;

  accent-color: $color-accent;
  cursor: pointer;
}

/* Buttons */

button {
  padding: $space-sm $space-lg;

  border: 1px solid $color-border;
  border-radius: $radius-md;

  background: $color-surface-2;
  color: $color-text;

  font: inherit;
  font-size: $font-sm;
  font-weight: 500;

  cursor: pointer;

  transition:
    background $motion-md $motion-ease-in-out,
    border-color $motion-md $motion-ease-in-out,
    color $motion-md $motion-ease-in-out,
    transform $motion-sm $motion-ease-in-out;

  &:hover {
    background: $color-surface-3;
    border-color: $color-accent;
    color: $color-accent;
  }

  &:active {
    transform: translateY(1px);
  }

  &:focus-visible {
    outline: none;
    border-color: $color-focus;
    box-shadow: 0 0 0 3px color-mix(in srgb, $color-focus 20%, transparent);
  }
}

/* Responsive */

@media (max-width: 700px) {
  .settings-tab {
    padding: $space-xl;
  }

  .setting-item {
    flex-direction: column;
    align-items: stretch;
    gap: $space-lg;
  }

  .setting-info {
    min-width: 0;
  }

  .setting-control {
    width: 100%;
    min-width: 0;

    justify-content: flex-start;
  }

  input[type="text"],
  select {
    max-width: none;
  }
}
</style>
