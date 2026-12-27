// The Stats page and Wrapped: the periods they cover and what's
// worked out from the backend's report. Days, hours and weeks are the user's
// local time, which is why this is done here. Nothing is estimated: a number
// that can't be known is left out.

import { coverUrl } from "./api";
import { artistNames, nameKey, type Artists } from "./artists.svelte";
import { trackRow } from "./pages";
import type { SearchResult, Track } from "./types";

export interface StatSong {
  track_id: number | null;
  /** `local`, `youtube` or `soundcloud`; empty when only a service knows it. */
  source: string;
  url: string | null;
  title: string;
  artist: string | null;
  album: string | null;
  duration: number | null;
  rating: number | null;
  /** When it was rated, if that falls in the period. */
  rated_at: number | null;
  /** Played before the period began. */
  earlier: boolean;
}

export interface StatEvent {
  /** Unix seconds. */
  at: number;
  song: number;
  skip: boolean;
  /** Seconds really heard; null when it wasn't measured. */
  heard: number | null;
  from: string;
}

export interface Report {
  songs: StatSong[];
  events: StatEvent[];
  /** All time: plays from another player with no date, per song. */
  undated: [number, number][];
  earlier_artists: [number | null, string][];
  first_play: number | null;
}

export type PeriodKind = "week" | "month" | "year" | "all" | "custom";

export interface Period {
  kind: PeriodKind;
  /** Any day inside the week, month or year shown. */
  day: Date;
  /** Custom: first and last day, both included, `2026-12-01`. */
  first: string;
  last: string;
}

export interface Range {
  /** Unix seconds; null is open. */
  from: number | null;
  to: number | null;
}

const pad = (n: number) => String(n).padStart(2, "0");
export const dayKey = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;

/** Local midnight of `2026-12-01`, or null when it isn't a date. */
export function parseDay(s: string): Date | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(s);
  if (!m) return null;
  const d = new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3]));
  return dayKey(d) === s ? d : null;
}

const midnight = (d: Date, days = 0) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + days);
/** Weeks start on Sunday. */
const weekStart = (d: Date) => midnight(d, -d.getDay());
const secs = (d: Date) => Math.floor(d.getTime() / 1000);

export function newPeriod(kind: PeriodKind, now: Date = new Date()): Period {
  return { kind, day: midnight(now), first: dayKey(midnight(now, -29)), last: dayKey(now) };
}

/** Null when the custom dates aren't a range yet. */
export function range(p: Period): Range | null {
  const d = p.day;
  const span = (a: Date, b: Date): Range => ({ from: secs(a), to: secs(b) });
  if (p.kind === "all") return { from: null, to: null };
  if (p.kind === "week") return span(weekStart(d), midnight(weekStart(d), 7));
  if (p.kind === "month") return span(new Date(d.getFullYear(), d.getMonth(), 1), new Date(d.getFullYear(), d.getMonth() + 1, 1));
  if (p.kind === "year") return span(new Date(d.getFullYear(), 0, 1), new Date(d.getFullYear() + 1, 0, 1));
  const first = parseDay(p.first);
  const last = parseDay(p.last);
  if (!first || !last || first > last) return null;
  return span(first, midnight(last, 1));
}

/** The period one step back (-1) or forward (+1). */
export function step(p: Period, by: -1 | 1): Period {
  const d = p.day;
  const day =
    p.kind === "week" ? midnight(d, 7 * by) : p.kind === "month" ? new Date(d.getFullYear(), d.getMonth() + by, 1) : new Date(d.getFullYear() + by, 0, 1);
  return { ...p, day };
}

const shortDay = (d: Date) => d.toLocaleDateString(undefined, { month: "short", day: "numeric" });

export function periodLabel(p: Period): string {
  const d = p.day;
  if (p.kind === "week") {
    const a = weekStart(d);
    const b = midnight(a, 6);
    return `${shortDay(a)} – ${shortDay(b)}, ${b.getFullYear()}`;
  }
  if (p.kind === "month") return d.toLocaleDateString(undefined, { month: "long", year: "numeric" });
  if (p.kind === "year") return String(d.getFullYear());
  return "All time";
}

