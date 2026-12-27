// Song ratings as the UI sees them: 0.0 to 10.0 in steps of
// 0.1, empty when unrated, and "don't count" for album scores. The backend's
// `ratings` module owns the data and works out album and artist scores; this
// keeps a copy of every rating so lists can show and sort them, and opens
// the one rating box that the menus and the R key share.

import { getContext, setContext } from "svelte";
import { get, post } from "./api";
import type { Library } from "./library.svelte";
import type { Undo } from "./undo.svelte";

const KEY = Symbol("ratings");

export function provideRatings(r: Ratings) {
  setContext(KEY, r);
}

/** Ratings, or null when the module is off: no rating column, box or menu item then. */
export function useRatings(): Ratings | null {
  return getContext<Ratings | undefined>(KEY) ?? null;
}

export interface SongRating {
  track_id: number;
  rating: number | null;
  counts: boolean;
}

/** A release's or artist's score from the backend. */
export interface Score {
  score: number | null;
  rated: number;
  total: number;
}

export interface ArtistScore {
  score: number | null;
  albums: ({ album: string | null } & Score)[];
}

/** "7.4"; always one decimal, so a column of ratings lines up. */
export function formatRating(r: number | null | undefined): string {
  return r == null ? "" : r.toFixed(1);
}

/**
 * What the user typed, as a rating: a number from 0 to 10, a comma or a
 * point for the decimal, rounded to one decimal. Empty clears the rating
 * (null); anything else that isn't a rating is undefined.
 */
export function parseRating(text: string): number | null | undefined {
  const t = text.trim().replace(",", ".");
  if (t === "" || t === "-" || t === "–") return null;
  if (!/^\d{1,2}(\.\d*)?$|^\.\d+$/.test(t)) return undefined;
  const v = Number(t);
  if (!Number.isFinite(v) || v < 0 || v > 10) return undefined;
  const r = Math.round(v * 10) / 10;
  // There is no 0.0: 0 means unrated.
  return r === 0 ? null : r;
}

/** A rating moved by `steps` tenths, kept within 0.1 to 10; going below
 *  0.1 makes it unrated (there is no 0.0). Unrated goes up from 5.0, and
 *  stays unrated going down. */
export function nudge(r: number | null, steps: number): number | null {
  if (r == null) return steps > 0 ? 5 : null;
  const v = Math.round((r + steps / 10) * 10) / 10;
  return v < 0.1 ? null : Math.min(10, v);
}

/** "7.4 · 3 of 12 rated" until every song that counts is rated, then "7.4". */
export function scoreText(s: Score | null): string | null {
  if (!s || s.score == null) return null;
  const n = formatRating(s.score);
  return s.rated < s.total ? `${n} · ${s.rated} of ${s.total} rated` : n;
}

/** Where the shared rating box opens, and for which songs. */
export interface RatingAsk {
  ids: number[];
  x: number;
  y: number;
}

export class Ratings {
  /** By library ID; songs that aren't here are unrated and count. */
  byTrack = $state<Record<number, SongRating>>({});
  /** Goes up on every change, so scores shown on pages are fetched again. */
  version = $state(0);
  /** The rating box opened from a menu, when it's open. */
  asking = $state<RatingAsk | null>(null);
  /** The player bar's box opens when this goes up (the R key). */
  rateNow = $state(0);
  #library: Library;
  #pointer = { x: 0, y: 0 };

  #undo: Undo | null;

  constructor(library: Library, undo: Undo | null = null) {
    this.#library = library;
    this.#undo = undo;
  }

  async load() {
    try {
      const r = await get<{ ratings: SongRating[] }>("/api/ratings");
      const next: Record<number, SongRating> = {};
      for (const s of r.ratings) next[s.track_id] = s;
      this.byTrack = next;
      this.version++;
    } catch (e) {
      this.#library.say(e);
    }
  }

  /** Remembers where the pointer last went down, so a box opened from a menu item opens there. */
  trackPointer(e: PointerEvent) {
    this.#pointer = { x: e.clientX, y: e.clientY };
  }

  rating(id: number | null | undefined): number | null {
    return id == null ? null : (this.byTrack[id]?.rating ?? null);
  }

  counts(id: number | null | undefined): boolean {
    return id == null ? true : (this.byTrack[id]?.counts ?? true);
  }

  /** Rates the songs (null clears). Shown at once; put back if the backend says no. */
  set(ids: number[], rating: number | null) {
    return this.#change(ids, { rating });
  }

  setCounts(ids: number[], counts: boolean) {
    return this.#change(ids, { counts });
  }

  async #change(ids: number[], change: { rating?: number | null; counts?: boolean }, record = true) {
    if (!ids.length) return;
    const before = ids.map((id) => this.byTrack[id]);
    const next = { ...this.byTrack };
    for (const id of ids) {
      const was = next[id] ?? { track_id: id, rating: null, counts: true };
      next[id] = { ...was, ...change };
    }
    this.byTrack = next;
    this.version++;
    try {
      const r = await post<{ ratings: SongRating[] }>("/api/ratings", { track_ids: ids, ...change });
      const after = { ...this.byTrack };
      for (const s of r.ratings) after[s.track_id] = s;
      this.byTrack = after;
      if (record) this.#remember(ids, before, change);
    } catch (e) {
      const back = { ...this.byTrack };
      ids.forEach((id, i) => {
        if (before[i]) back[id] = before[i];
        else delete back[id];
      });
      this.byTrack = back;
      this.version++;
      this.#library.say(e);
    }
  }

  /**
   * Ctrl+Z puts the songs back as they were: those that shared an old rating
   * (or an old "counts") are set together.
   */
  #remember(ids: number[], before: (SongRating | undefined)[], change: { rating?: number | null; counts?: boolean }) {
    if (!this.#undo) return;
    const groups = new Map<string, { ids: number[]; value: number | null | boolean }>();
    const field = change.rating !== undefined ? "rating" : "counts";
    ids.forEach((id, i) => {
      const was = field === "rating" ? (before[i]?.rating ?? null) : (before[i]?.counts ?? true);
      const g = groups.get(String(was)) ?? { ids: [], value: was };
      g.ids.push(id);
      groups.set(String(was), g);
    });
    const text = field === "rating" ? "Changed a rating" : "Changed whether a song counts";
    this.#undo.push(
      text,
      async () => {
        for (const g of groups.values())
          await this.#change(g.ids, field === "rating" ? { rating: g.value as number | null } : { counts: g.value as boolean }, false);
      },
      false,
    );
  }

  /** Gives each song its own rating in one go, all or nothing (battle
   *  mode's suggestions once accepted). Throws when the backend says no. */
  async setEach(each: { track_id: number; rating: number }[]) {
    if (!each.length) return;
    const r = await post<{ ratings: SongRating[] }>("/api/ratings/each", { ratings: each });
    const after = { ...this.byTrack };
    for (const s of r.ratings) after[s.track_id] = s;
    this.byTrack = after;
    this.version++;
  }

  /** Opens the rating box for these songs where the pointer last went down. */
  ask(ids: number[]) {
    if (!ids.length) return;
    this.asking = { ids, ...this.#pointer };
  }

  async releaseScore(songs: { track_id: number | null; duration: number | null }[]): Promise<Score | null> {
    if (!songs.length) return null;
    try {
      return await post<Score>("/api/ratings/release", { songs });
    } catch {
      return null;
    }
  }

  async artistScore(name: string): Promise<ArtistScore | null> {
    if (!name.trim()) return null;
    try {
      return await get<ArtistScore>(`/api/ratings/artist?name=${encodeURIComponent(name)}`);
    } catch {
      return null;
    }
  }
}
