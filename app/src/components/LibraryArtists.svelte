<script lang="ts">
  // A library song's artist line in a list row: each credited artist links
  // to their page. Plain text when the artists module is off.
  import { useArtists } from "../lib/artists.svelte";
  import type { Track } from "../lib/types";
  import type { View } from "../lib/view.svelte";
  import ArtistLine from "./ArtistLine.svelte";

  let { track, view }: { track: Pick<Track, "id" | "artist">; view: View } = $props();
  const artists = useArtists();
  const credits = $derived(artists?.creditsOf(track) ?? []);
  const here = $derived(view.screen === "artist" && view.page ? { site: view.page.site, id: view.page.id } : null);
</script>

{#if credits.length}<ArtistLine artist={track.artist} {credits} {here} onArtist={(k, name) => view.openArtist({ ...k, name })} />{:else}{track.artist ?? ""}{/if}