// ----- What's worked out ------------------------------------------------

export interface SongCount {
  index: number;
  song: StatSong;
  plays: number;
  /** Seconds, of what was measured. */
  heard: number;
}

export interface Ranked {
  key: string;
  name: string;
  /** An album's artist. */
  by: string | null;
  plays: number;
  songs: number;
  /** A library song that stands for it, for a picture. */
  trackId: number | null;
}

export interface Bar {
  label: string;
  /** Said in full on hover. */
  title: string;
  plays: number;
}

export interface Summary {
  plays: number;
  skips: number;
  /** Seconds, over the plays and skips it was measured for. */
  heard: number;
  /** Dated plays whose length heard isn't known. */
  unmeasured: number;
  /** Plays from another player with no date (all time only). */
  undated: number;
  songs: SongCount[];
  artists: Ranked[];
  albums: Ranked[];
  hours: number[];
  /** Sunday first. */
  weekdays: number[];
  /** Plays by where they played from. */
  sources: { name: string; plays: number }[];
  busiest: { day: Date; plays: number } | null;
  /** The longest run of days in a row with a play. */
  streak: number;
  /** Artists never played before the period; null when history doesn't
   *  reach back far enough to say. */
  newArtists: Ranked[] | null;
  /** Songs rated in the period, best first. */
  rated: SongCount[];
}

/** One name per artist, as every list shows them. */
export function artistsOf(song: Pick<StatSong, "track_id" | "artist">, lib: Pick<Artists, "known" | "creditsOf"> | null): string[] {
  const credits = song.track_id != null && lib ? lib.creditsOf({ id: song.track_id, artist: song.artist }) : [];
  const pieces = credits.length ? credits : song.artist ? [{ text: song.artist, page: null }] : [];
  const seen = new Set<string>();
  return artistNames(pieces, lib)
    .map((c) => c.text)
    .filter((n) => {
      const k = nameKey(n);
      if (!k || seen.has(k)) return false;
      seen.add(k);
      return true;
    });
}

const SOURCE: Record<string, string> = {
  local: "Your files",
  youtube: "YouTube",
  soundcloud: "SoundCloud",
  lastfm: "Last.fm",
  listenbrainz: "ListenBrainz",
};

const byPlays = <T extends { plays: number }>(name: (t: T) => string) => (a: T, b: T) => b.plays - a.plays || name(a).localeCompare(name(b));

/** How far back history has to go before "new to you" means anything. */
const NEW_NEEDS_DAYS = 30;

