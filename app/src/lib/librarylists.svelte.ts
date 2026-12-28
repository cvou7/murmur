// The panel's album and artist lists as last read, shared so switching tabs
// shows them at once while they're read again.

import { untrack } from "svelte";
import { loadTotals } from "./albumcounts.svelte";
import { get } from "./api";
import type { Artists } from "./artists.svelte";
import type { Place } from "./find";
import { albumPlaces, type LibraryLists } from "./librarylists";

/** How soon to ask again while the backend is still reading file tags. */
const AGAIN = 2000;

export class Lists {
  data = $state.raw<LibraryLists | null>(null);
  failed = $state(false);
  #asked = 0;
  #timer: ReturnType<typeof setTimeout> | undefined;

  async load() {
    const n = ++this.#asked;
    clearTimeout(this.#timer);
    void loadTotals();
    try {
      const data = await get<LibraryLists>("/api/artists/library");
      if (n !== this.#asked) return;
      // An older backend has no lists to give.
      if (!Array.isArray(data?.albums) || !Array.isArray(data.artists)) throw new Error("no lists");
      this.data = data;
      this.failed = false;
      if (data.reading) this.#timer = setTimeout(() => void this.load(), AGAIN);
    } catch {
      if (n === this.#asked) this.failed = true;
    }
  }

  stop() {
    this.#asked++;
    clearTimeout(this.#timer);
  }
}

export const libraryLists = new Lists();

/**
 * For a song list sorted by artist: where each song goes. While `on`, the
 * albums are read, again when `songs` changes. A song on no listed album goes
 * under its first credited artist. Nothing with the artists module off.
 */
export function artistPlaces(
  artists: Artists | null,
  on: () => boolean,
  songs: () => unknown,
): (track: { id: number; title: string }) => Place | null {
  $effect(() => {
    songs();
    if (artists && on()) untrack(() => void libraryLists.load());
  });
  const listed = $derived(artists && on() ? albumPlaces(libraryLists.data?.albums ?? []) : null);
  return (t) => {
    if (!listed) return null;
    const first = artists?.credits[t.id]?.[0];
    return listed.get(t.id) ?? (first ? { artist: first, album: t.title, group: 0, at: 0 } : null);
  };
}
