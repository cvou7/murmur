// The song menu: the same items in the same groups wherever a
// song's menu opens, for one song or a selection of them.
//
//   Play · Play next · Add to queue
//   Add to playlist › · Save for later · Add to library
//   Download · Organize files · Look up metadata… · Edit tags… · Add a producer… (several songs) · Edit lyrics…
//   Rate… · Count in album score · Don't scrobble · Don't show on Discord · Battle (two songs or more)
//   Go to artist · Go to album · Show in folder · Copy link
//   More › (Song info, Add a producer…, In playlists ›, Open on YouTube/SoundCloud)
//   Done · Remove …
//
// Items that don't apply are left out, and so are their lines. Pages that
// are about one song (Go to, More) show only for a single song. A list
// passes what it can do; modules that are off pass null and leave no trace.

import { hasFile } from "./track";
import { divider, type MenuEntry, type MenuItem } from "../components/RowMenu.svelte";
import { get, songArt } from "./api";
import type { Later, SongToSave } from "./later.svelte";
import type { Library, SongToAdd } from "./library.svelte";
import { copyLinkItem, openItem } from "./open";
import { rowSpec, siteLink } from "./pages";
import type { Player } from "./player.svelte";
import type { Playlists } from "./playlists.svelte";
import type { Privacy } from "./privacy.svelte";
import type { Ratings } from "./ratings.svelte";
import { menuItem, type Battles } from "./battle.svelte";
import { resultStatus } from "./search";
import type { ArtistKey, ItemSpec, PlaylistRef, QueueItem, SearchResult, Track } from "./types";

/** A song as the menu sees it, whatever list it's in. */
export interface MenuSong {
  title: string;
  artist: string | null;
  duration: number | null;
  /** What the player queues; null when it can't play. */
  spec: ItemSpec | null;
  /** Its library entry, when it has one. */
  trackId: number | null;
  /** The song on its site, to add it to the library; null when it has no link. */
  song: SongToAdd | null;
  /** Its page on YouTube or SoundCloud. */
  url: string | null;
  cover: string | null;
  /** Removed at its source, with no file: it needs another copy. */
  gone?: boolean;
  /** Its library entry has a file (with its own embedded cover). */
  hasFile: boolean;
  /** Whether "Download" would do something now. */
  canDownload: boolean;
  /** For listen later; null when it can't be saved there. */
  save: SongToSave | null;
}

const downloadable = (kind: string) => kind === "none" || kind === "streaming" || kind === "failed";

/** A library song. */
export function trackSong(t: Track, library: Library): MenuSong {
  const playable = hasFile(t) || t.source_url != null;
  const st = resultStatus(
    { library: { track_id: t.id, downloaded: hasFile(t) } },
    t.source_url ? library.downloads[t.source_url] : undefined,
  );
  return {
    title: t.title,
    artist: t.artist,
    duration: t.duration,
    spec: playable ? { track_id: t.id } : null,
    trackId: t.id,
    song: null,
    url: t.source_url,
    cover: t.cover_url,
    gone: library.isGone(t),
    hasFile: hasFile(t),
    canDownload: !!t.source_url && st.kind !== "local" && downloadable(st.kind),
    // A song with a link can be saved for later like one from search.
    save: t.source_url
      ? {
          url: t.source_url,
          source_id: t.source_id ?? "",
          title: t.title,
          artist: t.artist,
          album: t.album,
          duration: t.duration,
          cover_url: t.cover_url,
          artist_page: null,
          release_page: null,
        }
      : null,
  };
}

/** A song from the sites (search, artist and release pages, listen later). */
export function resultSong(r: SearchResult, library: Library, release?: ArtistKey): MenuSong {
  const st = resultStatus(r, library.downloads[r.url]);
  return {
    title: r.title,
    artist: r.artist,
    duration: r.duration,
    spec: rowSpec(r, release),
    trackId: r.library?.track_id ?? null,
    song: r,
    url: siteLink(r),
    cover: songArt(r),
    gone: library.isGone({ source_gone: r.gone }),
    hasFile: r.library?.downloaded ?? false,
    canDownload: downloadable(st.kind),
    save: siteLink(r) ? r : null,
  };
}

