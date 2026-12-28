// Highlights as the UI sees them: the marks of the songs shown on a seek
// bar, and the two switches. The backend's `highlights` module keeps
// them and playback does the jumping.

import { getContext, setContext } from "svelte";
import { get, put } from "./api";
import type { Library } from "./library.svelte";
import type { Part } from "./parts";
import type { QueueItem } from "./types";
import type { Undo } from "./undo.svelte";

const KEY = Symbol("highlights");

export function provideHighlights(p: Highlights) {
  setContext(KEY, p);
}

/** Highlights, or null when the module is off: no marks then. */
export function useHighlights(): Highlights | null {
  return getContext<Highlights | undefined>(KEY) ?? null;
}

export interface PartsSettings {
  skip: boolean;
  keep_playing: boolean;
}

interface Marked {
  track_id: number | null;
  parts: Part[];
}

const keyOf = (s: QueueItem) => (s.kind === "track" ? `t:${s.track_id}` : `u:${s.url}`);
const queryOf = (s: QueueItem) => (s.kind === "track" ? `track_id=${s.track_id}` : `url=${encodeURIComponent(s.url)}`);

export class Highlights {
  #known = $state<Record<string, Marked>>({});
  settings = $state<PartsSettings | null>(null);
  /** The song whose highlights are being edited: a drag marks, ends can be pulled. */
  marking = $state<string | null>(null);
  #library: Library;
  #undo: Undo | null;

  constructor(library: Library, undo: Undo | null = null) {
    this.#library = library;
    this.#undo = undo;
  }

  of(song: QueueItem | null): Part[] {
    return song ? (this.#known[keyOf(song)]?.parts ?? []) : [];
  }

  isMarking(song: QueueItem | null): boolean {
    return !!song && this.marking === keyOf(song);
  }

  mark(song: QueueItem) {
    this.marking = keyOf(song);
  }

  stopMarking() {
    this.marking = null;
  }

  async load(song: QueueItem) {
    const key = keyOf(song);
    try {
      this.#known[key] = await get<Marked>(`/api/highlights/song?${queryOf(song)}`);
    } catch (e) {
      this.#library.say(e);
    }
  }

  /** Saves a song's parts, shown at once. A stream that isn't in the library
   *  yet is added first, as rating it would. `did` is what Undo says. */
  async save(song: QueueItem, parts: Part[], did: string) {
    const key = keyOf(song);
    const before = this.#known[key];
    const was = before?.parts ?? [];
    this.#known[key] = { track_id: before?.track_id ?? null, parts };
    try {
      const id = before?.track_id ?? (await this.#idOf(song));
      if (id == null) {
        this.#known[key] = { track_id: null, parts: was };
        return;
      }
      await this.#send(key, id, parts);
      this.#undo?.push(did, () => this.#send(key, id, was));
    } catch (e) {
      this.#known[key] = { track_id: before?.track_id ?? null, parts: was };
      this.#library.say(e);
    }
  }

  async #send(key: string, track_id: number, parts: Part[]) {
    this.#known[key] = await put<Marked>("/api/highlights/song", { track_id, parts });
  }

  async #idOf(song: QueueItem): Promise<number | null> {
    if (song.kind === "track") return song.track_id;
    if (!song.title) return null;
    const added = await this.#library.add({
      url: song.url,
      source_id: "",
      title: song.title,
      artist: song.artist,
      album: null,
      duration: song.duration,
      cover_url: song.cover_url,
      artists: song.pages?.artists,
      artist_page: song.pages?.artist ?? null,
    });
    return added?.id ?? null;
  }

  async loadSettings() {
    try {
      this.settings = await get<PartsSettings>("/api/highlights/settings");
    } catch (e) {
      this.#library.say(e);
    }
  }

  async change(change: Partial<PartsSettings>) {
    const was = this.settings;
    if (was) this.settings = { ...was, ...change };
    try {
      this.settings = await put<PartsSettings>("/api/highlights/settings", change);
    } catch (e) {
      this.settings = was;
      this.#library.say(e);
    }
  }
}
