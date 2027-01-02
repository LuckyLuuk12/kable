<!-- @component
MiscSettingsUI - Miscellaneous settings panel

Additional settings including titlebar preferences, auto-updates,
and other general launcher features.

@example
```svelte
◄MiscSettingsUI /►
```
-->
<script lang="ts">
import { app, type MiscSettings } from "#lib";

function setEnableFun(enabled: boolean) {
  const settings = app.customizationService.settings;
  if (!settings) return;

  app.customizationService.settings = {
    ...settings,
    misc: {
      ...settings.misc,
      enable_fun: enabled,
    },
  };

  app.customizationService.scheduleSave();
}

function setEventAnimations(choice: MiscSettings["event_animations"]) {
  const settings = app.customizationService.settings;
  if (!settings) return;

  app.customizationService.settings = { ...settings, misc: { ...settings.misc, event_animations: choice } };
  app.customizationService.scheduleSave();
}
</script>

{#if app.customizationService.settings}
  <div class="settings-tab">
    <h2>Miscellaneous Settings</h2>
    <p>Configure miscellaneous launcher features and experimental options.</p>

    <form>
      <div class="setting-item">
        <div class="setting-info">
          <label for="enable-fun">Fun Features</label>
          <p class="setting-description">
            Enable additional fun and non-essential features in the launcher.<br /> I recommend you just leave this enabled, there are no negative consequences.
          </p>
        </div>

        <div class="setting-control">
          <label class="toggle-switch">
            <input
              type="checkbox"
              id="enable-fun"
              checked={app.customizationService.settings.misc?.enable_fun ?? false}
              onchange={(event) => setEnableFun((event.currentTarget as HTMLInputElement).checked)}
            />
            <span class="toggle-slider"></span>
          </label>
        </div>
      </div>

      {#if app.customizationService.settings.misc?.enable_fun}
        <div class="setting-item">
          <div class="setting-info">
            <label for="event-animations">Moving Backgrounds</label>
            <p class="setting-description">Whether decorative backgrounds may move. They always stand still while Kable is not in focus.</p>
          </div>

          <div class="setting-control">
            <select
              id="event-animations"
              value={app.customizationService.settings.misc.event_animations ?? "system"}
              onchange={(event) => setEventAnimations((event.currentTarget as HTMLSelectElement).value as MiscSettings["event_animations"])}
            >
              <option value="system">Same as the System</option>
              <option value="always">Always</option>
              <option value="never">Never</option>
            </select>
          </div>
        </div>
      {/if}
    </form>
  </div>
{/if}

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

/* Checkbox */

input[type="checkbox"] {
  appearance: none;

  width: 1.15rem;
  height: 1.15rem;
  flex: 0 0 1.15rem;
  margin: 0;

  border: 1px solid $color-border;
  border-radius: $radius-md;
  background: $color-surface-2;

  cursor: pointer;

  transition:
    background $motion-md $motion-ease-in-out,
    border-color $motion-md $motion-ease-in-out,
    box-shadow $motion-md $motion-ease-in-out;

  &:hover {
    border-color: $color-accent-muted;
    background: $color-surface-3;
  }

  &:checked {
    border-color: $color-accent;
    background: $color-accent;
    box-shadow: inset 0 0 0 2px $color-accent;
  }

  &:focus-visible {
    outline: none;
    border-color: $color-focus;
    box-shadow: 0 0 0 3px color-mix(in srgb, $color-focus 20%, transparent);
  }
}

input[type="checkbox"]:checked::after {
  content: "";

  display: block;
  width: 0.35rem;
  height: 0.65rem;

  margin: $space-2xs auto 0;

  border-right: 2px solid $color-text;
  border-bottom: 2px solid $color-text;

  transform: rotate(45deg);
}

/* Toggle */

.toggle-switch {
  display: flex;
  align-items: center;
  gap: $space-sm;
}

.setting-control label {
  display: flex;
  align-items: center;
  gap: $space-sm;

  color: $color-text;
  font-size: $font-sm;
  cursor: pointer;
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
  }
}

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
  cursor: pointer;

  &:hover {
    border-color: $color-accent-muted;
    background: $color-surface-3;
  }
}
</style>