export interface SongMenuParts {
  player: Player | null;
  library: Library;
  playlists: Playlists | null;
  later: Later | null;
  /** Null (or left out) when the ratings module is off. */
  ratings?: Ratings | null;
  /** Null (or left out) when neither Last.fm nor ListenBrainz is on. */
  privacy?: Privacy | null;
  /** Null (or left out) when the battle module is off. */
  battles?: Battles | null;
  /** The list's name, for a battle of the picked songs ("Songs from …"). */
  listName?: string | null;
  /** Plays the songs; the list decides how (from this row on, or just the selection). */
  play?: () => void;
  /** A song that went into the library, by its place in `songs`. */
  onAdded?: (i: number, t: Track) => void;
  /** Single song only. */
  artist?: (() => void) | null;
  album?: (() => void) | null;
  inPlaylists?: MenuItem | null;
  /** The playing song: saving its album for later, beside saving the song. */
  saveAlbum?: MenuItem | null;
  /** Single song only, in a folder: jumps to it in a playlist there, or to
   *  the list the playing song is from. */
  showIn?: MenuItem | null;
  /** The list's own items that end the menu ("Done", "Remove from this playlist"). */
  end?: MenuItem[];
}

/** Library IDs for the songs, adding the ones that aren't in it yet. */
async function trackIds(songs: MenuSong[], parts: SongMenuParts): Promise<number[]> {
  const missing = songs.map((s, i) => ({ s, i })).filter(({ s }) => s.trackId == null && s.song);
  const ids = new Map<number, number>();
  if (missing.length) {
    const added = await parts.library.addMany(missing.map(({ s }) => s.song!));
    added.forEach((t, n) => {
      if (!t) return;
      ids.set(missing[n].i, t.id);
      parts.onAdded?.(missing[n].i, t);
    });
  }
  return songs.map((s, i) => s.trackId ?? ids.get(i)).filter((id): id is number => id != null);
}

/** The queued song's library id, when it has one. */
export const queueIds = (item: QueueItem) => [item.kind === "track" ? item.track_id : null];

/** Adds a queued song (the playing one) to a playlist. A stream goes into the
 * library first (a streaming entry), the way adding it from search does; one
 * whose title hasn't arrived yet can't be added. */
export async function addQueueItem(playlists: Playlists, item: QueueItem, p: PlaylistRef) {
  if (item.kind === "track") {
    await playlists.addTracks(p, [item.track_id]);
    return [item.track_id];
  }
  if (!item.title) return;
  const added = await playlists.addSongs(p, [
    {
      url: item.url,
      source_id: "",
      title: item.title,
      artist: item.artist,
      album: null,
      duration: item.duration,
      cover_url: item.cover_url,
    },
  ]);
  return added.flatMap((t) => (t ? [t.id] : []));
}

/** The "Add to playlist" list: a new one first, then every playlist. */
export function playlistItems(
  playlists: Playlists,
  add: (p: PlaylistRef) => Promise<unknown>,
  /** The library ids of what would be added, to tick who has them already. */
  songs: readonly (number | null | undefined)[] = [],
): MenuEntry[] {
  return [{ label: "New playlist", run: () => void playlists.addToNew(add) }, divider, ...playlists.checklist(add, songs)];
}

