<script lang="ts">
import { app, error, Icon, launchSound } from "#lib";
import LoadingText from "#lib/components/pranks/LoadingText.svelte";

let isLaunching = $derived(app.launcherService.launching);

let launchStatus = $state("");

async function launch() {
  launchStatus = "Preparing to launch...";

  try {
    await app.launcherService.launchLatest();

    launchStatus = "Launched Minecraft!";
  } catch (err) {
    error("Launch error:", err);
    launchStatus = `Launch failed: ${err}`;
  } finally {
    setTimeout(() => {
      launchStatus = "";
    }, 2000);
  }
}
</script>

<div class="play-section">
  {#if !app.profilesService.profiles.length}
    <p class="no-installations">No installations found. Please check your Minecraft directory in settings.</p>
  {/if}

  {#if launchStatus}
    <p class="launch-status" class:error={launchStatus.includes("fail") || launchStatus.includes("error")}>
      {launchStatus}
    </p>
  {/if}
  <button class="play-button" onclick={launch} use:launchSound disabled={isLaunching}>
    {#if isLaunching}
      <Icon name="refresh" size="md" className="spin" />
      <LoadingText text="Launching..." />
    {:else}
      <Icon name="play" size="md" />
      <span>Play Minecraft</span>
    {/if}
  </button>
</div>

<style lang="scss">
.play-section {
  position: absolute;
  left: 50%;
  bottom: $space-md;
  transform: translateX(-50%);

  display: flex;
  flex-direction: column;
  align-items: center;
  gap: $space-md;
}

.play-button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: $space-md;

  width: 20rem;
  padding: $space-lg $space-2xl;

  background: $color-accent;
  color: $color-text;

  border: none;
  border-radius: $radius-xl;

  font-size: $font-lg;
  font-weight: 600;

  cursor: pointer;
  transition: all $motion-md $motion-ease-in-out;

  &:hover:not(:disabled) {
    background: $color-accent-hover;
    transform: translateY(-0.125rem);
  }

  &:disabled {
    opacity: 0.6;
    cursor: not-allowed;
    transform: none;
  }
}

.no-installations {
  margin: $space-lg 0 0;

  color: $color-placeholder;
  font-size: $font-sm;
}

.launch-status {
  margin: $space-lg 0 0;
  padding: $space-md $space-lg;

  border-radius: $radius-lg;
  border: 1px solid color-mix(in srgb, $color-success 30%, transparent);

  background: color-mix(in srgb, $color-success 10%, transparent);
  color: $color-success;

  font-size: $font-sm;

  &.error {
    background: color-mix(in srgb, $color-error 10%, transparent);
    color: $color-error;
    border-color: color-mix(in srgb, $color-error 30%, transparent);
  }
}

@media (max-width: 768px) {
  .play-section {
    padding-left: $space-lg;
    padding-right: $space-lg;
  }

  .play-button {
    min-width: auto;
    width: 100%;
    max-width: 300px;
  }
}
</style>
