<script lang="ts">
  // The cover at the head of a playlist page, auto playlists too: the picture
  // the user chose, else its songs' covers (four as a grid, or the first).
  // Clicking it opens "Edit details", and a picture file can be dropped on it.
  import { coverKey, coversToShow } from "../lib/covergrid";
  import type { CoverTile } from "../lib/types";
  import Cover from "./Cover.svelte";
  import Icon from "./Icon.svelte";

  let {
    picture,
    covers,
    onOpen,
    onFile,
  }: { picture: string | null; covers: CoverTile[]; onOpen: () => void; onFile: (file: File | undefined) => void } = $props();

  const tiles = $derived(coversToShow(covers));
  let dropping = $state(false);
  const hasFiles = (e: DragEvent) => !!e.dataTransfer && [...e.dataTransfer.types].includes("Files");
</script>

<!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
<div
  class="cover"
  title="Edit details"
  onclick={onOpen}
  class:mosaic={!picture && tiles.length === 4}
  class:dropping
  ondragover={(e) => {
    if (!hasFiles(e)) return;
    e.preventDefault();
    dropping = true;
  }}
  ondragleave={() => (dropping = false)}
  ondrop={(e) => {
    dropping = false;
    if (!hasFiles(e)) return;
    e.preventDefault();
    onFile(e.dataTransfer?.files[0]);
  }}
>
  {#if picture}
    <Cover src={picture} size="fill" />
  {:else if tiles.length === 4}
    {#each tiles as c (coverKey(c))}
      <Cover trackId={c.track_id} size="fill" />
    {/each}
  {:else if tiles[0]}
    <Cover trackId={tiles[0].track_id} size="fill" />
  {:else}
    <div class="empty-cover"><Icon name="playlist" /></div>
  {/if}
</div>

<style>
  .cover {
    position: relative;
    flex: none;
    cursor: pointer;
    width: var(--release-cover);
  }
  /* A picture dragged over the cover: lifted, never ringed. */
  .cover.dropping {
    opacity: 0.7;
  }
  .cover.mosaic {
    display: grid;
    grid-template-columns: 1fr 1fr;
    overflow: hidden;
    border-radius: var(--radius-art);
    box-shadow: var(--shadow-art);
  }
  .cover.mosaic :global(.cover) {
    border-radius: 0;
    box-shadow: none;
  }
  .empty-cover {
    width: 100%;
    aspect-ratio: 1;
    display: grid;
    place-items: center;
    border-radius: var(--radius-art);
    background: var(--color-placeholder-art);
    color: var(--color-text-tertiary);
    box-shadow: var(--shadow-art);
  }
</style>
