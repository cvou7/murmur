// Specific search: an artist plus what you
// remember, a title guess, a year or a few words of the lyrics. Neither
// YouTube Music nor SoundCloud can search by field, so Murmur asks them for
// the artist (and the title guess, or the lyric words, which YouTube Music
// does find songs by), keeps only songs credited to that artist, and narrows
// them down itself. A song whose year or lyrics can't be found is left out,
// never guessed in.
import { matches, normalize, query } from "./find";
import { artistNames } from "./artists.svelte";
import type { SearchResult, Track } from "./types";

export type SpecificSource = "youtube" | "soundcloud" | "library";
export const ALL_SOURCES: readonly SpecificSource[] = ["youtube", "soundcloud", "library"];

export interface SpecificQuery {
  /** One artist, or several separated by commas: songs credited to all of them. */
  artist: string;
  title: string;
  /** A year, as typed; empty for any. */
  year: string;
  lyric: string;
  /** Where to look, each picked on or off; all of them when left out. */
  sources?: SpecificSource[];
  /** Length bounds as typed ("2:30", or minutes); empty for none. */
  minLength?: string;
  maxLength?: string;
}

/** The artists asked for: the Artist field split at commas. */
export function artistsOf(q: Pick<SpecificQuery, "artist">): string[] {
  return q.artist
    .split(",")
    .map((a) => a.trim())
    .filter(Boolean);
}

/** A length as typed, in seconds: "2:30", "1:02:00", or plain minutes ("3"). */
export function parseLength(s: string | undefined): number | null {
  const t = (s ?? "").trim();
  if (!t) return null;
  if (/^\d+(\.\d+)?$/.test(t)) return Math.round(Number(t) * 60);
  if (!/^\d+(:[0-5]\d){1,2}$/.test(t)) return null;
  return t.split(":").reduce((acc, p) => acc * 60 + Number(p), 0);
}

const lengthOk = (s: string | undefined) => !(s ?? "").trim() || parseLength(s) != null;

/** The song's length fits the bounds; unknown lengths don't fit a bound. */
export function lengthFits(seconds: number | null, q: Pick<SpecificQuery, "minLength" | "maxLength">): boolean {
  const lo = parseLength(q.minLength);
  const hi = parseLength(q.maxLength);
  if (lo == null && hi == null) return true;
  if (seconds == null) return false;
  return (lo == null || seconds >= lo) && (hi == null || seconds <= hi);
}

/** Most songs read from each site, and most whose lyrics are read. */
export const MAX_PER_SITE = 60;
export const MAX_LYRIC_CHECKS = 30;

const compact = (s: string) => normalize(s).replace(/ /g, "");

/** What each site is asked for. */
export function siteQuery(q: SpecificQuery): string {
  const more = q.title.trim() || q.lyric.trim();
  return [...artistsOf(q), more].filter(Boolean).join(" ");
}

export function parseYear(s: string): number | null {
  const t = s.trim();
  if (!/^\d{4}$/.test(t)) return null;
  const y = Number(t);
  return y >= 1900 && y <= 2200 ? y : null;
}

/** Whether the asked query can run: an artist, and a valid year if one. */
export function ready(q: SpecificQuery): boolean {
  return (
    artistsOf(q).some((a) => !!query(a)) &&
    (q.sources ?? ALL_SOURCES).length > 0 &&
    (!q.year.trim() || parseYear(q.year) != null) &&
    lengthOk(q.minLength) &&
    lengthOk(q.maxLength)
  );
}

/** The names credited on a row, split the way artist lines are shown
 * (commas, "&", "feat." and so on). */
export function creditedNames(r: Pick<SearchResult, "artist" | "artists">): string[] {
  const pieces = r.artists?.length ? r.artists : r.artist ? [{ text: r.artist, page: null }] : [];
  return artistNames(pieces, null).map((c) => c.text);
}

/** Credited to the artist: one of the names is theirs, spaces and case
 * aside. Several artists (commas): every one of them is credited. */
export function byArtist(names: readonly string[], artist: string): boolean {
  const wants = artistsOf({ artist }).map(compact).filter(Boolean);
  const have = new Set(names.map(compact));
  return wants.length > 0 && wants.every((w) => have.has(w));
}

/** The title guess fits, the same forgiving way lists are searched. */
export function titleFits(title: string, guess: string): boolean {
  const q = query(guess);
  return !q || matches(q, [title]);
}

export interface Narrowed<T> {
  kept: T[];
  /** Left out because their year isn't known. */
  noYear: number;
}

/** Keeps the rows by the artist, fitting the title guess and the year. */
export function narrow<T>(
  rows: readonly T[],
  q: SpecificQuery,
  get: {
    names: (r: T) => string[];
    title: (r: T) => string;
    year: (r: T) => number | null;
    length?: (r: T) => number | null;
  },
): Narrowed<T> {
  const year = parseYear(q.year);
  let noYear = 0;
  const kept = rows.filter((r) => {
    if (!byArtist(get.names(r), q.artist) || !titleFits(get.title(r), q.title)) return false;
    if (!lengthFits(get.length?.(r) ?? null, q)) return false;
    if (year == null) return true;
    const y = get.year(r);
    if (y == null) noYear++;
    return y === year;
  });
  return { kept, noYear };
}

/** Library songs by the artist that fit the title guess. Library files
 * carry no year here, so a year leaves them out (counted). */
export function narrowLibrary(
  tracks: readonly Track[],
  q: SpecificQuery,
  credits: Record<number, string[]> | null,
): Narrowed<Track> {
  return narrow(tracks, q, {
    names: (t) => credits?.[t.id] ?? creditedNames({ artist: t.artist, artists: [] }),
    title: (t) => t.title,
    year: () => null,
    length: (t) => t.duration,
  });
}
