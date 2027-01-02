// The right-click menu of anything that stands for a song, album, artist or
// playlist where the screen it's on doesn't build its own: covers, Now
// Playing, the queue, Stats, Discover. A song gets the same menu as anywhere.
// The song playing has one menu in every place that stands for it (the player
// bar, Now Playing, the queue, the full views): a song's usual menu, plus what
// only the playing song can do.
// The shell draws it; components ask through `useMenus()`.

import { getContext, setContext } from "svelte";
import { divider, type MenuEntry, type MenuItem } from "../components/RowMenu.svelte";
import type { Artists } from "./artists.svelte";
import type { Battles } from "./battle.svelte";
import type { Later, PageToSave } from "./later.svelte";
import type { Library } from "./library.svelte";
import { openItem } from "./open";
import type { Player } from "./player.svelte";
import type { Playlists } from "./playlists.svelte";
import type { Privacy } from "./privacy.svelte";
import type { Ratings } from "./ratings.svelte";
import { queueSong, songMenu, trackSong, type SongRef } from "./songmenu";
import { get } from "./api";
import type { Go } from "./goto";
import type { ArtistKey, PlaylistRef, QueueItem, Release, Track } from "./types";

const SLEEP_MINUTES = [15, 30, 45, 60, 90];

export interface MenuParts {
  player: Player | null;
  library: Library;
  playlists: Playlists | null;
  later: Later | null;
  ratings: Ratings | null;
  privacy: Privacy | null;
  battles: Battles | null;
  artists: Artists | null;
  onArtist?: (a: ArtistKey, name: string | null) => void;
  onRelease?: (k: ArtistKey, title: string | null) => void;
  /** Opens a playlist at a song. */
  onPlaylist?: (p: PlaylistRef, at: number) => void;
  /** "Locate playing song": back to the list it plays from. */
  onLocate?: () => void;
  /** A library song's artist and album pages, as its row in a list opens them. */
  libraryGo?: (t: Track) => Go;
}

/** What a place that shows the playing song does its own way. */
export interface PlayingPlace {
  artist?: (a: ArtistKey, name: string | null) => void;
  album?: (k: ArtistKey) => void;
  locate?: () => void;
  /** The place's own items, before the playback ones (the full view's video). */
  end?: MenuItem[];
}

/** A site artist's or release's own web page. */
export function sitePage({ site, id }: ArtistKey): string | null {
  if (site === "youtube") return id.startsWith("UC") ? `https://music.youtube.com/channel/${id}` : `https://music.youtube.com/browse/${id}`;
  if (site === "soundcloud" && /^[\w\-/]+$/.test(id)) return `https://soundcloud.com/${id}`;
  return null;
}

export class EntityMenus {
  open = $state<{ x: number; y: number; items: MenuEntry[]; title?: string | null } | null>(null);
  #parts: MenuParts;

  constructor(parts: MenuParts) {
    this.#parts = parts;
  }

