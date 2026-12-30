// The Library pill on Search: the user's own songs that match what was
// typed, the same forgiving way lists are searched (find.ts), best first:
// songs whose title starts with the words, then the rest in library order.

import { matches, normalize, query, type Query } from "./find";
import type { Track } from "./types";

/** Most songs the pill shows; a longer list asks for a narrower search. */
export const LIBRARY_LIMIT = 200;

/** `credited`: the people behind each song (its producers), who find it too. */
export function findInLibrary(
  tracks: readonly Track[],
  text: string,
  credited?: ReadonlyMap<number, string[]>,
): { found: Track[]; total: number } {
  const q = query(text);
  if (!q) return { found: [], total: 0 };
  const hits = tracks.filter((t) => songFits(q, t, credited));
  const first = normalize(text);
  const rank = (t: Track) => {
    const title = normalize(t.title);
    return title === first ? 0 : title.startsWith(first) ? 1 : 2;
  };
  // Array.sort is stable: equal ranks keep the library's order.
  const found = [...hits].sort((a, b) => rank(a) - rank(b));
  return { found: found.slice(0, LIBRARY_LIMIT), total: hits.length };
}

/** Whether a song of a list fits its search box: by title, artist, album or
 *  the people credited on it (its producers). */
export function songFits(q: Query, t: Track, credited?: ReadonlyMap<number, string[]>): boolean {
  return matches(q, [t.title, t.artist, t.album, ...(credited?.get(t.id) ?? [])]);
}

/** The credited people a song was found by, when its own title, artist and
 *  album don't say why it's there. */
export function foundBy(t: Track, text: string, names: readonly string[] | undefined): string[] {
  const q = query(text);
  if (!q || !names?.length || matches(q, [t.title, t.artist, t.album])) return [];
  const word = (w: string): Query => ({ words: [w] });
  return names.filter((n) => q.words.some((w) => matches(word(w), [n])));
}

// ----- Artists, albums and playlists of the user's own -------

/** Most of the user's own artists, albums or playlists a pill shows. */
export const OWN_LIMIT = 24;

export interface OwnArtist {
  name: string;
  /** A song of theirs, for nothing but counting. */
  songs: number;
}

/**
 * Library artists whose name matches, from each song's credited names
 * (the artists module's index). Best first: names that start with the
 * words, then by how many songs they have.
 */
export function findOwnArtists(credits: Record<number, string[]>, text: string): OwnArtist[] {
  const q = query(text);
  if (!q) return [];
  const count = new Map<string, OwnArtist>();
  for (const names of Object.values(credits)) {
    for (const n of names) {
      const k = normalize(n);
      const had = count.get(k);
      if (had) had.songs++;
      else count.set(k, { name: n, songs: 1 });
    }
  }
  const first = normalize(text);
  const hits = [...count.values()].filter((a) => matches(q, [a.name]));
  const rank = (a: OwnArtist) => (normalize(a.name).startsWith(first) ? 0 : 1);
  return hits.sort((a, b) => rank(a) - rank(b) || b.songs - a.songs).slice(0, OWN_LIMIT);
}

export interface OwnAlbum {
  /** The album's library page: its first artist and its title. */
  artist: string;
  title: string;
  /** A song on it, for its cover. */
  trackId: number;
  songs: number;
}

/**
 * Library albums whose title (or artist) matches, grouped the way library
 * album pages are: by the songs' first credited artist and album tag.
 */
export function findOwnAlbums(
  tracks: readonly Track[],
  text: string,
  firstArtist: (t: Track) => string | null,
): OwnAlbum[] {
  const q = query(text);
  if (!q) return [];
  const albums = new Map<string, OwnAlbum>();
  for (const t of tracks) {
    if (!t.album) continue;
    const artist = firstArtist(t);
    if (!artist) continue;
    const k = `${normalize(artist)}\u001f${normalize(t.album)}`;
    const had = albums.get(k);
    if (had) had.songs++;
    else albums.set(k, { artist, title: t.album, trackId: t.id, songs: 1 });
  }
  const first = normalize(text);
  const hits = [...albums.values()].filter((a) => matches(q, [a.title, a.artist]));
  const rank = (a: OwnAlbum) => (normalize(a.title).startsWith(first) ? 0 : matches(q, [a.title]) ? 1 : 2);
  return hits.sort((a, b) => rank(a) - rank(b)).slice(0, OWN_LIMIT);
}