export function summarize(r: Report, from: number | null, lib: Pick<Artists, "known" | "creditsOf"> | null): Summary {
  const count = r.songs.map(() => ({ plays: 0, heard: 0 }));
  const hours = Array<number>(24).fill(0);
  const weekdays = Array<number>(7).fill(0);
  const days = new Map<string, { day: Date; plays: number }>();
  const sources = new Map<string, number>();
  let plays = 0;
  let skips = 0;
  let heard = 0;
  let unmeasured = 0;
  for (const e of r.events) {
    if (e.heard != null) {
      heard += e.heard;
      count[e.song].heard += e.heard;
    }
    if (e.skip) {
      skips++;
      continue;
    }
    if (e.heard == null) unmeasured++;
    plays++;
    count[e.song].plays++;
    const d = new Date(e.at * 1000);
    hours[d.getHours()]++;
    weekdays[d.getDay()]++;
    const key = dayKey(d);
    const day = days.get(key) ?? { day: midnight(d), plays: 0 };
    day.plays++;
    days.set(key, day);
    const source = SOURCE[e.from] ?? e.from;
    sources.set(source, (sources.get(source) ?? 0) + 1);
  }
  let undated = 0;
  for (const [i, n] of r.undated) {
    count[i].plays += n;
    undated += n;
  }
  plays += undated;

  const all: SongCount[] = r.songs.map((song, index) => ({ index, song, ...count[index] }));
  const songs = all.filter((s) => s.plays > 0).sort(byPlays<SongCount>((s) => s.song.title));

  const artists = new Map<string, Ranked>();
  const albums = new Map<string, Ranked>();
  const add = (map: Map<string, Ranked>, key: string, name: string, by: string | null, s: SongCount) => {
    const a = map.get(key) ?? { key, name, by, plays: 0, songs: 0, trackId: null };
    a.plays += s.plays;
    a.songs++;
    a.trackId ??= s.song.track_id;
    map.set(key, a);
  };
  // Songs come most played first, so the picture and spelling are the favourite's.
  for (const s of songs) {
    const names = artistsOf(s.song, lib);
    for (const n of names) add(artists, nameKey(n), n, null, s);
    const album = s.song.album?.trim();
    // A release named like its song is how sites list a single.
    if (album && names.length && nameKey(album) !== nameKey(s.song.title)) add(albums, `${nameKey(names[0])}\u001f${nameKey(album)}`, album, names[0], s);
  }
  const ranked = (m: Map<string, Ranked>) => [...m.values()].sort(byPlays<Ranked>((a) => a.name));

  let busiest: Summary["busiest"] = null;
  let streak = 0;
  let run = 0;
  let previous: Date | null = null;
  for (const d of [...days.values()].sort((a, b) => a.day.getTime() - b.day.getTime())) {
    if (!busiest || d.plays > busiest.plays) busiest = d;
    run = previous && dayKey(midnight(previous, 1)) === dayKey(d.day) ? run + 1 : 1;
    streak = Math.max(streak, run);
    previous = d.day;
  }

  let newArtists: Ranked[] | null = null;
  if (from != null && r.first_play != null && from - r.first_play >= NEW_NEEDS_DAYS * 86_400) {
    const known = new Set<string>();
    for (const [track_id, artist] of r.earlier_artists) for (const n of artistsOf({ track_id, artist }, lib)) known.add(nameKey(n));
    newArtists = ranked(artists).filter((a) => !known.has(a.key));
  }

  const rated = all
    .filter((s) => s.song.rated_at != null && s.song.rating != null)
    .sort((a, b) => b.song.rating! - a.song.rating! || b.plays - a.plays || a.song.title.localeCompare(b.song.title));

  return {
    plays,
    skips,
    heard,
    unmeasured,
    undated,
    songs,
    artists: ranked(artists),
    albums: ranked(albums),
    hours,
    weekdays,
    sources: [...sources].map(([name, plays]) => ({ name, plays })).sort(byPlays<{ name: string; plays: number }>((s) => s.name)),
    busiest,
    streak,
    newArtists,
    rated,
  };
}

/** Bars over time: by day for up to two months, by week up to half a year,
 *  by month up to three years, then by year. Days with nothing stay as gaps. */
export function timeline(events: StatEvent[], r: Range, now: Date = new Date()): Bar[] {
  const played = events.filter((e) => !e.skip);
  if (!played.length) return [];
  const start = midnight(new Date((r.from ?? played[0].at) * 1000));
  // The whole week, month or year is drawn, but nothing past today otherwise.
  const open = r.to == null;
  const end = open ? midnight(now, 1) : new Date(r.to! * 1000);
  const days = Math.max(1, Math.round((end.getTime() - start.getTime()) / 86_400_000));
  const unit = days <= 62 ? "day" : days <= 190 ? "week" : days <= 1100 ? "month" : "year";
  const floor = (d: Date) =>
    unit === "day" ? midnight(d) : unit === "week" ? weekStart(d) : unit === "month" ? new Date(d.getFullYear(), d.getMonth(), 1) : new Date(d.getFullYear(), 0, 1);
  const next = (d: Date) =>
    unit === "day" ? midnight(d, 1) : unit === "week" ? midnight(d, 7) : unit === "month" ? new Date(d.getFullYear(), d.getMonth() + 1, 1) : new Date(d.getFullYear() + 1, 0, 1);
  const counts = new Map<number, number>();
  for (const e of played) {
    const k = floor(new Date(e.at * 1000)).getTime();
    counts.set(k, (counts.get(k) ?? 0) + 1);
  }
  const bars: Bar[] = [];
  for (let d = floor(start); d < end; d = next(d)) {
    const label =
      unit === "month" ? d.toLocaleDateString(undefined, { month: "short" }) : unit === "year" ? String(d.getFullYear()) : shortDay(d);
    const title =
      unit === "month"
        ? d.toLocaleDateString(undefined, { month: "long", year: "numeric" })
        : unit === "year"
          ? String(d.getFullYear())
          : `${unit === "week" ? "Week of " : ""}${d.toLocaleDateString(undefined, { month: "short", day: "numeric", year: "numeric" })}`;
    bars.push({ label, title, plays: counts.get(d.getTime()) ?? 0 });
  }
  return bars;
}

