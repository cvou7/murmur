// Small helpers for artist and release pages.

import { get } from "./api";
import { countLine, noteTotal, SHOW_OF_COUNTS } from "./albumcounts.svelte";
import { getRelease } from "./albumsongs";
import { hasFile, trackArt } from "./track";
import type { ArtistKey, Credit, ItemPages, ItemSpec, Release, ReleaseKind, ReleaseRef, SearchResult, StreamHints, Track } from "./types";
import type { Artists } from "./artists.svelte";
import { nameKey } from "./artists.svelte";
import { COMPILATION, type GroupedAlbum } from "./librarylists";

/** What the player needs to queue a song from search or an artist or release
 * page, links included. `release` names the page when the list is one. */
export function songSpec(r: SearchResult, release?: ArtistKey): { url: string } & StreamHints {
  const pages: ItemPages = {
    artist: r.artist_page ?? null,
    release: release ?? r.release_page ?? null,
    artists: r.artists ?? [],
  };
  return {
    url: r.url,
    title: r.title,
    artist: r.artist,
    cover_url: r.cover_url,
    duration: r.duration,
    pages: pages.artist || pages.release || pages.artists?.length ? pages : undefined,
  };
}

/** What playing a row queues: a library song by its ID, anything else by its link. */
export function rowSpec(r: SearchResult, release?: ArtistKey): ItemSpec {
  // A library song without a link on a site (only on disk) goes by its ID too.
  return r.library && (r.local || !/^https?:/i.test(r.url)) ? { track_id: r.library.track_id } : songSpec(r, release);
}

/** A row's link on a site, or null for a library file without one. */
export function siteLink(r: Pick<SearchResult, "url">): string | null {
  return r.url.startsWith("strata:") ? null : r.url;
}

/** A library song as a row of a site-style list (a library artist's page). */
export function trackRow(t: Track, credits: Credit[] = []): SearchResult {
  return {
    url: t.source_url ?? `strata:track/${t.id}`,
    source_id: t.source_id ?? "",
    title: t.title,
    artist: t.artist,
    album: t.album,
    duration: t.duration,
    cover_url: trackArt(t),
    library: { track_id: t.id, downloaded: hasFile(t) },
    artist_page: null,
    artists: credits,
    release_page: null,
    plays: null,
    track_number: null,
    local: true,
    gone: t.source_gone,
  };
}

export const KIND_LABEL: Record<ReleaseKind, string> = {
  album: "Album",
  ep: "EP",
  single: "Single",
};

/** "Album · 2024", or just the kind when the year isn't known. */
export function releaseLine(r: Pick<ReleaseRef, "kind" | "year">): string {
  return r.year ? `${KIND_LABEL[r.kind]} · ${r.year}` : KIND_LABEL[r.kind];
}

export type DiscographyFilter = "all" | "albums" | "singles";

/** Albums on one side; EPs and singles on the other, as the sites group them. */
export function filterReleases<T extends Pick<ReleaseRef, "kind">>(list: T[], f: DiscographyFilter): T[] {
  if (f === "albums") return list.filter((r) => r.kind === "album");
  if (f === "singles") return list.filter((r) => r.kind !== "album");
  return list;
}

/** "1 hr 5 min" or "38 min", from the songs whose length is known. */
export function totalLength(tracks: Pick<SearchResult, "duration">[]): string | null {
  const secs = tracks.reduce((s, t) => s + (t.duration ?? 0), 0);
  if (secs <= 0) return null;
  const mins = Math.round(secs / 60);
  if (mins < 60) return `${mins} min`;
  return `${Math.floor(mins / 60)} hr ${mins % 60} min`;
}

/** "3 of 12 in library", or null when none are. */
export function inLibraryLine(tracks: Pick<SearchResult, "library">[], total: number): string | null {
  const n = tracks.filter((t) => t.library).length;
  return n > 0 ? `${n} of ${total} in library` : null;
}

/** Whether the text in the search box is a link rather than words. */
export function looksLikeLink(text: string): boolean {
  const t = text.trim();
  return /^(https?:\/\/)?([\w-]+\.)*(youtube\.com|soundcloud\.com)\//i.test(t);
}

/**
 * A library release's type, from what its songs' sites say (those that say
 * agree); null when none says or they disagree. Never from its name.
 */
export function releaseKind(songs: Pick<Track, "release_kind">[]): ReleaseKind | null {
  const kinds = new Set(songs.map((t) => t.release_kind).filter((k): k is ReleaseKind => k != null));
  return kinds.size === 1 ? [...kinds][0] : null;
}

/**
 * The site release a library album shows in full: the one most of your songs
 * are on. A site can list the same album more than once, so your songs may
 * name different releases; all those level for most are given.
 */
export function wholeRelease(songs: Pick<Track, "release_page">[]): ArtistKey[] {
  const count = new Map<string, { page: ArtistKey; n: number }>();
  for (const { release_page: page } of songs) {
    if (!page) continue;
    const key = `${page.site}:${page.id}`;
    const c = count.get(key) ?? { page, n: 0 };
    c.n += 1;
    count.set(key, c);
  }
  const most = Math.max(0, ...[...count.values()].map((c) => c.n));
  return [...count.values()].filter((c) => c.n === most).map((c) => c.page);
}

