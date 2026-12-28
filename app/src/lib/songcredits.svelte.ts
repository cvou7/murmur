// Song credits as the UI sees them: who produced, wrote and
// engineered a song. The backend's `song_credits` module finds them and says
// who says so; a song is only asked about when its credits are on screen.

import { getContext, setContext } from "svelte";
import { get, put } from "./api";
import { Asking } from "./asking";
import type { QueueItem } from "./types";

const KEY = Symbol("songcredits");

export function provideSongCredits(c: SongCreditsStore) {
  setContext(KEY, c);
}

/** Song credits, or null when the module is off: no credits anywhere then. */
export function useSongCredits(): SongCreditsStore | null {
  return getContext<SongCreditsStore | undefined>(KEY) ?? null;
}

export interface CreditedPerson {
  name: string;
  detail: string | null;
  /** Who says so, ready to show ("MusicBrainz", "the title"). */
  sources: string[];
  /** Their ID on MusicBrainz, when it came from there. */
  mbid: string | null;
}

export interface CreditGroup {
  role: string;
  people: CreditedPerson[];
}

export interface SongCreditsAnswer {
  roles: CreditGroup[];
  /** Sources that couldn't be asked. */
  unreachable: string[];
}

/** A library song, or a stream by its link and names. */
export type CreditsSong =
  | { kind: "track"; track_id: number }
  | { kind: "stream"; url: string; title: string | null; artist: string | null; duration: number | null };

export function creditsSong(item: QueueItem): CreditsSong {
  return item.kind === "track"
    ? { kind: "track", track_id: item.track_id }
    : { kind: "stream", url: item.url, title: item.title, artist: item.artist, duration: item.duration };
}

export function creditsKey(song: CreditsSong): string {
  return song.kind === "track" ? `t:${song.track_id}` : `u:${song.url}`;
}

export class SongCreditsStore {
  /** The switch in Settings; null until read. */
  enabled = $state<boolean | null>(null);
  #asked = new Map<string, Asking<SongCreditsAnswer>>();

  async load() {
    try {
      this.enabled = (await get<{ enabled: boolean }>("/api/song_credits/settings")).enabled;
    } catch {
      this.enabled = null;
    }
  }

  async setEnabled(on: boolean) {
    this.enabled = (await put<{ enabled: boolean }>("/api/song_credits/settings", { enabled: on })).enabled;
  }

  /** A song's credits; `fresh` looks again. */
  credits(song: CreditsSong, fresh = false, leave?: AbortSignal): Promise<SongCreditsAnswer> {
    const key = creditsKey(song);
    const had = this.#asked.get(key);
    if (had && !had.dropped && !fresh) return had.join(leave);
    const q = new URLSearchParams();
    if (song.kind === "track") q.set("track_id", String(song.track_id));
    else {
      q.set("url", song.url);
      if (song.title) q.set("title", song.title);
      if (song.artist) q.set("artist", song.artist);
      if (song.duration != null) q.set("duration", String(song.duration));
    }
    if (fresh) q.set("refresh", "1");
    const asking = new Asking((stop) => get<SongCreditsAnswer>(`/api/song_credits/song?${q}`, stop), leave);
    this.#asked.set(key, asking);
    const drop = () => this.#asked.get(key) === asking && this.#asked.delete(key);
    // A failure, or an answer with a source missing, is asked for again next time.
    asking.answer.then((a) => a.unreachable.length && drop(), drop);
    return asking.join(leave);
  }
}