export function songMenu(songs: MenuSong[], parts: SongMenuParts): MenuEntry[] {
  const { player, library, playlists, later } = parts;
  const one = songs.length === 1 ? songs[0] : null;
  const out: MenuEntry[] = [];

  // A removed song: what it needs comes first.
  const findCopy = library.findCopy;
  if (findCopy && one?.gone && one.trackId != null) {
    const { trackId: track_id, title, artist, duration } = one;
    out.push({ label: "Find another copy…", run: () => findCopy({ track_id, title, artist, duration }) });
    out.push(divider);
  }

  // Play and queue.
  const specs = songs.map((s) => s.spec).filter((s): s is ItemSpec => s != null);
  if (player && specs.length) {
    if (parts.play) out.push({ label: "Play", run: parts.play });
    out.push(
      { label: "Play next", run: () => void player.playNext(specs) },
      { label: "Add to queue", run: () => void player.addToQueue(specs) },
    );
  }

  // Add to…
  out.push(divider);
  if (playlists) {
    const add = async (p: PlaylistRef) => {
      const ids = await trackIds(songs, parts);
      await playlists.addTracks(p, ids);
      return ids;
    };
    out.push({ label: "Add to playlist", items: playlistItems(playlists, add, songs.map((s) => s.trackId)) });
  }
  if (later) {
    const savable = songs.filter((s) => s.save);
    if (one?.save) {
      out.push(later.songItem(one.save));
    } else if (savable.length) {
      const unsaved = savable.filter((s) => !later.song(s.save!));
      if (unsaved.length) {
        out.push({ label: "Save for later", run: () => void Promise.all(unsaved.map((s) => later.saveSong(s.save!))) });
      } else {
        out.push({
          label: "Remove from listen later",
          run: () =>
            void Promise.all(
              savable.map((s) => {
                const i = later.song(s.save!);
                return i ? later.remove(i.id) : null;
              }),
            ),
        });
      }
    }
  }
  if (parts.saveAlbum) out.push(parts.saveAlbum);
  if (songs.some((s) => s.trackId == null && s.song)) {
    out.push({ label: "Add to library", run: () => void trackIds(songs, parts) });
  }

  // Download.
  out.push(divider);
  const toDownload = songs.filter((s) => s.canDownload && s.url);
  if (library.downloadsOn && toDownload.length) {
    out.push({
      label: "Download",
      run: () => {
        for (const s of toDownload) void library.download(s.url!, s.title, s.cover);
      },
    });
  }

  // Organize files: songs with a file on this PC.
  const organize = library.organize;
  const withFiles = songs.filter((s) => s.trackId != null && s.hasFile).map((s) => s.trackId!);
  if (organize && withFiles.length) {
    out.push({ label: "Organize files", run: () => organize(withFiles) });
  }

  // Look up metadata: library songs, at most 50 at a time.
  const lookUp = library.lookUp;
  const inLibrary = songs.filter((s) => s.trackId != null).map((s) => s.trackId!);
  if (lookUp && inLibrary.length && inLibrary.length <= 50) {
    out.push({ label: "Look up metadata…", run: () => lookUp(inLibrary) });
  }

  // Edit tags: a song with no file is offered a download first.
  const editTags = library.editTags;
  if (editTags && inLibrary.length && inLibrary.length <= 50) {
    out.push({ label: "Edit tags…", run: () => editTags(inLibrary) });
  }

  // Who produced them. For one song it's under More, with its info.
  const addProducer = library.addProducer;
  if (addProducer && !one && inLibrary.length) {
    out.push({ label: "Add a producer…", run: () => addProducer(inLibrary) });
  }

  // Look up and edit lyrics: one song, in the library or only streaming.
  if (one && (one.trackId != null || one.url)) {
    const { title, artist, duration, trackId, url } = one;
    const song = trackId != null ? { kind: "track" as const, track_id: trackId } : { kind: "stream" as const, url: url! };
    const lookUpLyrics = library.lookUpLyrics;
    if (lookUpLyrics) out.push({ label: "Look up lyrics…", run: () => lookUpLyrics({ title, artist, duration, ...song }) });
    const editLyrics = library.editLyrics;
    if (editLyrics) out.push({ label: "Edit lyrics…", run: () => editLyrics({ title, artist, duration, ...song }) });
  }

  // Find new lyrics: several library songs at once. One song is looked up by hand.
  const findLyrics = library.findLyrics;
  if (findLyrics && inLibrary.length > 1) {
    out.push({ label: "Find new lyrics", run: () => findLyrics(inLibrary) });
  }

  // Rating. Songs from the sites go into the library first,
  // since a rating belongs to a library song.
  out.push(divider);
  const ratings = parts.ratings;
  if (ratings && songs.some((s) => s.trackId != null || s.song)) {
    out.push({ label: "Rate…", run: () => void trackIds(songs, parts).then((ids) => ratings.ask(ids)) });
    const counted = songs.every((s) => ratings.counts(s.trackId));
    out.push({
      label: "Count in album score",
      on: counted,
      run: () => void trackIds(songs, parts).then((ids) => ratings.setCounts(ids, !counted)),
    });
  }
  // Privacy: keep the songs out of Last.fm and ListenBrainz. Like a
  // rating, it belongs to a library song, so songs from the sites go in first.
  const privacy = parts.privacy;
  if (privacy && songs.some((s) => s.trackId != null || s.song)) {
    const known = songs.map((s) => s.trackId).filter((id): id is number => id != null);
    for (const list of privacy.all) {
      const on = known.length === songs.length && list.songItem(known).on;
      out.push({
        label: list.text.menu,
        on,
        run: () => void trackIds(songs, parts).then((ids) => list.set("song", ids, !on)),
      });
    }
  }
  // Battle: the picked songs head to head.
  const battles = parts.battles;
  const fighters = songs.filter((s) => s.spec || s.trackId != null);
  if (battles && fighters.length >= 2) {
    out.push({
      label: "Battle",
      run: () =>
        void battles.ask({
          kind: "songs",
          title: parts.listName ? `${fighters.length} songs from ${parts.listName}` : `${fighters.length} songs`,
          // A selection is its own battle each time.
          source: `selection:${Date.now()}`,
          items: fighters.map(menuItem),
        }),
    });
  }

  // A mix of songs like this one (discovery).
  const startMix = library.startMix;
  if (startMix && one && (one.trackId != null || one.url)) {
    const { trackId, url, title, artist, cover } = one;
    out.push(divider);
    out.push({
      label: "Start a mix from this",
      run: () =>
        startMix(trackId != null ? { kind: "song", track_id: trackId } : { kind: "song", url: url!, title, artist, cover_url: cover }),
    });
  }

  if (one) {
    // Go to.
    out.push(divider);
    if (parts.artist) out.push({ label: "Go to artist", run: parts.artist });
    if (parts.album) out.push({ label: "Go to album", run: parts.album });
    if (parts.showIn) out.push(parts.showIn);
    // Only for a song with a file on this PC (the backend says so if it's gone).
    if (one.trackId != null && one.hasFile) {
      const id = one.trackId;
      out.push({ label: "Show in folder", run: () => void library.reveal(id) });
    }
    const copy = copyLinkItem(one.url, (text) => library.say(text));
    if (copy) out.push(copy);

    // More: the things few reach for. One alone needs no list of its own.
    out.push(divider);
    const info: MenuItem | null =
      one.trackId != null ? { label: "Song info", run: () => (library.infoFor = one.trackId) } : null;
    const id = one.trackId;
    const producer: MenuItem | null = addProducer && id != null ? { label: "Add a producer…", run: () => addProducer([id]) } : null;
    const more = [info, producer, parts.inPlaylists, openItem(one.url, (e) => library.say(e))].filter((i): i is MenuItem => i != null);
    if (more.length > 1) out.push({ label: "More", items: more });
    else out.push(...more);
  }

  // The list's own ending (Done, Remove).
  out.push(divider);
  out.push(...(parts.end ?? []));
  return out;
}