/** "Single · 1 song", "Album · 10 of 17 songs", or just the count when the type
 * isn't known. A loose song is all there is to its single. */
export function localReleaseLine(r: { kind: ReleaseKind | null; tracks: number[]; loose?: boolean }): string {
  const songs = r.loose ? "1 song" : countLine(r.tracks, SHOW_OF_COUNTS);
  return r.kind ? `${KIND_LABEL[r.kind]} · ${songs}` : songs;
}

/** A library album's page ID: the artist's name and the album title. */
/**
 * A song on no album at its source (a SoundCloud upload, a YouTube video):
 * shown as a single of its own, named after the song. Its album stays empty.
 */
export function isLoose(t: Pick<Track, "album" | "source">): boolean {
  return !t.album?.trim() && (t.source === "youtube" || t.source === "soundcloud");
}

/** A loose song's page ID: shown on its own as a single (no album at its source). */
export function localSingleId(artist: string, trackId: number): string {
  return `${artist}\u001f\u001e${trackId}`;
}

export function localAlbumId(artist: string, album: string): string {
  return `${artist}\u001f${album}`;
}

/** A library album, in the shape release pages show: the songs
 * under the artist's names (old names too) whose album tag is this one. */
export async function localAlbum(artists: Artists, id: string): Promise<Release> {
  // A compilation is nobody's album: it's found by one of its songs.
  if (id.startsWith(COMPILATION)) {
    const found = await groupedAlbum(Number(id.slice(COMPILATION.length)));
    if (!found?.album) throw new Error("That album isn't in your library any more.");
    return compilation(artists, id, found);
  }
  const [artist, album = ""] = id.split("\u001f");
  // What's already known about the artist: asking the sites who they are can
  // take 20 s, and the songs here don't need to wait for it.
  const who = await artists.identity("local", artist, null, false, true).catch(() => null);
  const names = who?.local_names.length ? who.local_names : [artist];
  const l = await artists.local(names);
  const want = nameKey(album);
  // A loose song (no album at its source) is a single of its own, like
  // Spotify shows one; its album stays empty.
  const loose = album.startsWith("\u001e") ? Number(album.slice(1)) : null;
  const songs =
    loose != null ? l.tracks.filter((t) => t.id === loose && !t.album) : l.tracks.filter((t) => t.album && nameKey(t.album) === want);
  // A song's album link names one artist of a compilation: the whole album
  // shows, not only their songs.
  if (loose == null && songs.length) {
    const found = await groupedAlbum(songs[0].id);
    if (found?.album?.compilation) return compilation(artists, id, found);
  }
  const first = songs.find((t) => hasFile(t)) ?? songs[0];
  const mine = songs.map((t) => trackRow(t, artists.creditsOf(t)));
  const local: Release = {
    site: "local",
    id,
    title: loose != null ? (songs[0]?.title ?? "") : (songs[0]?.album ?? album),
    kind: loose != null ? "single" : releaseKind(songs),
    whole: loose != null ? null : wholeRelease(songs),
    year: null,
    artist: who?.name ?? l.name ?? artist,
    artist_page: { site: "local", id: artist },
    cover_url: first ? trackArt(first) : null,
    tracks: mine,
    track_count: songs.length,
    link: "",
    partial: who?.partial,
  };
  return local;
}

/** The album a library song is on, as the library panel groups it. */
async function groupedAlbum(trackId: number): Promise<GroupedAlbum | null> {
  return get<GroupedAlbum | null>(`/api/artists/library/album/${trackId}`).catch(() => null);
}

/** A various-artists album: your songs from it, in album order. */
function compilation(artists: Artists, id: string, { album, songs }: GroupedAlbum): Release {
  const first = songs.find((t) => hasFile(t)) ?? songs[0];
  return {
    site: "local",
    id,
    title: album.title,
    kind: releaseKind(songs),
    whole: null,
    year: null,
    artist: album.artist,
    artist_page: null,
    cover_url: first ? trackArt(first) : null,
    tracks: songs.map((t) => trackRow(t, artists.creditsOf(t))),
    track_count: songs.length,
    link: "",
    partial: false,
  };
}

/** Site release pages read for library albums, kept a while so going back is instant. */
const wholeCache = new Map<string, { at: number; release: Release }>();
const WHOLE_FOR = 10 * 60 * 1000;

/** A site's release page; null when it can't be read. `quick` answers before
 * music videos are swapped for their songs. */
async function siteRelease(page: ArtistKey, fresh: boolean, quick: boolean): Promise<Release | null> {
  const key = `${page.site}:${page.id}`;
  const kept = wholeCache.get(key);
  if (kept && !fresh && Date.now() - kept.at < WHOLE_FOR) return kept.release;
  try {
    const release = await getRelease(get, `site=${page.site}&id=${encodeURIComponent(page.id)}`, quick);
    if (!release.videos_pending) wholeCache.set(key, { at: Date.now(), release });
    return release;
  } catch {
    return null;
  }
}

