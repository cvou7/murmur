// YouTube Music and SoundCloud playlists, joined from two modules by the UI
// : the search module reads them from the site, the
// playlists module saves them ("Save", synced and read-only) or makes the
// user's own copy ("Make a Murmur copy"). These songs are native, so a copy
// needs no review: it appears at once. Spotify and Apple Music links still go
// through the import review.

import { get, post } from "./api";
import { freeName } from "./playlistimport";
import { songSpec } from "./pages";
import type { Player } from "./player.svelte";
import type { Playlists, SiteDetails } from "./playlists.svelte";
import type { PlaylistSummary, SearchResult, Site, WebPlaylist } from "./types";

/** A site playlist to read: what search results and pages name it by. */
export interface SitePlaylistRef {
  site: Site;
  id: string;
  title?: string | null;
}

/** Most songs read for one copy (search pages are capped too). */
const MAX_SONGS = 5000;

export const siteName = (site: Site) => (site === "soundcloud" ? "SoundCloud" : "YouTube Music");

/** The playlist on its site, as a link (for descriptions and "Open on"). */
export function siteLink(site: Site, id: string): string {
  return site === "youtube"
    ? `https://music.youtube.com/playlist?list=${id.replace(/^VL/, "")}`
    : `https://soundcloud.com/${id}`;
}

/** What to save for a playlist read from its site. */
export function detailsOf(p: WebPlaylist): SiteDetails {
  return {
    site: p.site,
    site_id: p.id,
    title: p.title,
    owner: p.owner,
    cover_url: p.cover_url,
    track_count: p.track_count,
  };
}

/** The playlist's details and every song it has, read page by page. */
export async function readAll(
  ref: SitePlaylistRef,
  have: { playlist: WebPlaylist; tracks: SearchResult[]; more: boolean } | null = null,
): Promise<{ playlist: WebPlaylist; tracks: SearchResult[]; gone: { index: number; song: SearchResult }[] }> {
  const q = `site=${ref.site}&id=${encodeURIComponent(ref.id)}`;
  let playlist = have?.playlist ?? null;
  const tracks = [...(have?.tracks ?? [])];
  let more = have ? have.more : true;
  while (more && tracks.length < MAX_SONGS) {
    const page = await get<WebPlaylist>(`/api/search/playlist?${q}&offset=${tracks.length}`);
    playlist ??= page;
    tracks.push(...page.tracks);
    more = page.more && page.tracks.length > 0;
  }
  if (!playlist) throw new Error("The playlist couldn't be read.");
  // Songs the site shows grayed out can't be played or added.
  return {
    playlist,
    tracks: tracks.filter((t) => !t.unavailable),
    gone: tracks.flatMap((song, index) => (song.unavailable ? [{ index, song }] : [])),
  };
}

/**
 * Plays a site playlist from its first page straight away and reads the rest
 * while it plays. `have` is what's already on screen; `from` is where the
 * queue says it came from.
 */
export async function playThrough(
  player: Player,
  ref: SitePlaylistRef,
  opts: { have?: { tracks: SearchResult[]; more: boolean }; shuffle?: boolean; from?: unknown } = {},
): Promise<void> {
  const q = `site=${ref.site}&id=${encodeURIComponent(ref.id)}`;
  const wanted = player.picking();
  let read = opts.have?.tracks.length ?? 0;
  let more = opts.have?.more ?? true;
  const next = async () => {
    const page = await get<WebPlaylist>(`/api/search/playlist?${q}&offset=${read}`);
    read += page.tracks.length;
    more = page.more && page.tracks.length > 0 && read < MAX_SONGS;
    return page.tracks.filter((t) => !t.unavailable);
  };
  let first = (opts.have?.tracks ?? []).filter((t) => !t.unavailable);
  while (!first.length && more) first = await next();
  if (!first.length || !wanted()) return;
  const start = opts.shuffle ? Math.floor(Math.random() * first.length) : 0;
  const queue = player.playStart(first.map((t) => songSpec(t)), start, opts.from);
  while (more) {
    const songs = await next();
    if (!(await queue.add(songs.map((t) => songSpec(t))))) return;
  }
}

