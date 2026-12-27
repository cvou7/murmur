<script lang="ts">
  // A library song's album in a list row: links to the album's library page
  // , the same way the artists beside it link to theirs. Plain
  // text when the artists module is off or the song has no artist.
  import { useArtists } from "../lib/artists.svelte";
  import { isLoose, localAlbumId, localSingleId } from "../lib/pages";
  import type { Track } from "../lib/types";
  import type { View } from "../lib/view.svelte";

  let { track, view }: { track: Pick<Track, "id" | "album" | "source" | "title">; view: View } = $props();
  const artists = useArtists();
  // A song on no album at its source links to its own single.
  const loose = $derived(isLoose(track));
  const first = $derived(track.album || loose ? (artists?.firstPage(track) ?? null) : null);
</script>

{#if first && loose}<button
    class="link"
    title={`${track.title} (single)`}
    onclick={() => view.openRelease({ site: "local", id: localSingleId(first.id, track.id), name: track.title })}>{track.title}</button
  >{:else if first && track.album}{@const album = track.album}<button
    class="link"
    title={album}
    onclick={() => view.openRelease({ site: "local", id: localAlbumId(first.id, album), name: album })}>{album}</button
  >{:else}{track.album ?? ""}{/if}

<style>
  .link {
    max-width: 100%;
    overflow: hidden;
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .link:hover {
    color: var(--color-text);
    text-decoration: underline;
  }
</style>
