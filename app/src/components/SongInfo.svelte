<script lang="ts">
  // A small card with what Murmur knows about a song and its file (Song
  // info in the song menu): where the file is, its format and bitrate, the
  // source link, when it was added and how often it was played.
  import Said from "./Said.svelte";
  import { onMount } from "svelte";
  import { ApiError, get } from "../lib/api";
  import type { Player } from "../lib/player.svelte";
  import { formatTime } from "../lib/player.svelte";
  import type { Track } from "../lib/types";
  import { formatDate } from "../lib/dates";
  import { songInfoRows, type SongInfoData } from "../lib/songinfo";
  import Loading from "./Loading.svelte";
  import SongCredits from "./SongCredits.svelte";
  import { artistNames, useArtists } from "../lib/artists.svelte";
  import { useSongCredits } from "../lib/songcredits.svelte";
  import type { ArtistKey } from "../lib/types";

  let {
    trackId,
    player,
    onClose,
    onArtist,
  }: { trackId: number; player: Player | null; onClose: () => void; onArtist?: (a: ArtistKey, name: string | null) => void } = $props();

  // Null when those modules are off.
  const songCredits = useSongCredits();
  const artistPages = useArtists();

  let data = $state<SongInfoData | null>(null);
  let error = $state<string | null>(null);
  onMount(() => {
    get<SongInfoData>(`/api/tracks/${trackId}/info`).then(
      (d) => (data = d),
      (e) => (error = e instanceof ApiError ? e.message : String(e)),
    );
  });

  const track = $derived<Track | null>(data?.track ?? null);
  const songArtists = $derived(
    track && artistPages ? artistNames(artistPages.creditsOf({ id: trackId, artist: track.artist }), artistPages) : [],
  );
  const rows = $derived(
    data
      ? songInfoRows(data, {
          plays: player?.plays[trackId] ?? null,
          date: formatDate,
          length: formatTime,
        })
      : [],
  );
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onClose()} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" onclick={(e) => e.target === e.currentTarget && onClose()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="info-title">
    <h2 id="info-title">{track?.title ?? "Song info"}</h2>
    {#if error}
      <p class="error" role="alert"><Said text={error} /></p>
    {:else if !data}
      <Loading label="Reading song info" />
    {:else}
      <dl>
        {#each rows as r (r.label)}
          <dt>{r.label}</dt>
          <dd class:path={r.mono} title={r.value}>{r.value}</dd>
        {/each}
      </dl>
      {#if songCredits?.enabled}
        <div class="credits">
          <SongCredits store={songCredits} song={{ kind: "track", track_id: trackId }} artists={songArtists} {onArtist} />
        </div>
      {/if}
    {/if}
    <div class="buttons"><button class="ghost" onclick={onClose}>Close</button></div>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 20;
    display: grid;
    place-items: center;
    background: var(--color-overlay);
    backdrop-filter: var(--overlay-filter);
  }
  .dialog {
    width: var(--dialog-width);
    max-width: calc(100% - var(--space-8));
    max-height: calc(100% - var(--space-8));
    overflow-y: auto;
    padding: var(--space-6);
    background: var(--color-float);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-float);
  }
  h2 {
    margin: 0 0 var(--space-4);
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
    line-height: var(--line-height-tight);
    overflow-wrap: anywhere;
  }
  dl {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    gap: var(--space-3) var(--space-5);
    margin: 0 0 var(--space-5);
    font-size: var(--font-size-sm);
  }
  dt {
    color: var(--color-text-tertiary);
  }
  dd {
    margin: 0;
    color: var(--color-text);
    overflow-wrap: anywhere;
    user-select: text;
  }
  .credits {
    margin-bottom: var(--space-5);
  }
  .path {
    font-family: var(--font-mono, monospace);
  }
  .error {
    color: var(--color-danger);
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
  }
  /* The Close button, in the same style as the other dialogs' Cancel. */
  .ghost {
    height: var(--button-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text);
    font-weight: var(--font-weight-bold);
    transition: background var(--duration-fast) var(--ease);
  }
  .ghost:hover {
    background: var(--color-surface-hover);
  }
</style>
