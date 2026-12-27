// The panel's album and artist lists as last read, shared so switching tabs
// shows them at once while they're read again.

import { loadTotals } from "./albumcounts.svelte";
import { get } from "./api";
import type { LibraryLists } from "./librarylists";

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