/**
 * Makes the user's own copy of a site playlist, named as on the site (" (2)"
 * when the name is taken), with the link in its description. With the
 * playlist importer on, it's recorded like an import, so the Import screen
 * can undo it too.
 */
export async function copySitePlaylist(
  playlists: Playlists,
  ref: SitePlaylistRef,
  opts: {
    folder?: number | null;
    have?: { playlist: WebPlaylist; tracks: SearchResult[]; more: boolean } | null;
    recordImport?: boolean;
  } = {},
): Promise<PlaylistSummary | null> {
  let read: Awaited<ReturnType<typeof readAll>>;
  if (opts.have?.more !== false) playlists.tell(`Reading ${ref.title || "the playlist"} to copy it…`);
  try {
    read = await readAll(ref, opts.have ?? null);
  } catch (e) {
    playlists.say(e);
    return null;
  }
  const { playlist, tracks } = read;
  const link = playlist.link || siteLink(ref.site, ref.id);
  const name = freeName(playlist.title || ref.title || "Copied playlist", playlists.list.map((p) => p.name));
  const made = await playlists.makeCopy(name, `Copied from ${siteName(ref.site)}: ${link}`, tracks, opts.folder ?? null);
  if (!made) return null;
  if (opts.recordImport) {
    try {
      await post("/api/playlist_import/imports", {
        link,
        site: siteName(ref.site),
        name: made.playlist.name,
        playlist_id: made.playlist.id,
        added_track_ids: made.added,
        songs: made.playlist.track_count,
        // Songs the site shows grayed out, kept by name.
        left_out: read.gone.map(({ index, song }) => ({
          index,
          title: song.title,
          artist: song.artist,
          artists: song.artist ? [song.artist] : [],
          album: song.album,
          duration: song.duration,
          cover: song.cover_url,
          stream: { url: song.url, source: ref.site, source_id: song.source_id },
          protected: false,
          unavailable: false,
          skipped: false,
          options: [],
        })),
        placed: [],
      });
    } catch {
      /* only the Import screen's list misses it */
    }
  }
  return made.playlist;
}

/**
 * A YouTube or SoundCloud playlist link the site reader takes, as the site
 * and ID its page opens by; null for anything else (Spotify, Apple Music,
 * YouTube album playlists, SoundCloud private links), which keep the import
 * review.
 */
export function sitePlaylistOf(text: string): SitePlaylistRef | null {
  const t = text.trim();
  if (!t || /\s/.test(t)) return null;
  let u: URL;
  try {
    u = new URL(/^https?:\/\//i.test(t) ? t : `https://${t}`);
  } catch {
    return null;
  }
  if (u.protocol !== "https:" && u.protocol !== "http:") return null;
  if (u.username || u.password || u.port) return null;
  const host = u.hostname.toLowerCase().replace(/^(www|m)\./, "");
  if (host === "youtube.com" || host === "music.youtube.com") {
    const list = u.pathname === "/playlist" ? u.searchParams.get("list") : u.pathname.match(/^\/browse\/VL([^/]+)$/)?.[1];
    if (!list) return null;
    const id = list.replace(/^VL/, "");
    // Playlists only (PL, RD, FL, UU), as the backend checks: album playlists open as albums.
    if (!/^(PL|RD|FL|UU)[A-Za-z0-9_-]{10,62}$/.test(id)) return null;
    return { site: "youtube", id };
  }
  if (host === "soundcloud.com") {
    const m = u.pathname.match(/^\/([A-Za-z0-9_-]+)\/sets\/([A-Za-z0-9_-]+)\/?$/);
    if (!m) return null;
    return { site: "soundcloud", id: `${m[1]}/sets/${m[2]}`.toLowerCase() };
  }
  return null;
}
