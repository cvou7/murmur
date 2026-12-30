<script lang="ts">
  // Why a searched list has this song when its own names don't say so: the
  // producer it was found by.
  import { foundBy } from "../lib/libraryfind";
  import { useSongCredits } from "../lib/songcredits.svelte";
  import type { Track } from "../lib/types";

  let {
    track,
    text,
    below = false,
  }: {
    track: Track;
    /** What's typed in the search. */
    text: string;
    /** On a line of its own, under the title; else after the artist. */
    below?: boolean;
  } = $props();

  // Null when the song credits module is off.
  const credits = useSongCredits();
  const by = $derived(text ? foundBy(track, text, credits?.names.get(track.id)) : []);
</script>

{#if by.length}<span class:below title={`Produced by ${by.join(", ")}`}>{below || !track.artist ? "" : " · "}prod. {by.join(", ")}</span>{/if}

<style>
  span {
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-regular);
  }
  .below {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
