// The library panel's Albums and Artists lists: what the backend
// sends, and how the panel orders and narrows it. The backend decides what is
// one album; the user's ratings and plays come from their own modules, so
// sorting by them happens here.

import { matches, query, type Place } from "./find";
import { localAlbumId, localSingleId } from "./pages";
import type { ReleaseKind, Track } from "./types";

export interface LibraryAlbum {
  title: string;
  /** Whose page shows it; "Various Artists" or the album artist for a compilation. */
  artist: string;
  compilation: boolean;
  /** A song on no album at its source, shown as a single. */
  loose: boolean;
  kind: ReleaseKind | null;
  /** In album order where the files say, else as added. */
  tracks: number[];
  added_at: string;
  released: string | null;
}

export interface LibraryArtist {
  name: string;
  tracks: number[];
  /** The main artist of at least one song, not only featured. */
  main: boolean;
  /** The song whose picture stands for the artist. */
  cover: number;
  added_at: string;
}

export interface LibraryLists {
  albums: LibraryAlbum[];
  artists: LibraryArtist[];
  durations: Record<string, number>;
  /** File tags are still being read: ask again shortly. */
  reading: boolean;
}

/** One album as the backend groups it, with its songs. */
export interface GroupedAlbum {
  album: LibraryAlbum;
  songs: Track[];
}

export type LibraryTab = "playlists" | "albums" | "artists";
export type AlbumShow = "albums" | "singles" | "all";
export type AlbumSort = "added" | "name" | "artist" | "year" | "rating" | "plays";
export type ArtistSort = "name" | "added" | "rating" | "plays";
export type PlaylistSort = "name" | "added";

/** How the library's lists are drawn; more ways can join these. */
export type LibraryStyle = "list" | "compact-list" | "grid" | "compact-grid";
export const LIBRARY_STYLES: readonly { id: LibraryStyle; label: string }[] = [
  { id: "list", label: "List" },
  { id: "compact-list", label: "Compact list" },
  { id: "grid", label: "Grid" },
  { id: "compact-grid", label: "Compact grid" },
];

export const ALBUM_SHOWS: readonly { id: AlbumShow; label: string }[] = [
  { id: "albums", label: "Albums" },
  { id: "singles", label: "Singles & EPs" },
  { id: "all", label: "Everything" },
];

export const SORT_LABELS: Record<AlbumSort, string> = {
  added: "Recently added",
  name: "Name",
  artist: "Artist",
  year: "Year",
  rating: "Your score",
  plays: "Plays",
};

export const ALBUM_SORTS: readonly AlbumSort[] = ["added", "name", "artist", "year", "rating", "plays"];
export const ARTIST_SORTS: readonly ArtistSort[] = ["name", "added", "rating", "plays"];

/** A compilation's page ID: any one of its songs says which album it is. */
export const COMPILATION = "\u001d";

/** The library page an album opens (the artist's name doubles as the ID). */
export function albumPageId(a: LibraryAlbum): string {
  if (a.loose) return localSingleId(a.artist, a.tracks[0]);
  if (a.compilation) return `${COMPILATION}${a.tracks[0]}`;
  return localAlbumId(a.artist, a.title);
}

/** What tells one listed album from another in a list. */
export const albumKey = (a: LibraryAlbum): string => `${albumPageId(a)}\u001f${a.tracks[0]}`;

/** One artist's albums for the expanded view, newest release first, and the
 * songs of theirs on none of them (loose uploads, files with no album tag). */
export function artistAlbums(artist: LibraryArtist, albums: LibraryAlbum[]): { albums: LibraryAlbum[]; others: number[] } {
  const left = new Set(artist.tracks);
  const on: LibraryAlbum[] = [];
  for (const a of albums) {
    if (a.loose || !a.tracks.some((id) => artist.tracks.includes(id))) continue;
    a.tracks.forEach((id) => left.delete(id));
    on.push(a);
  }
  on.sort((a, b) => most(a.released, b.released) || byText(a.title, b.title));
  return { albums: on, others: artist.tracks.filter((id) => left.has(id)) };
}

/** Each song's place in a list sorted by artist, from the albums as listed. */
export function albumPlaces(albums: LibraryAlbum[]): Map<number, Place> {
  const out = new Map<number, Place>();
  albums.forEach((a, group) => a.tracks.forEach((id, at) => out.set(id, { artist: a.artist, album: a.title, group, at })));
  return out;
}

