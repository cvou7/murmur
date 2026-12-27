// Which SoundCloud song is playing, for the parts that show what its page
// has (the About and Comments cards, the waveform's comments).

import { get } from "./api";
import { soundcloudSong } from "./pages";
import type { QueueItem } from "./types";

/**
 * The playing SoundCloud song's id (a string), or null. It hangs on the id,
 * not on the queue item: pausing hands over a fresh item for the same song,
 * and that must not reload anything. Call while a component is set up.
 */
export function soundcloudNow(item: () => QueueItem | null): { readonly id: string | null } {
  // A saved song knows its own SoundCloud link only from its track.
  let saved = $state<{ id: number; url: string | null } | null>(null);
  const trackId = $derived.by(() => {
    const i = item();
    return i?.kind === "track" ? i.track_id : null;
  });
  $effect(() => {
    const id = trackId;
    if (id == null) return;
    get<{ source: string | null; source_url: string | null }>(`/api/tracks/${id}`)
      .then((t) => (saved = { id, url: t.source === "soundcloud" ? t.source_url : null }))
      .catch(() => (saved = { id, url: null }));
  });
  const songId = $derived.by(() => {
    const i = item();
    const url = i?.kind === "stream" ? i.url : i && saved?.id === i.track_id ? saved.url : null;
    return url ? (soundcloudSong(url)?.id ?? null) : null;
  });
  return {
    get id() {
      return songId;
    },
  };
}
