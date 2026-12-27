// The command palette's state: whether it's open, and the
// library's songs, kept so it opens at once the next time.

import { get } from "./api";
import { loadAllTracks } from "./libraryfind";
import type { Library } from "./library.svelte";
import type { Track } from "./types";

export class Palette {
  open = $state(false);
  tracks = $state.raw<Track[]>([]);
  #asked = 0;

  /**
   * Reads the songs. Each time the palette opens: files that turn up in the
   * library folders don't tell the app, so what was read before is shown
   * meanwhile rather than trusted.
   */
  async load(library: Library) {
    const mine = ++this.#asked;
    try {
      const tracks = await loadAllTracks(get);
      if (mine === this.#asked) this.tracks = tracks;
    } catch (e) {
      library.say(e);
    }
  }

  show() {
    this.open = true;
  }

  close() {
    this.open = false;
  }

  /**
   * Esc closes the palette before anything behind it hears the key. It
   * listens first (on the way down, from the start of the app), since some
   * views take Esc that early too. Returns a function that stops it.
   */
  listen(): () => void {
    const escape = (e: KeyboardEvent) => {
      if (!this.open || e.key !== "Escape" || e.isComposing) return;
      // A menu opened from the palette closes first.
      if ((e.target as Element | null)?.closest?.('[role="menu"]')) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      this.close();
    };
    window.addEventListener("keydown", escape, true);
    return () => window.removeEventListener("keydown", escape, true);
  }
}