/** What the user's modules know about a song; absent ones are off. */
export interface SongFacts {
  rating: (id: number) => number | null;
  counts: (id: number) => boolean;
  plays: (id: number) => number;
}

/** An album's score as the album page works it out: the rated songs,
 * weighted by length; a song of unknown length weighs as the average one. */
export function albumScore(tracks: number[], durations: Record<string, number>, facts: SongFacts): number | null {
  const rated = tracks.filter((id) => facts.counts(id) && facts.rating(id) != null);
  if (!rated.length) return null;
  const known = rated.map((id) => durations[id]).filter((d) => d > 0);
  const usual = known.length ? known.reduce((s, d) => s + d, 0) / known.length : 1;
  let sum = 0;
  let weight = 0;
  for (const id of rated) {
    const w = durations[id] > 0 ? durations[id] : usual;
    sum += w * facts.rating(id)!;
    weight += w;
  }
  return sum / weight;
}

/** An artist's score: the average of their albums' scores, with the songs on
 * no album taken together as one more (the ratings module's rule). */
export function artistScore(artist: LibraryArtist, albums: LibraryAlbum[], lists: Pick<LibraryLists, "durations">, facts: SongFacts): number | null {
  const mine = new Set(artist.tracks);
  const groups: number[][] = [];
  for (const a of albums) {
    if (a.loose) continue;
    const on = a.tracks.filter((id) => mine.delete(id));
    if (on.length) groups.push(on);
  }
  if (mine.size) groups.push([...mine]);
  const scores = groups.map((g) => albumScore(g, lists.durations, facts)).filter((s): s is number => s != null);
  return scores.length ? scores.reduce((s, x) => s + x, 0) / scores.length : null;
}

const byText = (a: string, b: string) => a.localeCompare(b, undefined, { sensitivity: "base", numeric: true });
/** Largest first; songs without a value come last. */
const most = (a: number | string | null, b: number | string | null) =>
  a === b ? 0 : a == null ? 1 : b == null ? -1 : a < b ? 1 : -1;
const total = (ids: number[], facts: SongFacts) => ids.reduce((s, id) => s + facts.plays(id), 0);

export function showAlbums(
  lists: LibraryLists,
  opts: { show: AlbumShow; sort: AlbumSort; find: string },
  facts: SongFacts,
): LibraryAlbum[] {
  const q = query(opts.find);
  // An album no site labels counts as an album.
  const single = (a: LibraryAlbum) => a.loose || a.kind === "single" || a.kind === "ep";
  const shown = lists.albums.filter(
    (a) => (opts.show === "all" || single(a) === (opts.show === "singles")) && (!q || matches(q, [a.title, a.artist])),
  );
  const name = (a: LibraryAlbum, b: LibraryAlbum) => byText(a.title, b.title) || byText(a.artist, b.artist);
  const value = new Map<LibraryAlbum, number | string | null>();
  for (const a of shown) {
    if (opts.sort === "added") value.set(a, a.added_at);
    else if (opts.sort === "year") value.set(a, a.released);
    else if (opts.sort === "rating") value.set(a, albumScore(a.tracks, lists.durations, facts));
    else if (opts.sort === "plays") value.set(a, total(a.tracks, facts));
  }
  if (opts.sort === "name") return shown.sort(name);
  if (opts.sort === "artist") return shown.sort((a, b) => byText(a.artist, b.artist) || name(a, b));
  return shown.sort((a, b) => most(value.get(a)!, value.get(b)!) || name(a, b));
}

export function showArtists(
  lists: LibraryLists,
  opts: { featured: boolean; sort: ArtistSort; find: string },
  facts: SongFacts,
): LibraryArtist[] {
  const q = query(opts.find);
  const shown = lists.artists.filter((a) => (opts.featured || a.main) && (!q || matches(q, [a.name])));
  const value = new Map<LibraryArtist, number | string | null>();
  for (const a of shown) {
    if (opts.sort === "added") value.set(a, a.added_at);
    else if (opts.sort === "rating") value.set(a, artistScore(a, lists.albums, lists, facts));
    else if (opts.sort === "plays") value.set(a, total(a.tracks, facts));
  }
  if (opts.sort === "name") return shown.sort((a, b) => byText(a.name, b.name));
  return shown.sort((a, b) => most(value.get(a)!, value.get(b)!) || byText(a.name, b.name));
}
