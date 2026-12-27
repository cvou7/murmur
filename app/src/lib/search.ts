// Search sources and how a result's library status reads.

import { plainError } from "./plainerror";
import type { DownloadState } from "./library.svelte";
import type { SearchResult, SearchSource, Site } from "./types";

/** Where songs are searched; each is asked on its own. */
// "Songs" says it's YouTube Music's songs.
export type SongSource = "songs" | "videos" | "soundcloud";
export const SOURCES: readonly { id: SongSource; label: string }[] = [
  { id: "songs", label: "YouTube Music songs" },
  { id: "videos", label: "YouTube videos" },
  { id: "soundcloud", label: "SoundCloud" },
];

/**
 * The Library pill: the user's own songs only. It works offline and when a
 * site refuses to answer (a VPN's bot check), and never changes the other
 * pills' results.
 */
export const LIBRARY_PILL: { id: SearchSource; label: string } = { id: "library", label: "Library" };

/** The Top pill: the best of each kind on one page. */
export const TOP_PILL: { id: SearchSource; label: string } = { id: "top", label: "Top" };

/**
 * The Search screen's pills: Top, the song sources, the library, then
 * artists, albums and playlists from both sites (and the library).
 */
// Fewer pills: one Songs pill with a small site filter;
// lyric matches show on Top (its See all opens the full list); Specific
// search is a button by the search box.
export const SONGS_PILL: { id: SearchSource; label: string } = { id: "songs", label: "Songs" };
export const PILLS: readonly { id: SearchSource; label: string }[] = [
  TOP_PILL,
  SONGS_PILL,
  { id: "artists", label: "Artists" },
  { id: "albums", label: "Albums" },
  { id: "playlists", label: "Playlists" },
  LIBRARY_PILL,
];

/** Sources that have no pill but are reached another way (See all, a button). */
export const OFF_PILL: readonly SearchSource[] = ["videos", "soundcloud", "lyrics", "specific"];

/** Whether a pill lists songs from a site (rows, not cards). */
export function isSongSource(s: SearchSource): s is SongSource {
  return s === "songs" || s === "videos" || s === "soundcloud";
}

/** The Lyrics pill, after the others, when the lyrics module is on. */
export const LYRICS_PILL: { id: SearchSource; label: string } = { id: "lyrics", label: "Lyrics" };

/** Specific search: an artist plus a title guess, a year or lyric words. Last. */
export const SPECIFIC_PILL: { id: SearchSource; label: string } = { id: "specific", label: "Advanced search" };

export type ResultStatus =
  | { kind: "none" }
  | { kind: "streaming"; label: string }
  | { kind: "downloading"; label: string; progress: number | null; waiting: boolean }
  | { kind: "failed"; label: string }
  | { kind: "local"; label: string };

/**
 * What a song's status cell says: downloaded ("local"), downloading, a failed
 * download, in the library but streaming only, or nothing. A download seen
 * since the app started wins over what the search answer said.
 */
export function resultStatus(
  r: Pick<SearchResult, "library">,
  download: DownloadState | undefined,
): ResultStatus {
  if (r.library?.downloaded || download?.status === "done") return { kind: "local", label: "Local" };
  if (download?.status === "queued")
    return { kind: "downloading", label: "Waiting to download", progress: null, waiting: true };
  if (download?.status === "downloading") {
    const p = download.progress;
    return {
      kind: "downloading",
      label: p != null ? `Downloading ${Math.round(p * 100)}%` : "Downloading",
      progress: p,
      waiting: false,
    };
  }
  if (download?.status === "failed") return { kind: "failed", label: "Download failed" };
  if (r.library) return { kind: "streaming", label: "Streaming" };
  return { kind: "none" };
}

/** The site a song comes from, from its library source ("youtube", "soundcloud", "local"). */
export function siteOf(source: string | null | undefined): Site | null {
  return source === "youtube" || source === "soundcloud" ? source : null;
}

/** The Source column's mark: a site, or "local" for a file with no link. */
export function sourceMark(source: string | null | undefined): Site | "local" | null {
  return source === "local" ? "local" : siteOf(source);
}

/**
 * A search error in plain words. Connection problems and YouTube's bot
 * check (common on a VPN) get a short sentence; anything else is shown as
 * the backend wrote it. The full text stays available as a tooltip.
 */
export function plainSearchError(message: string, where = "the site"): string {
  const m = message.toLowerCase();
  if (m.includes("not a bot") || (m.includes("sign in to confirm") && !m.includes("your age")))
    return `YouTube asked to confirm you're not a bot (this often happens on a VPN). Try again later or from another connection.`;
  if (
    m.includes("error sending request") ||
    m.includes("unable to connect") ||
    m.includes("connection failed") ||
    m.includes("timed out") ||
    m.includes("dns error") ||
    m.includes("failed to resolve") ||
    m.includes("getaddrinfo")
  )
    return `Couldn't reach ${where}. Check your internet connection or VPN, then search again.`;
  return plainError(message).text;
}