/** The same title, and lengths within 3 s where both are known. */
function sameSong(a: SearchResult, b: SearchResult): boolean {
  const title = nameKey(a.title);
  return !!title && title === nameKey(b.title) && (a.duration == null || b.duration == null || Math.abs(a.duration - b.duration) <= 3);
}

/**
 * A library album whose songs' sites name the release:
 * the whole release's track list from the site, the songs you have marked
 * as in your library and the rest ready to play or add, like Spotify. Your
 * songs the site doesn't list (another upload of one) stay, after them.
 * If the site's page can't be read, it's the library's songs only.
 */
export async function withWholeRelease(local: Release, fresh = false, quick = false): Promise<Release> {
  const pages = local.whole ?? [];
  if (!pages.length) return local;
  // Releases level for most of your songs: the fullest one.
  const read = await Promise.all(pages.map(async (page) => ({ page, release: await siteRelease(page, fresh, quick) })));
  let best: { page: ArtistKey; release: Release } | null = null;
  for (const { page, release } of read) {
    if (release && (!best || release.track_count > best.release.track_count)) best = { page, release };
  }
  if (!best) return local;
  const site = best.release;
  // Which of the site's songs are yours: the library's own marks, read now.
  const mine = local.tracks;
  const ids = new Set(mine.map((t) => t.library?.track_id));
  const listed = new Set<number>();
  const tracks = site.tracks.map((t) => {
    const id = t.library?.track_id;
    if (id != null && ids.has(id)) listed.add(id);
    return t;
  });
  let extra = mine.filter((t) => !listed.has(t.library!.track_id));
  // A song of yours from another listing of this album is under another ID:
  // it takes the place of the one track here that is the same song.
  const same: [number, SearchResult][] = [];
  for (const own of extra) {
    const hits = tracks.flatMap((t, i) => (!t.library && sameSong(own, t) ? [i] : []));
    if (hits.length === 1 && extra.filter((o) => sameSong(o, tracks[hits[0]])).length === 1) same.push([hits[0], own]);
  }
  for (const [i, own] of same) tracks[i] = { ...own, track_number: tracks[i].track_number };
  extra = extra.filter((t) => !same.some(([, own]) => own === t));
  // The site itself puts your song on this release, under another upload
  // of it (YouTube Music keeps more than one): when exactly one song of
  // yours and one of the release's are left, they're the same song.
  const open = tracks.filter((t) => !t.library);
  if (extra.length === 1 && open.length === 1) {
    const i = tracks.indexOf(open[0]);
    tracks[i] = { ...extra[0], track_number: open[0].track_number };
    extra = [];
  }
  noteTotal(
    mine.map((t) => t.library!.track_id),
    site.track_count + extra.length,
  );
  return {
    ...local,
    whole: [best.page],
    title: site.title || local.title,
    kind: site.kind ?? local.kind,
    year: site.year,
    cover_url: local.cover_url ?? site.cover_url,
    tracks: [...tracks, ...extra],
    track_count: site.track_count + extra.length,
    link: site.link,
    videos_pending: site.videos_pending,
  };
}

const SC_TABS = ["sets", "tracks", "likes", "reposts", "albums", "popular-tracks", "comments", "followers", "following", "spotlight", "playlists", "reposted"];

/** A SoundCloud song's own page (`<uploader>/<song>`) as a release page's key,
 * read from its link; null for any other link. The backend opens the album
 * SoundCloud lists the song on, when it lists exactly one. */
export function soundcloudSong(url: string): ArtistKey | null {
  const m = /^https:\/\/soundcloud\.com\/([A-Za-z0-9_-]+)\/([A-Za-z0-9_-]+)\/?(?:[?#].*)?$/.exec(url);
  if (!m || SC_TABS.includes(m[2].toLowerCase())) return null;
  return { site: "soundcloud", id: `${m[1]}/${m[2]}`.toLowerCase() };
}

/** The one album SoundCloud lists a song on (the backend checks the album
 * really holds it); null when it lists none or several, or can't be read. */
export async function soundcloudAlbum(song: ArtistKey): Promise<{ key: ArtistKey; name: string | null } | null> {
  try {
    const r = await get<{ release: ArtistKey | null; title: string | null }>(`/api/search/song/album?id=${encodeURIComponent(song.id)}`);
    return r.release ? { key: r.release, name: r.title } : null;
  } catch {
    return null;
  }
}

/** The uploader's page for a SoundCloud song's link (`soundcloud.com/<uploader>/<song>`);
 * null for any other link. Search results from the site list don't carry it. */
export function soundcloudOwner(url: string): ArtistKey | null {
  const m = /^https:\/\/soundcloud\.com\/([A-Za-z0-9_-]+)\/[^/?#]+/.exec(url);
  return m ? { site: "soundcloud", id: m[1].toLowerCase() } : null;
}
