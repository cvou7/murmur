<script lang="ts">
  // The library's own artists, producers, albums and playlists that match, on the
  // Library pill of Search: one row of each, "Show all" opens the
  // rest. The other pills show online results first, with a saved mark on
  // what's already here.
  import ArtistCard from "./ArtistCard.svelte";
  import ProducerCards from "./ProducerCards.svelte";
  import Card from "./Card.svelte";
  import { localAlbumId } from "../lib/pages";
  import { playlistTile } from "../lib/covergrid";
  import type { OwnAlbum, OwnArtist } from "../lib/libraryfind";
  import type { Producer } from "../lib/songcredits.svelte";
  import type { PlaylistSummary } from "../lib/types";
  import type { View } from "../lib/view.svelte";

  let {
    view,
    artists,
    albums,
    playlists,
    producers = [],
  }: { view: View; artists: OwnArtist[]; albums: OwnAlbum[]; playlists: PlaylistSummary[]; producers?: Producer[] } = $props();

  let open = $state<Record<string, boolean>>({});
  const songs = (n: number) => `${n} ${n === 1 ? "song" : "songs"}`;
</script>

{#snippet head(title: string, key: string, n: number)}
  <div class="row-head">
    <h2>{title}</h2>
    {#if n > 4}
      <button class="see-all" onclick={() => (open[key] = !open[key])}>{open[key] ? "Show less" : "Show all"}</button>
    {/if}
  </div>
{/snippet}

{#if artists.length}
  <section>
    {@render head("Artists", "artists", artists.length)}
    <div class="grid" class:one-row={!open.artists} aria-label="Your artists">
      {#each artists as a (a.name)}
        <ArtistCard
          artist={{ site: "local", id: a.name, name: a.name, image: null, subtitle: songs(a.songs) }}
          onOpen={() => view.openArtist({ site: "local", id: a.name, name: a.name })}
        />
      {/each}
    </div>
  </section>
{/if}
{#if producers.length}
  <section>
    {@render head("Producers", "producers", producers.length)}
    <ProducerCards {view} {producers} oneRow={!open.producers} />
  </section>
{/if}
{#if albums.length}
  <section>
    {@render head("Albums", "albums", albums.length)}
    <div class="grid" class:one-row={!open.albums} aria-label="Your albums">
      {#each albums as a (`${a.artist}\u001f${a.title}`)}
        <Card
          title={a.title}
          sub={`${a.artist} · ${songs(a.songs)}`}
          cover={{ track_id: a.trackId }}
          onOpen={() => view.openRelease({ site: "local", id: localAlbumId(a.artist, a.title), name: a.title })}
          menu={() => [{ label: "Open", run: () => view.openRelease({ site: "local", id: localAlbumId(a.artist, a.title), name: a.title }) }]}
        />
      {/each}
    </div>
  </section>
{/if}
{#if playlists.length}
  <section>
    {@render head("Playlists", "playlists", playlists.length)}
    <div class="grid" class:one-row={!open.playlists} aria-label="Your playlists">
      {#each playlists as p (p.id)}
        {@const c = playlistTile(p)}
        <Card
          title={p.name}
          sub={songs(p.track_count)}
          cover={c ? { track_id: c.track_id, src: c.src ?? null } : null}
          onOpen={() => view.openPlaylist({ id: p.id, name: p.name })}
          menu={() => [{ label: "Open", run: () => view.openPlaylist({ id: p.id, name: p.name }) }]}
        />
      {/each}
    </div>
  </section>
{/if}

<style>
  section {
    margin-bottom: var(--space-6);
  }
  .row-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-4);
    margin-bottom: var(--space-3);
  }
  h2 {
    margin: 0;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .see-all {
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-bold);
  }
  .see-all:hover {
    color: var(--color-text);
    text-decoration: underline;
  }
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