/** "3 h 12 min", "45 min", "under a minute". */
export function duration(seconds: number): string {
  const min = Math.floor(seconds / 60);
  if (min < 1) return "under a minute";
  if (min < 60) return `${min} min`;
  const h = Math.floor(min / 60);
  return `${h.toLocaleString()} h ${min % 60} min`;
}

export const counted = (n: number, one: string, many = `${one}s`) => `${n.toLocaleString()} ${n === 1 ? one : many}`;

/** "9 PM" in the user's way of writing times. */
export const hourName = (h: number) => new Date(2000, 0, 1, h).toLocaleTimeString(undefined, { hour: "numeric" });

export const WEEKDAYS = Array.from({ length: 7 }, (_, i) => new Date(2024, 0, 7 + i).toLocaleDateString(undefined, { weekday: "long" }));

/** The most common, or null when there's nothing. */
export function peak(counts: number[]): number | null {
  const max = Math.max(0, ...counts);
  return max ? counts.indexOf(max) : null;
}

/** A song as a row in the usual song list, with its plays in the Plays column. */
export function statRow(s: SongCount, library: Map<number, Track>, lib: Pick<Artists, "creditsOf"> | null): SearchResult {
  const t = s.song.track_id != null ? library.get(s.song.track_id) : undefined;
  const base: SearchResult = t
    ? trackRow(t, lib?.creditsOf(t) ?? [])
    : {
        url: s.song.url ?? `murmur:stats/${s.index}`,
        source_id: "",
        title: s.song.title || s.song.url || "Unknown song",
        artist: s.song.artist,
        album: s.song.album,
        duration: s.song.duration,
        cover_url: s.song.track_id != null ? coverUrl(s.song.track_id) : null,
        library: null,
        artist_page: null,
        release_page: null,
        plays: null,
        track_number: null,
        // Known only by name (an imported play): shown, never played.
        unavailable: !s.song.url,
      };
  return { ...base, plays: s.plays.toLocaleString() };
}

// ----- On this day -------------------------------------------------------

export interface DaySong {
  track_id: number | null;
  source: string;
  url: string | null;
  title: string;
  artist: string | null;
  duration: number | null;
  plays: number;
}

export interface PastDay {
  from: number;
  played: DaySong[];
  added: DaySong[];
}

/** How far back "On this day" looks. */
const YEARS_BACK = 30;

/** Today's date in each earlier year, as `from:to`. A 29 February only has
 *  leap years. */
export function pastDays(now: Date = new Date()): string {
  const out: string[] = [];
  for (let back = 1; back <= YEARS_BACK; back++) {
    const day = new Date(now.getFullYear() - back, now.getMonth(), now.getDate());
    if (day.getDate() === now.getDate()) out.push(`${secs(day)}:${secs(midnight(day, 1))}`);
  }
  return out.join(",");
}

export function daySongRow(s: DaySong, library: Map<number, Track>): SearchResult {
  const song = { ...s, album: null, rating: null, rated_at: null, earlier: false };
  return statRow({ index: 0, song, plays: s.plays, heard: 0 }, library, null);
}
