<script lang="ts">
  // A library song's title in a list row: a link to its page (its SoundCloud
  // page, or its album or single in the library) when it has one; plain text
  // otherwise. Only the title text is the link, so the rest of the row still
  // selects and double-click still plays.
  import { useArtists } from "../lib/artists.svelte";
  import { songPage } from "../lib/songpage";
  import type { Track } from "../lib/types";
  import type { View } from "../lib/view.svelte";

  let {
    track,
    view,
  }: { track: Pick<Track, "id" | "artist" | "album" | "source" | "title" | "source_url">; view: View } = $props();
  const artists = useArtists();
  const go = $derived(songPage(track, view, artists));
</script>

{#if go}<button
    class="title-link"
    onclick={(e) => {
      e.stopPropagation();
      go();
    }}
    ondblclick={(e) => e.stopPropagation()}>{track.title}</button
  >{:else}{track.title}{/if}

<style>
  .title-link {
    max-width: 100%;
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title-link:hover {
    text-decoration: underline;
  }
</style>
