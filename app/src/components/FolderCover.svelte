<script lang="ts">
  // A folder's picture, built from its playlists' covers by the same rule as
  // a playlist's own (lib/covergrid): 4 or more make a 2x2 grid, fewer show
  // the first cover alone, and a folder with no covers keeps the plain folder
  // placeholder.
  import type { CoverTile } from "../lib/types";
  import { coverKey, coversToShow } from "../lib/covergrid";
  import Cover from "./Cover.svelte";
  import Icon from "./Icon.svelte";

  let { covers, size = "sm", icon = "folder" }: { covers: CoverTile[]; size?: "sm" | "fill"; icon?: "folder" | "playlist" } = $props();
  const shown = $derived(coversToShow(covers));
</script>

{#if shown.length === 0}
  <span class="placeholder {size}"><Icon name={icon} /></span>
{:else if shown.length === 1}
  <Cover trackId={shown[0].track_id} src={shown[0].src} {size} />
{:else}
  <span class="grid {size}">
    {#each shown as c (coverKey(c))}
      <Cover trackId={c.track_id} src={c.src} size="fill" />
    {/each}
  </span>
{/if}

<style>
  .placeholder,
  .grid {
    flex: none;
    display: grid;
    overflow: hidden;
    border-radius: var(--radius-art);
  }
  .sm {
    width: var(--art-sm);
    height: var(--art-sm);
  }
  .fill {
    width: 100%;
    aspect-ratio: 1;
  }
  .placeholder {
    place-items: center;
    background: var(--color-surface-raised);
    color: var(--color-text-tertiary);
  }
  .placeholder.fill {
    background: var(--color-placeholder-art);
    box-shadow: var(--shadow-art);
  }
  .grid {
    grid-template: 1fr 1fr / 1fr 1fr;
  }
  .grid.fill {
    box-shadow: var(--shadow-art);
  }
  .grid :global(.cover) {
    width: 100%;
    height: 100%;
    min-width: 0;
    min-height: 0;
    border-radius: 0;
  }
</style>
