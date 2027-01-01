<!-- @component
NavBar - Main navigation bar for the Kable launcher

Provides navigation between different sections (installations, mods, shaders, etc.),
displays user account information, and shows active installation status.
Initializes all required services on mount.

@example
```svelte
◄NavBar /►
```
-->
<script lang="ts">
import { app, buttonSound, error, EventBackground, Icon, PlayerHead } from "#lib";
import "#lib/styles/global.scss";
import { resolve } from "$app/paths";
import { page } from "$app/state";
import { onDestroy, onMount, type Snippet } from "svelte";

let { children }: { children: Snippet } = $props();

// Navigation items - conditionally include logs based on settings.
// Each page has its own icon color, close to that of its emoji, to find it at a glance.
let navItems = $derived([
  { path: "/", label: "Home", icon: "home", color: "#f87171" },
  { path: "/profiles", label: "Profiles", icon: "minecraft", color: "#a78bfa" },
  { path: "/mods", label: "Mods", icon: "mods", color: "#4ade80" },
  { path: "/resourcepacks", label: "Resource Packs", icon: "image", color: "#fb923c" },
  { path: "/shaders", label: "Shaders", icon: "shaders", color: "#facc15" },
  // { path: '/resources', label: 'Resources', icon: 'resources' },
  { path: "/worlds", label: "Worlds", icon: "world", color: "#60a5fa" },
  { path: "/skins", label: "Skins", icon: "profile", color: "#f472b6" },
  // Only show logs if enabled in settings (default: true for developers)
  ...(app.customizationService.settings?.advanced?.enable_advanced_features !== false ? [{ path: "/logs", label: "Logs", icon: "terminal", color: "#22d3ee" }] : []),
  // Only show advanced page if enabled in settings (default: false)
  ...(app.customizationService.settings?.advanced?.enable_advanced_features === true ? [{ path: "/advanced", label: "Advanced", icon: "wrench", color: "#94a3b8" }] : []),
]);

// State for navigation collapse
let activeAccount = $derived(app.authService.activeAccount);
let isNavCollapsed = $state(true);

// April Fools has no background of its own
let festiveEvent = $derived(app.customizationService.activeEventTheme ? app.customizationService.activeEvent : null);
let currentPath = $derived(page.url.pathname);

function toggleNavigation() {
  isNavCollapsed = !isNavCollapsed;
}

// Handle keyboard shortcuts
function handleKeydown(event: KeyboardEvent) {
  // Ctrl/Cmd + B to toggle navigation
  if ((event.ctrlKey || event.metaKey) && event.key === "b") {
    event.preventDefault();
    toggleNavigation();
  }
}

// Tooltip element and logic for showing a single tooltip (prevents native title tooltip duplicates)
let tooltipEl: HTMLDivElement | null = null;
let tooltipTimer: number | null = null;

function showTooltipForTarget(target: Element | null) {
  if (!tooltipEl || !target) return;
  const title = (target as HTMLElement).dataset?.title || (target as HTMLElement).getAttribute("aria-label") || "";
  if (!title) return;

  tooltipEl.textContent = title;
  tooltipEl.setAttribute("aria-hidden", "false");
  tooltipEl.classList.add("visible");

  // position next to element
  const rect = target.getBoundingClientRect();
  const left = rect.right + 8; // 8px gap
  const top = rect.top + rect.height / 2;
  tooltipEl.style.left = `${Math.max(8, left)}px`;
  tooltipEl.style.top = `${top}px`;
}

function hideTooltip() {
  if (!tooltipEl) return;
  tooltipEl.setAttribute("aria-hidden", "true");
  tooltipEl.classList.remove("visible");
}

function attachTooltipListeners() {
  // attach to nav-items inside the sidebar
  const items = document.querySelectorAll(".sidebar .nav-item");
  items.forEach((item) => {
    // remove possible existing handlers to avoid duplicates
    item.removeEventListener("mouseenter", itemMouseEnter as EventListener);
    item.removeEventListener("mouseleave", itemMouseLeave as EventListener);
    item.removeEventListener("focus", itemFocus as EventListener, true);
    item.removeEventListener("blur", itemBlur as EventListener, true);

    item.addEventListener("mouseenter", itemMouseEnter as EventListener);
    item.addEventListener("mouseleave", itemMouseLeave as EventListener);
    item.addEventListener("focus", itemFocus as EventListener, true);
    item.addEventListener("blur", itemBlur as EventListener, true);
  });
}

function itemMouseEnter(e: Event) {
  const target = e.currentTarget as Element;
  // delay slightly so quick mouse passes don't flash tooltip
  tooltipTimer = window.setTimeout(() => showTooltipForTarget(target), 60);
}

