<!-- @component
VersionChange - the versions a project goes from and to, where only the part that changes stands out.

Fills three columns of the surrounding grid: old version, arrow and new version. That way the versions of all rows line up.

@example
```svelte
<VersionChange from={installed} to={target} channel={target.version_type} />
```
-->
<script lang="ts">
import { compareVersions, ownVersion, type VersionInfo } from "#lib/utils/versions.js";

interface Props {
  /** Absent for a project that isn't installed yet. */
  from: VersionInfo | null;
  /** Absent when the version stays the same. */
  to: VersionInfo | null;
  /** Shown next to the new version, unless it is a release. */
  channel?: string;
}

let { from, to, channel = "release" }: Props = $props();

const versions = $derived.by(() => {
  const full = { from: from?.version_number ?? "", to: to?.version_number ?? "" };
  const own = { from: from ? ownVersion(from) : "", to: to ? ownVersion(to) : "" };
  // When only the Minecraft version or loader changes, that is what to show.
  const shown = own.from === own.to ? full : own;

  return {
    from: shown.from,
    to: compareVersions(shown.from, shown.to),
    title: [full.from, full.to].filter(Boolean).join(" → "),
  };
});

/** Lets long versions continue on a new line before a `+`, instead of in the middle of a word. */
function wrappable(version: string): string {
  return version.replaceAll("+", "\u200b+");
}
</script>

<span class="version" title={versions.title}>{wrappable(versions.from)}</span>
<span class="version">
  {#if to}<span aria-label="to">→</span>{/if}
</span>
<span class="version" title={versions.title}>
  <span>
    {#each versions.to as part, index (index)}<span class:changed={part.isChanged}>{wrappable(part.text)}</span>{/each}
  </span>
  {#if channel !== "release"}
    <span class="channel">{channel}</span>
  {/if}
</span>

<style lang="scss">
.version {
  min-width: 0;
  color: $color-text-muted;
  font-size: $font-md;
  overflow-wrap: anywhere;
}

.changed {
  color: $color-text;
}

.channel {
  margin-left: $space-1;
  padding: 0 $space-1;
  color: $color-text;
  background: $color-warning-muted;
  border-radius: $space-1;
  font-size: $font-2xs;
}
</style>
