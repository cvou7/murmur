<script lang="ts">
  // Producers of library songs, as cards that open their page.
  import ArtistCard from "./ArtistCard.svelte";
  import { useArtists } from "../lib/artists.svelte";
  import { useSongCredits, type Producer } from "../lib/songcredits.svelte";
  import type { View } from "../lib/view.svelte";

  let { view, producers, oneRow = false }: { view: View; producers: Producer[]; oneRow?: boolean } = $props();

  const artists = useArtists();
  const credits = useSongCredits();
  const cards = $derived(
    artists && credits
      ? producers.map((p) => {
          const n = p.tracks.length;
          return { ...credits.pageOf(p, artists), name: p.name, image: null, subtitle: `Produced ${n} ${n === 1 ? "song" : "songs"}` };
        })
      : [],
  );
</script>

<div class="grid" class:one-row={oneRow} aria-label="Producers">
  {#each cards as c, i (i)}
    <ArtistCard artist={c} onOpen={() => view.openArtist({ site: c.site, id: c.id, name: c.name })} />
  {/each}
</div>

<style>
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(var(--card-width), 1fr));
    gap: var(--space-2) var(--card-gap);
    margin: 0 calc(var(--space-3) * -1);
  }
  .grid.one-row {
    grid-template-rows: auto;
    grid-auto-rows: 0;
    row-gap: 0;
    overflow: hidden;
  }
</style>
