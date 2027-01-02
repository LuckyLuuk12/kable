<script lang="ts">
import { app, Image } from "#lib";

let showAds = $derived(app.customizationService.settings?.content?.allow_ads ?? true);

async function openUrl(url: string) {
  await app.openUrl(url);
}
</script>

{#if showAds}
  <div class="advertisement-banner">
    <div class="banner-background">
      <Image key="advertisement-banner" alt="Banner" className="banner-image" width="100%" height="100%" />
    </div>

    <div class="banner-overlay"></div>

    <div class="banner-content">
      <div class="banner-actions">
        <button class="banner-button primary" onclick={() => openUrl("https://kablan.nl")}>
          <Image key="kablan-logo" alt="Kablan" className="button-image" width="auto" height="2.5rem" />
          <span>Kablan.nl</span>
        </button>

        <button class="banner-button secondary" onclick={() => openUrl("https://modrinth.com/mod/luckybindings")}>
          <Image key="luckybindings-logo" alt="LuckyBindings" className="button-image" width="auto" height="2.5rem" />
          <span>LuckyBindings Mod</span>
        </button>

        <button class="banner-button kofi" onclick={() => openUrl("https://ko-fi.com/luckyluuk")}>
          <Image key="kofi-logo" alt="Ko-fi" className="button-image" width="auto" height="2.5rem" />
          <span>Support me on Ko-fi</span>
        </button>
      </div>

      <div class="artist-recruitment">
        <span class="recruitment-text"> Are you an artist, willing to improve my tools? </span>

        <button class="recruitment-link" onclick={() => openUrl("https://discord.gg/qRTevFvHbx")}> Get in contact with me </button>
      </div>
    </div>
  </div>
{/if}

<style lang="scss">
.advertisement-banner {
  background: transparent !important;
  position: relative;
  height: 250px;
  margin-bottom: $space-sm;
  border-radius: $radius-lg;
  overflow: hidden;
  box-shadow: $shadows-3;

  &::after {
    content: "";
    position: absolute;
    inset: 0;
    z-index: 2;
    pointer-events: none;

    box-shadow:
      inset 0 1.5rem 1.5rem -1rem $color-background,
      inset 0 -1.5rem 1.5rem -1rem $color-background,
      inset 2.5rem 0 2.5rem -1rem $color-background,
      inset -2.5rem 0 2.5rem -1rem $color-background;
  }

  .banner-background {
    position: absolute;
    inset: 0;

    :global(.banner-image) {
      width: 100%;
      height: 100%;
      object-fit: cover;
    }
  }

  .banner-overlay {
    position: absolute;
    inset: 0;
    background: linear-gradient(to bottom, color-mix(in srgb, $color-overlay 50%, transparent), $color-overlay);
  }

  .banner-content {
    position: relative;
    z-index: 1;
    height: 100%;

    display: flex;
    justify-content: center;
    align-items: center;

    .banner-actions {
      display: grid;
      grid-template-columns: repeat(3, 1fr);
      gap: $space-xl;

      width: 100%;
      max-width: 1200px;
      padding: 0 $space-2xl;

      justify-items: center;

      .banner-button {
        display: flex;
        flex-direction: row;
        align-items: center;
        justify-content: center;
        gap: $space-md;

        max-width: fit-content;
        padding: $space-sm $space-lg;

        border: none;
        border-radius: $radius-lg;

        font-family: "Segoe UI", Tahoma, Geneva, Verdana, sans-serif !important;
        font-size: $font-md;
        font-weight: 900;
        text-decoration: none;

        cursor: pointer;

        transition: all $motion-md $motion-ease-in-out;
        box-shadow: $shadows-2;
        backdrop-filter: blur(2px);

        :global(.button-image) {
          flex-shrink: 0;
          width: auto;
          height: 40px;
          object-fit: contain;
        }

        &:hover {
          transform: translateY(-2px);
          box-shadow: $shadows-4;
        }

        &:active {
          transform: translateY(0);
        }

        &.primary {
          background: #230f2c;
          color: $color-text;

          &:hover {
            background: rgba(#230f2c, 0.7);
          }
        }

        &.secondary {
          background: #db8b12;
          color: $color-text;

          &:hover {
            background: rgba(#db8b12, 0.7);
          }
        }

        &.kofi {
          background: #13c3a8;
          color: $color-text;
          border: 1px solid color-mix(in srgb, #13c3a8 70%, transparent);

          &:hover {
            background: rgba(#13c3a8, 0.7);
          }
        }

        span {
          white-space: nowrap;
        }
      }
    }

    .artist-recruitment {
      position: absolute;
      bottom: $space-md;
      left: $space-3xl;

      display: flex;
      align-items: center;
      gap: $space-xs;

      color: color-mix(in srgb, $color-text 70%, transparent);
      font-size: $font-xs;

      .recruitment-text {
        font-weight: 400;
      }

      .recruitment-link {
        padding: 0;

        background: none;
        border: none;

        color: $color-text;
        font-size: $font-xs;
        font-weight: 500;
        text-decoration: underline;

        cursor: pointer;
        transition: color $motion-md $motion-ease-in-out;

        &:hover {
          color: $color-accent;
        }
      }
    }
  }
}
</style>