  #at(e: MouseEvent) {
    e.preventDefault();
    e.stopPropagation();
    return { x: e.clientX, y: e.clientY };
  }

  #show(at: { x: number; y: number }, items: MenuEntry[]) {
    if (items.length) this.open = { ...at, items };
  }

  async song(e: MouseEvent, ref: SongRef, end: MenuItem[] = []) {
    const at = this.#at(e);
    const { onArtist, onRelease, onPlaylist: _p, onLocate: _l, libraryGo: _g, library, battles: _, artists, ...parts } = this.#parts;
    const song = await queueSong(ref, library);
    const artist = ref.pages?.artist ?? (song.trackId != null ? artists?.firstPage({ id: song.trackId }) : null);
    const release = ref.pages?.release;
    this.#show(
      at,
      songMenu([song], {
        ...parts,
        library,
        artist: onArtist && artist ? () => onArtist(artist, ref.artist ?? null) : null,
        album: onRelease && release ? () => onRelease(release, null) : null,
        end,
      }),
    );
  }

  /** One library song or a selection of them, with the list's own play and ending. */
  async tracks(e: MouseEvent, ts: Track[], list: { play: () => void; end: MenuItem[]; title?: string | null }) {
    const at = this.#at(e);
    const { onArtist: _a, onRelease: _r, onPlaylist, onLocate: _l, libraryGo, artists: _, ...parts } = this.#parts;
    const { library, playlists } = parts;
    const one = ts.length === 1 ? ts[0] : null;
    const items = songMenu(
      ts.map((t) => trackSong(t, library)),
      {
        ...parts,
        ...(one && libraryGo ? libraryGo(one) : {}),
        inPlaylists: one && playlists && onPlaylist ? await playlists.inMenu(one.id, onPlaylist) : null,
        play: list.play,
        end: list.end,
      },
    );
    if (items.length) this.open = { ...at, items, title: list.title };
  }

  /** Opens the Sound popup, set while its player bar button is hidden. */
  sound: (() => void) | null = null;

  /** Right-click on the song playing. */
  async playing(e: MouseEvent, item: QueueItem) {
    await this.playingAt(this.#at(e), item);
  }

  async playingAt(at: { x: number; y: number }, item: QueueItem) {
    this.#show(at, await this.playingItems(item));
  }

  /** The playing song's menu, for a place that draws it itself. */
  async playingItems(item: QueueItem, place: PlayingPlace = {}): Promise<MenuEntry[]> {
    const { onArtist, onRelease, onPlaylist, onLocate, libraryGo, library, battles: _, artists, ...parts } = this.#parts;
    const { player, playlists, later } = parts;
    const song = await queueSong(item, library);
    const goArtist = place.artist ?? onArtist;
    const goAlbum = place.album ?? (onRelease && ((k: ArtistKey) => onRelease(k, null)));
    const locate = place.locate ?? onLocate;
    const artist = item.pages?.artist ?? (item.kind === "track" ? artists?.firstPage({ id: item.track_id }) : null);
    const release = item.pages?.release;
    // A song with no page on a site goes where its row in the library would.
    const own = libraryGo && song.trackId != null && !release ? await get<Track>(`/api/tracks/${song.trackId}`).then(libraryGo, () => null) : null;
    // A stream whose title hasn't arrived can't go into a playlist yet.
    const addable = song.trackId != null || song.song != null;

    let saveAlbum: MenuItem | null = null;
    if (later && release) {
      const saved = later.page("release", release);
      saveAlbum = saved
        ? { label: "Remove album from listen later", run: () => void later.remove(saved.id) }
        : { label: "Save album for later", run: () => void this.#saveAlbum(release) };
    }

    const end = [...(place.end ?? [])];
    if (player) {
      const stopAfter = player.view?.stop_after ?? false;
      end.push({ label: "Stop after this song", on: stopAfter, run: () => void player.setStopAfter(!stopAfter) });
      const off: MenuEntry[] = player.view?.sleep_ends_at ? [{ label: "Sleep timer off", run: () => void player.setSleep(null) }, divider] : [];
      const times: MenuEntry[] = SLEEP_MINUTES.map((m) => ({ label: `In ${m} minutes`, run: () => void player.setSleep(m) }));
      end.push({ label: "Sleep timer", items: [...off, ...times] });
    }
    // With its button hidden (Edit layout), the popup is still reached from here.
    if (this.sound) end.push({ label: "Sound…", run: this.sound });

    return songMenu([song], {
      ...parts,
      playlists: addable ? playlists : null,
      library,
      saveAlbum,
      artist: goArtist && artist ? () => goArtist(artist, item.artist) : (own?.artist ?? null),
      album: goAlbum && release ? () => goAlbum(release) : (own?.album ?? null),
      showIn: locate ? { label: "Locate playing song", run: locate } : null,
      inPlaylists: playlists && onPlaylist ? await playlists.inMenu(song.trackId, onPlaylist) : null,
      end,
    });
  }

  // The album is saved with its page's own title and art, read when asked.
  async #saveAlbum(k: { site: Release["site"]; id: string }) {
    const { later, library } = this.#parts;
    if (!later) return;
    try {
      const r = await get<Release>(`/api/search/release?site=${k.site}&id=${encodeURIComponent(k.id)}`);
      await later.savePage({
        kind: "release",
        site: r.site,
        id: r.id,
        title: r.title,
        artist: r.artist,
        cover_url: r.cover_url,
        release_kind: r.kind,
        year: r.year,
        artist_page: r.artist_page,
      });
    } catch (e) {
      library.say(e);
    }
  }

  artist(e: MouseEvent, page: ArtistKey, open: () => void) {
    const link = openItem(sitePage(page), (x) => this.#parts.library.say(x));
    this.#show(this.#at(e), [{ label: "Open", run: open }, ...(link ? [link] : [])]);
  }

  /** `open` is null on the album's own page. */
  album(e: MouseEvent, open: (() => void) | null, page?: Omit<PageToSave, "kind">) {
    const { later, battles } = this.#parts;
    const items: MenuEntry[] = open ? [{ label: "Open", run: open }] : [];
    if (page && page.site !== "local") {
      if (battles && page.release_kind !== "single") {
        items.push({ label: "Battle its songs", run: () => void battles.askRelease({ site: page.site, id: page.id }, page.title) });
      }
      if (later) items.push(divider, later.pageItem({ ...page, kind: "release" }));
      const link = openItem(sitePage(page), (x) => this.#parts.library.say(x));
      if (link) items.push(divider, link);
    }
    this.#show(this.#at(e), items);
  }

  playlist(e: MouseEvent, p: { id: number; name: string }, open: () => void) {
    const { battles, playlists } = this.#parts;
    const items: MenuEntry[] = [{ label: "Open", run: open }];
    if (battles && playlists) items.push({ label: "Battle", run: () => void battles.askList(playlists, { playlist: p.id, name: p.name }) });
    this.#show(this.#at(e), items);
  }
}

const KEY = Symbol("menus");

export function provideMenus(m: EntityMenus) {
  setContext(KEY, m);
}

/** Null outside the shell (a component on its own in a test). */
export function useMenus(): EntityMenus | null {
  return getContext<EntityMenus | undefined>(KEY) ?? null;
}
