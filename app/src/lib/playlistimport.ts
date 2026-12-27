// Importing a playlist from a link.
//
// The backend's `playlist_import` module reads the playlist and matches each
// song to the library. Songs it can't match there and that have no stream of
// their own (Spotify and Apple Music songs, SoundCloud songs protected by
// DRM) are looked up here through the search module's routes, YouTube Music
// first, then SoundCloud, and the backend judges the results by the same
// exact rule. Nothing is guessed: what isn't certain waits for the user.
// Import then saves through the playlists module and the library, and
// records here what it made so Undo can remove exactly that.

import { del, get, patch, post } from "./api";
import type { SearchResult, SearchResults } from "./types";

export type Site = "youtube" | "soundcloud" | "spotify" | "apple_music";

export interface Link {
  site: Site;
  kind: "playlist" | "album";
  url: string;
}

export interface Stream {
  url: string;
  source: string;
  source_id: string | null;
}

export interface LibSong {
  track_id: number;
  title: string;
  artist: string | null;
  duration: number | null;
  downloaded: boolean;
}

export type LibraryMatch =
  | { kind: "matched"; song: LibSong }
  | { kind: "choose"; options: LibSong[] }
  | { kind: "none" };

export interface Item {
  index: number;
  title: string;
  artists: string[];
  artist: string | null;
  album: string | null;
  duration: number | null;
  cover: string | null;
  stream: Stream | null;
  unavailable: boolean;
  protected: boolean;
  library: LibraryMatch;
}

export interface Review {
  link: Link;
  site_name: string;
  title: string;
  owner: string | null;
  cover: string | null;
  total: number | null;
  notice: string | null;
  items: Item[];
}

export interface Job {
  id: number;
  state: "reading" | "done" | "failed" | "cancelled";
  done: number;
  total: number;
  error: string | null;
  review: Review | null;
}

/** A song that didn't go in, with what's needed to find it later. */
export interface LeftOut {
  index: number;
  title: string;
  artist: string | null;
  artists: string[];
  album: string | null;
  duration: number | null;
  cover: string | null;
  stream: Stream | null;
  protected: boolean;
  unavailable: boolean;
  /** The user chose "Leave out": not counted as missing. */
  skipped: boolean;
  options: Option[];
}

export interface Record {
  link: string;
  site: string;
  name: string;
  playlist_id: number;
  added_track_ids: number[];
  songs: number;
  left_out: LeftOut[];
  /** Which library entry each song of the source became. */
  placed: { index: number; track_id: number }[];
}

export interface Import {
  id: number;
  imported_at: string;
  undone_at: string | null;
  record: Record;
}

/** Where a song will come from. */
export type Option =
  | { kind: "library"; song: LibSong }
  | { kind: "stream"; site: "youtube" | "soundcloud"; song: SearchResult; own?: boolean; manual?: boolean };

export type Choice = Option | { kind: "skip" };

export interface Row {
  item: Item;
  /** What it will be; null while undecided. */
  choice: Choice | null;
  /** What the user can pick from. */
  options: Option[];
  /** Being looked up on the sites. */
  finding: boolean;
  /** Decided by the user rather than by the rule. */
  picked: boolean;
}

export type Status = "library" | "youtube" | "soundcloud" | "pick" | "missing" | "skip" | "finding";

export function status(r: Row): Status {
  if (r.finding) return "finding";
  const c = r.choice;
  if (c?.kind === "skip") return "skip";
  if (c?.kind === "library") return "library";
  if (c?.kind === "stream") return c.site;
  return r.options.length ? "pick" : "missing";
}

export const STATUS_LABEL: { [k in Status]: string } = {
  library: "In your library",
  youtube: "YouTube Music",
  soundcloud: "SoundCloud",
  pick: "Pick one",
  missing: "Not found",
  skip: "Left out",
  finding: "Looking…",
};

/** The song's own stream as something the library can add. */
export function ownStream(it: Item): SearchResult | null {
  if (!it.stream || it.unavailable) return null;
  return {
    url: it.stream.url,
    source_id: it.stream.source_id ?? "",
    title: it.title,
    artist: it.artist,
    album: it.album,
    duration: it.duration,
    cover_url: it.cover,
    library: null,
    artist_page: null,
    plays: null,
    track_number: null,
  };
}

/** The first look at each song, from what the backend found. Songs that
 * need the sites come back with `finding` set. */
