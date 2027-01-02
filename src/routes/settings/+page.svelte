<script lang="ts">
import { app, SettingsUI } from "#lib";

let saveStatus = "";
</script>

<div class="settings-page">
  <div class="page-header">
    {#if saveStatus}
      <div class="warning-card" class:success={saveStatus.includes("success")} class:error={saveStatus.includes("Failed")}>
        {saveStatus}
      </div>
    {/if}
  </div>

  {#if app.customizationService.settings}
    <SettingsUI />
  {:else}
    <div class="loading-state">
      <div class="spinner"></div>
      <p>Loading settings...</p>
    </div>
  {/if}
</div>

<style lang="scss">
.settings-page {
  width: 100%;
  max-width: 100%;
  min-height: 100%;
  max-height: 100vh;
  overflow: hidden;
  margin: 0;
}

/* Save status */

.warning-card {
  position: fixed;
  right: $space-xl;
  bottom: $space-xl;
  z-index: $layout-z-shell;

  width: fit-content;
  max-width: min(28rem, calc(100vw - 3rem));

  @extend .card !optional;

  display: flex;
  align-items: center;

  padding: $space-md $space-lg;

  border: 1px solid $color-border;
  border-radius: $radius-lg;

  color: $color-text;
  background: $color-surface-3;

  font-size: $font-sm;
  line-height: $font-line-normal;

  box-shadow:
    $shadows-4,
    0 0 0 1px color-mix(in srgb, $color-border 40%, transparent);

  animation: status-enter $motion-lg $motion-ease-out;

  &.success {
    border-color: color-mix(in srgb, $color-success 50%, $color-border);
    background: color-mix(in srgb, $color-success 12%, $color-surface-3);
  }

  &.error {
    border-color: color-mix(in srgb, $color-error 50%, $color-border);
    background: color-mix(in srgb, $color-error 12%, $color-surface-3);
  }
}

/* Loading */

.loading-state {
  @extend .empty-state !optional;

  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;

  min-height: 20rem;
  padding: $space-4xl;

  color: $color-text-muted;

  .spinner {
    width: 2.5rem;
    height: 2.5rem;
    margin-bottom: $space-lg;

    border: 3px solid $color-surface-3;
    border-top-color: $color-accent;
    border-right-color: $color-accent-secondary;
    border-radius: 50%;

    box-shadow: 0 0 1rem color-mix(in srgb, $color-accent 15%, transparent);

    animation: spin 0.8s linear infinite;
  }

  p {
    margin: 0;

    font-size: $font-sm;
    color: $color-text-muted;
  }
}

@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}

@keyframes status-enter {
  from {
    opacity: 0;
    transform: translateY(0.5rem);
  }

  to {
    opacity: 1;
    transform: translateY(0);
  }
}

@media (max-width: 700px) {
  .page-header {
    padding: $space-2xl $space-xl $space-lg;
  }

  .warning-card {
    right: $space-lg;
    bottom: $space-lg;
    max-width: calc(100vw - 2rem);
  }
}
</style>