/** Producers of library songs whose name matches, best first like artists. */
export function findOwnProducers<P extends { name: string; tracks: number[] }>(list: readonly P[], text: string): P[] {
  const q = query(text);
  if (!q) return [];
  const first = normalize(text);
  const rank = (p: P) => (normalize(p.name).startsWith(first) ? 0 : 1);
  return list
    .filter((p) => matches(q, [p.name]))
    .sort((a, b) => rank(a) - rank(b) || b.tracks.length - a.tracks.length)
    .slice(0, OWN_LIMIT);
}

/** Whose songs to show for what was typed: everyone with exactly that name,
 *  else the only one it fits. `found` is what findOwnProducers gave. */
export function meantProducers<P extends { name: string }>(found: readonly P[], text: string): P[] {
  const name = normalize(text);
  const exact = found.filter((p) => normalize(p.name) === name);
  return exact.length ? exact : found.length === 1 ? [...found] : [];
}

/** The user's playlists whose name matches. */
export function findOwnPlaylists<P extends { name: string }>(list: readonly P[], text: string): P[] {
  const q = query(text);
  if (!q) return [];
  const first = normalize(text);
  const rank = (p: P) => (normalize(p.name).startsWith(first) ? 0 : 1);
  return list.filter((p) => matches(q, [p.name])).sort((a, b) => rank(a) - rank(b)).slice(0, OWN_LIMIT);
}

/** Every library song, read in pages (the Library pill and own albums). */
export async function loadAllTracks(get: <T>(url: string) => Promise<T>): Promise<Track[]> {
  const PAGE = 5000;
  const all: Track[] = [];
  for (;;) {
    const r = await get<{ tracks: Track[]; total: number }>(`/api/tracks?limit=${PAGE}&offset=${all.length}`);
    all.push(...r.tracks);
    if (r.tracks.length < PAGE || all.length >= r.total) break;
  }
  return all;
}

/** What the library holds, for the saved mark on online search results. */
export interface LibraryKeys {
  /** Every credited artist name, normalized. */
  artists: Set<string>;
  /** "first artist\u001falbum", normalized, as library album pages group them. */
  albums: Set<string>;
  /** Playlists saved from a link (the importer): their playlist key. */
  playlists: Set<string>;
}

export function libraryKeys(
  credits: Record<number, string[]> | null,
  tracks: readonly Track[],
  firstArtist: ((t: Track) => string | null) | null,
  importedLinks: readonly string[] = [],
): LibraryKeys {
  const artists = new Set<string>();
  for (const names of Object.values(credits ?? {})) for (const n of names) artists.add(normalize(n));
  const albums = new Set<string>();
  if (firstArtist)
    for (const t of tracks) {
      const a = t.album ? firstArtist(t) : null;
      if (a && t.album) albums.add(`${normalize(a)}\u001f${normalize(t.album)}`);
    }
  const playlists = new Set<string>();
  for (const l of importedLinks) {
    const k = playlistKey(l);
    if (k) playlists.add(k);
  }
  return { artists, albums, playlists };
}

/** A YouTube playlist's ID, or a SoundCloud set's `<name>/sets/<set>`. */
export function playlistKey(link: string): string | null {
  let u: URL;
  try {
    u = new URL(/^https?:\/\//i.test(link.trim()) ? link.trim() : `https://${link.trim()}`);
  } catch {
    return null;
  }
  const host = u.hostname.toLowerCase().replace(/^(www|m)\./, "");
  if (host.endsWith("youtube.com") || host === "youtu.be") {
    const list = u.searchParams.get("list") ?? u.pathname.match(/^\/browse\/VL(.+)$/)?.[1] ?? null;
    return list ? `youtube:${list}` : null;
  }
  if (host === "soundcloud.com") {
    const m = u.pathname.match(/^\/([^/]+\/sets\/[^/]+)/);
    return m ? `soundcloud:${m[1].toLowerCase()}` : null;
  }
  return null;
}

/** Whether an online artist, album or playlist is already in the library:
 * the same artist name, the same album title by the same first artist, or a
 * playlist saved from the same link. Names must match exactly (after case
 * and punctuation); nothing is guessed. */
export function inLibrary(
  item: { site: string; id: string; name?: string; title?: string; artist?: string | null; kind?: string },
  keys: LibraryKeys,
  what: "artists" | "albums" | "playlists",
): boolean {
  if (what === "artists") return !!item.name && keys.artists.has(normalize(item.name));
  if (what === "albums") {
    if (!item.title || !item.artist) return false;
    const first = item.artist.split(/,\s*|\s+&\s+/)[0];
    return keys.albums.has(`${normalize(first)}\u001f${normalize(item.title)}`);
  }
  const id = item.site === "soundcloud" ? item.id.toLowerCase() : item.id;
  return keys.playlists.has(`${item.site}:${id}`);
}