export function firstRows(review: Review, searchOn: boolean): Row[] {
  return review.items.map((item) => {
    const row: Row = { item, choice: null, options: [], finding: false, picked: false };
    const own = ownStream(item);
    const site = item.stream?.source === "soundcloud" ? "soundcloud" : "youtube";
    const ownOption: Option | null = own && !item.protected ? { kind: "stream", site, song: own, own: true } : null;
    if (item.unavailable) return row;
    const lib = item.library;
    if (lib.kind === "matched") {
      row.choice = { kind: "library", song: lib.song };
      row.options = [{ kind: "library", song: lib.song }, ...(ownOption ? [ownOption] : [])];
    } else if (lib.kind === "choose") {
      row.options = [...lib.options.map((song) => ({ kind: "library" as const, song })), ...(ownOption ? [ownOption] : [])];
      row.finding = !ownOption && searchOn;
    } else if (ownOption) {
      row.choice = ownOption;
      row.options = [ownOption];
    } else {
      row.finding = searchOn;
    }
    return row;
  });
}

export interface Counts {
  matched: number;
  pick: number;
  missing: number;
  skip: number;
  finding: number;
}

export function counts(rows: Row[]): Counts {
  const c: Counts = { matched: 0, pick: 0, missing: 0, skip: 0, finding: 0 };
  for (const r of rows) {
    const s = status(r);
    if (s === "library" || s === "youtube" || s === "soundcloud") c.matched++;
    else if (s === "pick") c.pick++;
    else if (s === "missing") c.missing++;
    else if (s === "skip") c.skip++;
    else c.finding++;
  }
  return c;
}

// ----- Backend --------------------------------------------------------------

export const read = (url: string) => post<Job>("/api/playlist_import/read", { url });
export const job = (id: number) => get<Job>(`/api/playlist_import/jobs/${id}`);
export const cancel = (id: number) => del(`/api/playlist_import/jobs/${id}`);
export const recent = () => get<Import[]>("/api/playlist_import/imports");

interface Judged {
  exact: number | null;
  close: number[];
}

const judge = (it: Item, results: SearchResult[]) =>
  post<Judged>("/api/playlist_import/judge", {
    song: { title: it.title, artists: it.artists, duration: it.duration },
    results: results.map((r) => ({ title: r.title, artist: r.artist, duration: r.duration })),
  });

/** What's searched for: the first artist and the title. */
export function query(it: Item): string {
  return [it.artists[0] ?? "", it.title].join(" ").trim();
}

async function search(source: "songs" | "soundcloud", q: string): Promise<SearchResult[]> {
  const r = await get<SearchResults>(`/api/search?source=${source}&q=${encodeURIComponent(q)}`);
  return r.results;
}

/**
 * Looks the song up on YouTube Music, then SoundCloud. An exact result is
 * the choice; otherwise the closest results are offered. A protected
 * SoundCloud song never offers itself again.
 */
export async function find(row: Row, q = query(row.item), opts: { all?: boolean } = {}): Promise<void> {
  const it = row.item;
  const offered: Option[] = [];
  const not = (r: SearchResult) => !(it.stream && r.url === it.stream.url);
  for (const [source, site] of [
    ["songs", "youtube"],
    ["soundcloud", "soundcloud"],
  ] as const) {
    let results: SearchResult[];
    try {
      results = (await search(source, q)).filter(not);
    } catch {
      continue; // One site not answering leaves the other.
    }
    if (!results.length) continue;
    const j = await judge(it, results);
    if (j.exact != null && row.choice == null) {
      const song = results[j.exact];
      // Already in the library under this link: that entry.
      row.choice = { kind: "stream", site, song };
      offered.unshift({ kind: "stream", site, song });
      break;
    }
    // Searched with the user's own words: every top result is worth offering.
    const picks = opts.all ? results.slice(0, 5).map((_, i) => i) : j.close.slice(0, 3);
    for (const i of picks) offered.push({ kind: "stream", site, song: results[i] });
  }
  const seen = new Set<string>();
  const keyOf = (o: Option) => (o.kind === "library" ? `t${o.song.track_id}` : o.song.url);
  row.options = [...row.options, ...offered].filter((o) => {
    const k = keyOf(o);
    if (seen.has(k)) return false;
    seen.add(k);
    return true;
  });
  row.finding = false;
}

/** A name for the new playlist that no playlist has yet. */
export function freeName(name: string, taken: string[]): string {
  const lower = new Set(taken.map((t) => t.toLowerCase()));
  const base = name.trim() || "Imported playlist";
  if (!lower.has(base.toLowerCase())) return base;
  for (let n = 2; ; n++) {
    const c = `${base} (${n})`;
    if (!lower.has(c.toLowerCase())) return c;
  }
}

export interface Saver {
  /** Adds site songs to the library (streaming entries) and follows the
   * download setting, asked once; returns the entries in order. */
  addMany: (songs: SearchResult[]) => Promise<({ id: number } | null)[]>;
  playlistNames: () => string[];
}

function leftOutOf(r: Row): LeftOut {
  const { library: _, ...item } = r.item;
  return { ...item, skipped: r.choice?.kind === "skip", options: r.options.slice(0, 5) };
}

/** The songs an import didn't find (not the ones the user left out). */
export const notFound = (r: Record) => r.left_out.filter((s) => !s.skipped);

