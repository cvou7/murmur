// History: every song that started playing, newest first,
// grouped by day, so a song heard once and forgotten can be found again.

import { formatDate } from "./dates";
import { coverUrl } from "./api";
import { trackRow } from "./pages";
import type { HistoryEntry, SearchResult, Track, WhichHistory } from "./types";

export interface Day {
  /** Local date, `2026-12-16`. */
  key: string;
  label: string;
  entries: HistoryEntry[];
}

const pad = (n: number) => String(n).padStart(2, "0");
const dayKey = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;

/** "Today", "Yesterday", the weekday for the last week, else "2026, Dec 5". */
export function dayLabel(d: Date, now: Date = new Date()): string {
  const start = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const days = Math.round((start(now) - start(d)) / 86_400_000);
  if (days === 0) return "Today";
  if (days === 1) return "Yesterday";
  if (days > 1 && days < 7) return d.toLocaleDateString(undefined, { weekday: "long" });
  return formatDate(d);
}

/** Groups entries (already newest first) by the day they were played, in local time. */
export function byDay(entries: HistoryEntry[], now: Date = new Date()): Day[] {
  const days: Day[] = [];
  for (const e of entries) {
    const d = new Date(e.played_at);
    const key = Number.isNaN(d.getTime()) ? "unknown" : dayKey(d);
    let day = days[days.length - 1];
    if (!day || day.key !== key) {
      day = { key, label: key === "unknown" ? "Earlier" : dayLabel(d, now), entries: [] };
      days.push(day);
    }
    day.entries.push(e);
  }
  return days;
}

const SERVICE: Record<string, string> = { lastfm: "Last.fm", listenbrainz: "ListenBrainz" };

/** "3:42 PM", with where an imported play came from. */
export function playedAt(e: HistoryEntry): string {
  const d = new Date(e.played_at);
  const time = Number.isNaN(d.getTime()) ? "" : d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
  return e.imported ? [time, SERVICE[e.imported] ?? e.imported].filter(Boolean).join(" · ") : time;
}

/** An entry as a song row: its library entry when it has one (so it plays,
 * rates and menus like any library song), else what the log kept. */
export function asRow(e: HistoryEntry, library: Map<number, Track>): SearchResult {
  const t = e.track_id != null ? library.get(e.track_id) : undefined;
  const base: SearchResult = t
    ? trackRow(t)
    : {
        url: e.url ?? `murmur:history/${e.key}`,
        source_id: "",
        title: e.title || e.url || "Unknown song",
        artist: e.artist,
        album: e.album,
        duration: e.duration,
        cover_url: e.track_id != null ? coverUrl(e.track_id) : null,
        library: null,
        artist_page: null,
        release_page: null,
        plays: null,
        track_number: null,
      };
  // The log's source, so a library song from YouTube doesn't read as a file.
  return { ...base, plays: playedAt(e), source: t ? t.source : e.source };
}

/** The stretches the delete dialog offers. */
export type Stretch = "hour" | "today" | "days" | "all";

/** What the backend is asked to delete, in Unix seconds and local days; null
 * while the chosen days aren't a range yet. */
export function span(kind: Stretch, first: string, last: string, now: Date = new Date()): WhichHistory | null {
  if (kind === "all") return "all";
  const seconds = (d: Date) => Math.floor(d.getTime() / 1000);
  // A second past now, so the song that just started goes too.
  const until = seconds(now) + 1;
  if (kind === "hour") return { between: { from: until - 3601, to: until } };
  if (kind === "today") return { between: { from: seconds(new Date(now.getFullYear(), now.getMonth(), now.getDate())), to: until } };
  if (!first || !last || first > last) return null;
  const from = new Date(`${first}T00:00:00`);
  const to = new Date(`${last}T00:00:00`);
  to.setDate(to.getDate() + 1);
  return { between: { from: seconds(from), to: seconds(to) } };
}

/** History pages on screen, told when a deletion is undone. */
export const restored = new Set<() => void>();
