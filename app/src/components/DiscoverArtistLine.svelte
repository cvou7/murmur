<script lang="ts">
  // A suggested song's artists, each a link to their page: the library's
  // names for a song that's in it, the site's page otherwise.
  import { useArtists } from "../lib/artists.svelte";
  import { openByName } from "../lib/discovery.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import type { ArtistKey } from "../lib/types";
  import type { View } from "../lib/view.svelte";
  import ArtistLine from "./ArtistLine.svelte";
  import LibraryArtists from "./LibraryArtists.svelte";

  let { song, view }: { song: { url: string; track_id?: number | null; artist: string | null; artist_page?: ArtistKey | null }; view: View } = $props();
  const library = useLibrary();

  const artists = useArtists();
  const lookUp = (name: string) => void openByName(view, library, artists, name, song.url);
</script>

{#if song.track_id != null}
  <LibraryArtists track={{ id: song.track_id, artist: song.artist }} {view} />
{:else}
  <ArtistLine artist={song.artist} page={song.artist_page} onArtist={(a, name) => view.openArtist({ ...a, name })} onName={lookUp} />
{/if}