/** A queued song, or any song known by its library id or its link. */
export type SongRef = Partial<ItemSpec> & {
  title?: string | null;
  artist?: string | null;
  duration?: number | null;
  cover_url?: string | null;
  pages?: QueueItem["pages"];
};

/** Its menu song, with its library entry read when it has one. */
export async function queueSong(ref: SongRef, library: Library): Promise<MenuSong> {
  const id = "track_id" in ref ? ref.track_id : undefined;
  const link = "url" in ref ? ref.url : undefined;
  const t = await get<Track>(id != null ? `/api/tracks/${id}` : `/api/tracks/lookup?url=${encodeURIComponent(link ?? "")}`).catch(() => null);
  const named = { title: ref.title ?? "", artist: ref.artist ?? null, duration: ref.duration ?? null };
  if (id != null) {
    if (t) return trackSong(t, library);
    return { ...named, spec: { track_id: id }, trackId: id, song: null, url: null, cover: null, hasFile: false, canDownload: false, save: null };
  }
  const url = link ?? "";
  const cover = ref.cover_url ?? null;
  // A stream that's in the library acts as its entry there; it still plays as the stream.
  const spec = { url, ...named, title: ref.title ?? null, cover_url: cover, pages: ref.pages };
  if (t) return { ...trackSong(t, library), spec };
  const song = ref.title
    ? { url, source_id: "", ...named, album: null, cover_url: cover, artists: ref.pages?.artists, artist_page: ref.pages?.artist ?? null }
    : null;
  return {
    ...named,
    spec,
    trackId: null,
    song,
    url,
    cover,
    hasFile: false,
    canDownload: true,
    save: song ? { ...song, release_page: ref.pages?.release ?? null } : null,
  };
}
