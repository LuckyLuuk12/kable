<!-- @component
ProjectUpdateRow - an available update of an installed project, with the changelogs of every version it brings.

Its parent has to be a grid with six columns: icon, title, old version, arrow, new version and button.

@example
```svelte
<ProjectUpdateRow {profile} project={update.kable_project} target={version} />
```
-->
<script lang="ts">
import { app, error, Icon, type KableProfile, type KableProject, type ProjectVersion, sanitizeHtml } from "#lib";
import { clickSound } from "#lib/actions/index.js";
import { marked } from "marked";

import VersionChange from "./VersionChange.svelte";

interface Props {
  profile: KableProfile;
  project: KableProject;
  /** The version that the project will be updated to. */
  target: ProjectVersion;
}

interface Changelog {
  id: string;
  version: string;
  date: string;
  html: string;
}

let { profile, project, target }: Props = $props();

const uid = $props.id();

let expanded = $state(false);
let changelogs = $state.raw<Changelog[]>([]);
let status = $state<"idle" | "loading" | "ready" | "failed">("idle");

const details = $derived(project.project);
const installed = $derived(details.versions.find((version) => version.id === project.version_id) ?? null);

function toggle(): void {
  expanded = !expanded;

  if (expanded && (status === "idle" || status === "failed")) {
    void loadChangelogs();
  }
}

/**
 * The versions after the installed one, up to the new one. Versions for other loaders or Minecraft versions are left out.
 */
function isIncluded(version: ProjectVersion): boolean {
  if (version.id === target.id) return true;
  if (!installed || version.id === installed.id) return false;

  const published = Date.parse(version.date_published);

  return (
    published > Date.parse(installed.date_published) &&
    published < Date.parse(target.date_published) &&
    app.projectsService.isVersionCompatible(profile, version, details.project_type)
  );
}

async function loadChangelogs(): Promise<void> {
  status = "loading";

  try {
    const versions = (await app.projectsService.getVersions(details)).filter(isIncluded);

    versions.sort((a, b) => Date.parse(b.date_published) - Date.parse(a.date_published));

    changelogs = await Promise.all(
      versions.map(async (version) => ({
        id: version.id,
        version: version.version_number,
        date: new Date(version.date_published).toLocaleDateString(),
        html: version.changelog?.trim() ? sanitizeHtml(await marked.parse(version.changelog, { breaks: true, gfm: true })) : "",
      })),
    );
    status = "ready";
  } catch (err) {
    error(`Failed to load the changelogs of ${details.title}:`, err);
    status = "failed";
  }
}

/** Links open in the browser of the user, instead of replacing Kable itself. */
function openLink(event: MouseEvent): void {
  const link = event.target instanceof Element ? event.target.closest("a") : null;

  if (!link) return;

  event.preventDefault();

  if (/^https?:/.test(link.getAttribute("href") ?? "")) {
    void app.openUrl(link.href);
  }
}
</script>

<li>
  <div class="row">
    {#if details.icon_url}
      <img src={details.icon_url} alt="" loading="lazy" />
    {:else}
      <span class="icon-placeholder"><Icon name="cube" size="sm" /></span>
    {/if}

    <strong class="title">{details.title}</strong>

    <VersionChange from={installed ?? { version_number: project.filename, loaders: [], game_versions: [] }} to={target} channel={target.version_type} />

    <button
      use:clickSound
      class="toggle"
      type="button"
      aria-expanded={expanded}
      aria-controls="{uid}-changelogs"
      aria-label="Changelog of {details.title}"
      onclick={toggle}
    >
      Changelog
      <Icon name={expanded ? "chevron-up" : "chevron-down"} size="sm" />
    </button>
  </div>

  {#if expanded}
    <!-- Only catches the clicks on links, which can be used with the keyboard by themselves. -->
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="changelogs" id="{uid}-changelogs" onclick={openLink}>
      {#if status === "loading"}
        <p class="hint">Loading changelogs...</p>
      {:else if status === "failed"}
        <p class="hint">The changelogs couldn't be loaded. Check your connection and open them again.</p>
      {:else}
        {#each changelogs as changelog (changelog.id)}
          <section>
            <h4>{changelog.version} <span>{changelog.date}</span></h4>

            {#if changelog.html}
              <div class="text">
                <!-- Sanitized when it is loaded. -->
                <!-- eslint-disable-next-line svelte/no-at-html-tags -->
                {@html changelog.html}
              </div>
            {:else}
              <p class="hint">No changelog was written for this version.</p>
            {/if}
          </section>
        {:else}
          <p class="hint">No changelog was found.</p>
        {/each}
      {/if}
    </div>
  {/if}
</li>

<style lang="scss">
// The columns are shared by all rows, so that the versions line up.
li,
.row {
  display: grid;
  grid-column: 1 / -1;
  grid-template-columns: subgrid;
}

li {
  border-bottom: 1px solid $color-border-muted;

  &:last-child {
    border-bottom: none;
  }
}

.row {
  align-items: center;
  padding: $space-2 0;

  img,
  .icon-placeholder {
    display: grid;
    width: 32px;
    height: 32px;
    place-items: center;
    border-radius: $radius-md;
    object-fit: cover;
  }

  .icon-placeholder {
    color: $color-text-muted;
    background: $color-surface-2;
  }
}

.title {
  min-width: 0;
  font-size: $font-sm;
  overflow-wrap: anywhere;
}

.toggle {
  display: inline-flex;
  align-items: center;
  gap: $space-1;
  padding: $space-1 $space-2;
  color: $color-text-muted;
  background: transparent;
  border: 1px solid transparent;
  border-radius: $radius-md;
  font: inherit;
  font-size: $font-2xs;
  cursor: pointer;

  &:hover {
    color: $color-text;
    background: $color-hover;
    border-color: $color-border;
  }

  &:focus-visible {
    outline: 2px solid $color-focus;
    outline-offset: 2px;
  }
}

.changelogs {
  display: flex;
  grid-column: 1 / -1;
  flex-direction: column;
  gap: $space-4;
  max-height: 20rem;
  margin-bottom: $space-3;
  padding: $space-3;
  overflow-y: auto;
  background: $color-surface-2;
  border-radius: $radius-md;
  font-size: $font-xs;
}

h4,
.hint {
  margin: 0;
}

h4 {
  font-size: $font-sm;
  font-weight: 600;

  span {
    color: $color-text-muted;
    font-size: $font-2xs;
    font-weight: 400;
  }
}

.hint {
  color: $color-text-muted;
}

// The headings of changelogs are made for whole pages.
.text {
  margin-top: $space-2;
  line-height: $font-line-normal;
  overflow-wrap: anywhere;

  :global(:is(h1, h2, h3, h4, h5, h6)) {
    margin: $space-3 0 $space-1;
    font-size: $font-xs;
    font-weight: 600;
  }

  :global(:is(p, ul, ol, pre)) {
    margin: $space-1 0;
  }

  :global(:is(ul, ol)) {
    padding-left: $space-5;
  }

  :global(a) {
    color: $color-accent;
    text-decoration: underline;
  }

  :global(img) {
    max-width: 100%;
    height: auto;
  }

  :global(pre) {
    overflow-x: auto;
  }
}
</style>