function itemMouseLeave() {
  if (tooltipTimer) {
    clearTimeout(tooltipTimer);
    tooltipTimer = null;
  }
  hideTooltip();
}

function itemFocus(e: Event) {
  const target = e.currentTarget as Element;
  showTooltipForTarget(target);
}

function itemBlur() {
  hideTooltip();
}

onMount(() => {
  // create tooltip element if not present
  if (!tooltipEl) {
    const el = document.createElement("div");
    el.className = "nav-tooltip";
    el.setAttribute("role", "tooltip");
    el.setAttribute("aria-hidden", "true");
    document.body.appendChild(el);
    tooltipEl = el as HTMLDivElement;
  }
  attachTooltipListeners();
});

onDestroy(() => {
  // cleanup
  const items = document.querySelectorAll(".sidebar .nav-item");
  items.forEach((item) => {
    item.removeEventListener("mouseenter", itemMouseEnter as EventListener);
    item.removeEventListener("mouseleave", itemMouseLeave as EventListener);
    item.removeEventListener("focus", itemFocus as EventListener, true);
    item.removeEventListener("blur", itemBlur as EventListener, true);
  });
  if (tooltipEl && tooltipEl.parentNode) tooltipEl.parentNode.removeChild(tooltipEl);
  tooltipEl = null;

  // Cleanup all services on destroy (e.g., when app is closed)
  app.destroyAll().catch((err) => {
    error("Failed to destroy all services:", err);
  });
});
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="app-layout" class:nav-open={!isNavCollapsed} onkeydown={handleKeydown} role="application" tabindex="-1">
  <nav class="sidebar" class:collapsed={isNavCollapsed}>
    <!-- Header Section with Profile -->
    <div class="header-section">
      <a
        use:buttonSound
        href={resolve("/accounts")}
        class="user-profile"
        class:active={currentPath === "/accounts"}
        data-title="Account Settings"
        aria-label="Account Settings"
      >
        <div class="user-avatar">
          {#if activeAccount}
            {#key activeAccount.local_id}
              <PlayerHead size={40} account={activeAccount} />
            {/key}
          {:else}
            <Icon name="user" size="md" />
          {/if}
        </div>
        <div class="header-content" class:collapsed={isNavCollapsed}>
          <h1 class="app-title">{activeAccount?.username}</h1>
          <span class="app-subtitle">{activeAccount ? "Logged in" : "Not logged in"}</span>
        </div>
      </a>
    </div>

    <!-- Hamburger Toggle -->
    <div class="hamburger-section">
      <button
        use:buttonSound
        class="hamburger-btn"
        onclick={toggleNavigation}
        aria-label={isNavCollapsed ? "Expand navigation" : "Collapse navigation"}
        data-title={isNavCollapsed ? "Expand navigation (Ctrl+B)" : "Collapse navigation (Ctrl+B)"}
      >
        <Icon name={isNavCollapsed ? "arrow-right" : "arrow-left"} size="lg" />
      </button>
    </div>

    <!-- Main Navigation -->
    <div class="nav-items">
      {#each navItems as item (item.path)}
        <a
          use:buttonSound
          href={resolve(item.path as `worlds#${string}`)}
          class="nav-item"
          class:active={currentPath === item.path}
          style:--nav-icon-color={item.color}
          data-title={item.label}
          aria-label={item.label}
        >
          <Icon name={item.icon} size="md" className="nav-icon" />
          <span class="label" class:collapsed={isNavCollapsed}>{item.label}</span>
        </a>
      {/each}
    </div>

    <!-- Settings at Bottom -->
    <div class="bottom-section">
      <a
        use:buttonSound
        href={resolve("/settings")}
        class="nav-item settings-item"
        class:active={currentPath === "/settings"}
        style:--nav-icon-color="#b8b5d6"
        data-title="Settings"
        aria-label="Settings"
      >
        <Icon name="settings" size="md" className="nav-icon" />
        <span class="label" class:collapsed={isNavCollapsed}>Settings</span>
      </a>
    </div>
  </nav>

  <div class="content" class:festive={festiveEvent !== null}>
    {#if festiveEvent}
      <EventBackground event={festiveEvent} />
    {/if}
    {@render children()}
  </div>
</div>

<style lang="scss">
.app-layout {
  display: flex;
  flex: 1;
  width: 100%;
  height: 100%;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  background: $color-background;
  color: $color-text;
}

.sidebar {
  flex-shrink: 0;
  min-height: 0;
  min-width: calc(fit-content + 2rem);
  background: $color-surface-1;
  border-right: 1px solid $color-border;
  display: flex;
  flex-direction: column;
  padding: 0.25rem;
  transition: width 0.3s ease;
  resize: horizontal;

  &.collapsed {
    width: 3.5rem;

    .hamburger-btn {
      margin: 0 -0.25rem;
    }
    .header-section > .user-profile {
      margin: 0 0.25rem;
    }
  }
}

.header-section {
  margin-bottom: 1rem;

  .user-profile {
    margin-left: 0.5rem;
    display: flex;
    align-items: center;
    gap: 0.75rem;
    padding: 0;
    border-radius: var(--border-radius);
    text-decoration: none;
    color: var(--text);
    transition: all 0.2s ease;
    cursor: pointer;

    &:hover,
    &.active {
      & .user-avatar {
        background: $color-accent;
      }
    }

    .user-avatar {
      margin-top: 0.5rem;
      width: 2.5rem;
      height: 2.5rem;
      border-radius: 40%;
      background: color-mix(in srgb, $color-accent, 10%, transparent);
      display: flex;
      align-items: center;
      justify-content: center;
      color: var(--text-white);
      flex-shrink: 0;
      overflow: hidden;
      position: relative;
    }

    .header-content {
      display: flex;
      flex-direction: column;
      min-width: 0;

      &.collapsed {
        display: none;
      }

      .app-title {
        margin: 0;
        font-size: 1rem;
        font-weight: 800;
        color: $color-accent;
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;
      }

      .app-subtitle {
        font-size: 0.65rem;
        color: var(--placeholder);
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;
      }
    }
  }
}

.hamburger-section {
  margin-bottom: 1.5rem;

  .hamburger-btn {
    background: transparent;
    border: none;
    border-radius: var(--border-radius);
    padding: 0 0.75rem;
    color: var(--text);
    cursor: pointer;
    transition: all 0.2s ease;
    display: flex;
    align-items: center;
    justify-content: center;

    &:hover {
      color: $color-accent;
      border-color: $color-accent;
    }
  }
}

.nav-items {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}

.nav-item {
  display: flex;
  align-items: center;
  gap: 0.75rem;
  padding: 0.75rem 1rem;
  border-radius: var(--border-radius);
  text-decoration: none;
  color: var(--text);
  transition: all 0.2s ease;
  position: relative;

  &:hover {
    background: $color-surface-2;
  }

  &.active {
    background: linear-gradient(155deg, #{"color-mix(in srgb, $color-accent 15%, transparent)"}, #{"color-mix(in srgb, $color-accent 1%, transparent)"});
    backdrop-filter: blur(15px);
    color: var(--text-white);
  }

  // Emoji bring their own colors and ignore this one
  :global(.nav-icon) {
    flex-shrink: 0;
    color: var(--nav-icon-color);
  }

  .label {
    font-weight: 500;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;

    &.collapsed {
      display: none;
    }
  }

  // Collapsed state - center icons and show tooltips
  .sidebar.collapsed & {
    justify-content: center;
    padding: 0.75rem;

    // tooltip handled by JS-controlled .nav-tooltip element
  }
}

.bottom-section {
  margin-top: auto;
  border-top: 1px solid $color-border;
}

.content {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  overflow: hidden;
  transition: margin-left 0.3s ease;

  // Keeps the event background behind the page, but in front of the background color.
  &.festive {
    position: relative;
    isolation: isolate;
  }
}

// Mobile responsive behavior
@media (max-width: 768px) {
  .sidebar {
    position: fixed;
    left: 0;
    top: 0;
    height: 100vh;
    z-index: 1000;
    transform: translateX(-100%);
    transition: transform 0.3s ease;

    &:not(.collapsed) {
      transform: translateX(0);
    }

    &.collapsed {
      transform: translateX(0);
      width: 60px;
    }
  }

  .content {
    margin-left: 0;
  }

  .app-layout {
    &::before {
      content: "";
      position: fixed;
      top: 0;
      left: 0;
      right: 0;
      bottom: 0;
      background: rgba(0, 0, 0, 0.5);
      z-index: 10;
      opacity: 0;
      pointer-events: none;
      transition: opacity 0.3s ease;
    }

    &.nav-open::before {
      opacity: 1;
      pointer-events: auto;
    }
  }
}

/* global tooltip element used by the sidebar for collapsed-state tooltips */
:global(.nav-tooltip) {
  position: fixed;
  transform: translateY(-50%);
  left: 0;
  top: 0;
  background: $color-background;
  color: $color-text;
  padding: 0.375rem 0.6rem;
  border-radius: calc(var(--radius-md) * 0.85);
  font-size: 0.875rem;
  white-space: nowrap;
  pointer-events: none;
  opacity: 0;
  transition:
    opacity 0.12s ease,
    transform 0.12s ease;
  border: 1px solid $color-border;
  z-index: 2147483647;
}

:global(.nav-tooltip.visible) {
  opacity: 1;
  pointer-events: none;
  transform: translateY(-50%);
}
</style>
