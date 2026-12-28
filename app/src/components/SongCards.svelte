<script lang="ts">
  // The playing SoundCloud song's About and Comments cards in the Now Playing
  // panel, under the lyrics (they replace SoundCloud song
  // pages). Each folds away; the choice is kept. A song that isn't from
  // SoundCloud, or has nothing to show, gets no card.
  import { get } from "../lib/api";
  import { soundcloudNow } from "../lib/soundcloudnow.svelte";
  import type { View } from "../lib/view.svelte";
  import type { Player } from "../lib/player.svelte";
  import type { ArtistKey, QueueItem, Release } from "../lib/types";
  import SongComments from "./SongComments.svelte";
  import SongDescription from "./SongDescription.svelte";

  let {
    part,
    player,
    item,
    onArtist,
    view,
  }: {
    /** Which of the two: the user can place them apart. */
    part: "about" | "comments";
    view: View;
    player: Player;
    item: QueueItem;
    onArtist?: (a: ArtistKey, name: string | null) => void;
  } = $props();

  const playing = soundcloudNow(() => item);
  const songId = $derived(playing.id);
  let info = $state<{ id: string; description: string; stats: string | null } | null>(null);
  $effect(() => {
    const id = part === "about" ? songId : null;
    if (!id) {
      info = null;
      return;
    }
    const leave = new AbortController();
    get<Release>(`/api/search/release?site=soundcloud&id=${encodeURIComponent(id)}`, leave.signal)
      .then((r) => {
        if (songId === id) info = { id, description: r.description ?? "", stats: r.stats ?? null };
      })
      .catch(() => {});
    return () => leave.abort();
  });
  // Only what was read for this very song is shown.
  const here = $derived(info && info.id === songId ? info : null);
</script>

{#if songId}
  {#if here && (here.description || here.stats)}
    {#key songId}
      <SongDescription card text={here.description} stats={here.stats} hidden={view.descriptionHidden} onHide={(h) => view.setDescriptionHidden(h)} />
    {/key}
  {/if}
  {#if part === "comments"}
  {#key songId}
  <SongComments card {player} id={songId} {onArtist} onSeek={(at) => void player.seek(at)} hidden={view.commentsHidden} onHide={(h) => view.setCommentsHidden(h)}
    onWaveform={view.wideWaveform ? (on) => view.setWaveComments(on) : undefined} waveform={view.waveComments} />
  {/key}
  {/if}
{/if}