/** A kept song as a row to search for and pick from again. */
export function rowOf(s: LeftOut): Row {
  const { skipped: _, options, ...item } = s;
  const artists = item.artists?.length ? item.artists : item.artist ? [item.artist] : [];
  return { item: { ...item, artists, library: { kind: "none" } }, choice: null, options: options ?? [], finding: false, picked: false };
}

/** Where a song found later goes: after the nearest song before it in the
 * source that the playlist still holds. `tracks` is the playlist's order. */
export function placeFor(r: Record, index: number, tracks: number[]): number {
  if (!r.placed?.length) return tracks.length;
  for (const p of [...r.placed].filter((p) => p.index < index).sort((a, b) => b.index - a.index)) {
    const at = tracks.indexOf(p.track_id);
    if (at >= 0) return at + 1;
  }
  return 0;
}

export const importFor = (playlist: number) => get<Import | null>(`/api/playlist_import/imports/for/${playlist}`);

/** A kept song was added to the playlist, or (no track) is to be forgotten. */
export const settle = (id: number, s: LeftOut, track_id: number | null = null, added = false) =>
  post<Import>(`/api/playlist_import/imports/${id}/settle`, { index: s.index, title: s.title, track_id, added });

/** Makes the playlist from the decided rows, in order. */
export async function save(review: Review, rows: Row[], name: string, saver: Saver): Promise<Import> {
  const made = await post<{ id: number; name: string }>("/api/playlists", {
    name: freeName(name, saver.playlistNames()),
  });
  try {
    await patch(`/api/playlists/${made.id}`, { description: `Imported from ${review.site_name}: ${review.link.url}` });
    const streams = rows
      .map((r) => r.choice)
      .filter((c): c is Extract<Option, { kind: "stream" }> => c?.kind === "stream")
      .map((c) => c.song);
    const unique = [...new Map(streams.map((s) => [s.url, s])).values()];
    const entries = unique.length ? await saver.addMany(unique) : [];
    const byUrl = new Map<string, number>();
    const added: number[] = [];
    unique.forEach((s, i) => {
      const t = entries[i];
      if (!t) return;
      byUrl.set(s.url, t.id);
      if (!s.library) added.push(t.id);
    });
    const ids: number[] = [];
    const leftOut: LeftOut[] = [];
    const placed: Record["placed"] = [];
    for (const r of rows) {
      const c = r.choice;
      const id = c?.kind === "library" ? c.song.track_id : c?.kind === "stream" ? byUrl.get(c.song.url) : undefined;
      if (id === undefined) leftOut.push(leftOutOf(r));
      else {
        ids.push(id);
        placed.push({ index: r.item.index, track_id: id });
      }
    }
    if (ids.length) await post(`/api/playlists/${made.id}/tracks`, { track_ids: ids });
    return await post<Import>("/api/playlist_import/imports", {
      link: review.link.url,
      site: review.site_name,
      name: made.name,
      playlist_id: made.id,
      added_track_ids: added,
      songs: ids.length,
      left_out: leftOut,
      placed,
    } satisfies Record);
  } catch (e) {
    // Nothing half made: the playlist goes again.
    await del(`/api/playlists/${made.id}`).catch(() => undefined);
    throw e;
  }
}

/** Removes the playlist and the entries the import added that are still
 * streaming only and in no other playlist. Files are never touched. */
export async function undo(imp: Import): Promise<void> {
  const r = imp.record;
  await del(`/api/playlists/${r.playlist_id}`).catch((e) => {
    if (!(e && typeof e === "object" && "status" in e && e.status === 404)) throw e;
  });
  if (r.added_track_ids.length) {
    const m = await get<{ tracks: { [id: string]: unknown[] } }>(
      `/api/playlists/membership?tracks=${r.added_track_ids.join(",")}`,
    ).catch(() => ({ tracks: {} as { [id: string]: unknown[] } }));
    for (const id of r.added_track_ids) {
      if ((m.tracks[String(id)] ?? []).length) continue;
      // Refused (409) for a song downloaded since: it stays.
      await del(`/api/tracks/${id}?undo_add=true`).catch(() => undefined);
    }
  }
  await post(`/api/playlist_import/imports/${imp.id}/undo`);
}

/** A YouTube or SoundCloud song link the user pasted for a row: used as
 * they say, marked as their own match. */
export async function useLink(row: Row, link: string): Promise<void> {
  const song = await post<SearchResult>("/api/playlist_import/song", { url: link.trim() });
  const site = song.url.includes("soundcloud.com") ? "soundcloud" : "youtube";
  const o: Option = { kind: "stream", site, song, manual: true };
  row.options = [o, ...row.options.filter((x) => !(x.kind === "stream" && x.song.url === song.url))];
  row.choice = o;
  row.picked = true;
}
