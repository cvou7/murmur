// Battle mode: songs or albums two at a time, pick the one you
// like more, and the picks become a ranking that can suggest ratings. The
// backend's `battle` module keeps each battle (its items, picks, ranking and
// the next pair); this holds the "start a battle" question and the helpers
// that turn songs and albums into battle items.

import { hasFile, trackArt } from "./track";
import { getContext, setContext } from "svelte";
import { del, get, post } from "./api";
import type { Library, SongToAdd } from "./library.svelte";
import type { MenuSong } from "./songmenu";
import type { View } from "./view.svelte";
import type { ArtistKey, ItemSpec, Release, ReleaseRef, SearchResult, Track } from "./types";
import { songArt } from "./api";
import { songSpec } from "./pages";

const KEY = Symbol("battle");

export function provideBattles(b: Battles) {
  setContext(KEY, b);
}

/** Battles, or null when the module is off: no "Battle" anywhere then. */
export function useBattles(): Battles | null {
  return getContext<Battles | undefined>(KEY) ?? null;
}

/** A song in a battle: what it shows, what plays, and how it gets rated. */
export interface BattleSong {
  kind: "song";
  title: string;
  artist: string | null;
  duration: number | null;
  /** Its picture on the site, when it has one. */
  cover: string | null;
  /** Its library entry, when it has one. */
  track_id: number | null;
  /** The library entry has a file: its embedded cover is shown. */
  file?: boolean;
  /** What the preview plays; null when it can't play. */
  spec: ItemSpec | null;
  /** The song on its site, to add it to the library before it's rated. */
  add: SongToAdd | null;
}

/** An album, EP or single in a battle: it plays one of its songs as the preview. */
export interface BattleAlbum {
  kind: "album";
  title: string;
  artist: string | null;
  year: number | null;
  cover: string | null;
  /** Its page on the site, where its songs come from. */
  page: ArtistKey;
}

export type BattleItem = BattleSong | BattleAlbum;

export interface Standing {
  index: number;
  strength: number;
  wins: number;
  losses: number;
}

export interface BattleView {
  id: number;
  kind: "songs" | "albums";
  title: string;
  source: string;
  items: BattleItem[];
  picks: number;
  skips: number;
  target: number;
  pair: [number, number] | null;
  ranking: Standing[];
  finished: boolean;
}

export interface BattleSummary {
  id: number;
  kind: "songs" | "albums";
  title: string;
  source: string;
  items: number;
  picks: number;
  target: number;
  finished: boolean;
}

/** What a "Battle" menu item asks to start. */
export interface BattleStart {
  kind: "songs" | "albums";
  /** Shown as "Battle · <title>". */
  title: string;
  /** Where it's from ("playlist:12"), so starting there again can pick it up. */
  source: string;
  items: BattleItem[];
}

/** Most items in a battle (the backend's limit too). */
export const MAX_ITEMS = 500;

/** A song from any list (through its menu entry). */
export function menuItem(s: MenuSong): BattleSong {
  return {
    kind: "song",
    title: s.title,
    artist: s.artist,
    duration: s.duration,
    cover: s.cover ?? (s.url ? songArt({ cover_url: null, url: s.url }) : null),
    track_id: s.trackId,
    file: s.hasFile,
    spec: s.spec,
    add: s.song
      ? {
          url: s.song.url,
          source_id: s.song.source_id,
          title: s.song.title,
          artist: s.song.artist,
          album: s.song.album,
          duration: s.song.duration,
          cover_url: s.song.cover_url,
        }
      : null,
  };
}

/** A library song. */
export function trackItem(t: Track): BattleSong {
  const playable = hasFile(t) || t.source_url != null;
  return {
    kind: "song",
    title: t.title,
    artist: t.artist,
    duration: t.duration,
    cover: trackArt(t),
    track_id: t.id,
    file: hasFile(t),
    spec: playable ? { track_id: t.id } : null,
    add: null,
  };
}

/** A song from a site page (a release's track list). */
export function resultItem(r: SearchResult, release?: ArtistKey): BattleSong {
  return {
    kind: "song",
    title: r.title,
    artist: r.artist,
    duration: r.duration,
    cover: songArt(r),
    track_id: r.library?.track_id ?? null,
    file: r.library?.downloaded ?? false,
    // A song already in the library plays as that entry (a file, if kept).
    spec: r.library ? { track_id: r.library.track_id } : songSpec(r, release),
    add: r.library
      ? null
      : {
          url: r.url,
          source_id: r.source_id,
          title: r.title,
          artist: r.artist,
          album: r.album,
          duration: r.duration,
          cover_url: r.cover_url,
        },
  };
}

export function albumItem(r: ReleaseRef, artist: string | null): BattleAlbum {
  return {
    kind: "album",
    title: r.title,
    artist: r.artist ?? artist,
    year: r.year,
    cover: r.cover_url,
    page: { site: r.site, id: r.id },
  };
}

/**
 * Where an item's cover comes from: a library song shows its one cover (the
 * backend picks file art or site art, as everywhere else); a song that's
 * only on a site shows its picture there.
 */
export function coverOf(item: BattleItem): { trackId: number | null; src: string | null } {
  if (item.kind === "song" && item.track_id != null) {
    return { trackId: item.track_id, src: null };
  }
  return { trackId: null, src: item.cover };
}

/** Loads every cover of a battle in the background, so each pair shows at once. */
export function preloadCovers(items: BattleItem[], coverUrl: (id: number) => string) {
  if (typeof Image === "undefined") return;
  const urls = items.map((it) => {
    const c = coverOf(it);
    return c.src ?? (c.trackId != null ? coverUrl(c.trackId) : null);
  });
  // A few at a time, so the pair on screen isn't kept waiting.
  let next = 0;
  const one = () => {
    while (next < urls.length && !urls[next]) next++;
    if (next >= urls.length) return;
    const img = new Image();
    img.onload = img.onerror = one;
    img.src = urls[next++]!;
  };
  for (let i = 0; i < 4; i++) one();
}

/**
 * Where a preview starts: a third of the way in, where a song has usually
 * got going, but never so late that less than 20 seconds are left. Songs of
 * unknown length start from the top.
 */
export function previewStart(duration: number | null | undefined): number {
  if (duration == null || !Number.isFinite(duration) || duration <= 0) return 0;
  const at = duration / 3;
  return Math.max(0, Math.min(at, duration - 20));
}

const FILLER = /\b(intro|outro|skit|interlude)\b/i;

/**
 * The song an album plays as its preview: the user's best-rated one on it,
 * otherwise the first that isn't an intro, skit, interlude or outro.
 * `skip` steps on to the next candidate (the "Another song" button).
 */
export function albumPreview(
  tracks: SearchResult[],
  ratingOf: (trackId: number | null) => number | null,
  skip = 0,
): SearchResult | null {
  const playable = tracks.filter((t) => t.url);
  if (!playable.length) return null;
  const rated = playable
    .filter((t) => ratingOf(t.library?.track_id ?? null) != null)
    .sort((a, b) => ratingOf(b.library!.track_id)! - ratingOf(a.library!.track_id)!);
  const rest = playable.filter((t) => !rated.includes(t));
  const order = [...rated, ...rest.filter((t) => !FILLER.test(t.title)), ...rest.filter((t) => FILLER.test(t.title))];
  return order[skip % order.length];
}

/** "about 40 picks" for a battle of `n` items (the backend's target, n·log2(n)/2). */
export function picksFor(n: number): number {
  if (n < 2) return 0;
  const all = (n * (n - 1)) / 2;
  return Math.min(all, Math.max(n - 1, Math.ceil((n * Math.log2(n)) / 2)));
}

/** The start question: a new battle, or the unfinished one from the same place. */
export interface StartAsk extends BattleStart {
  open: BattleSummary | null;
}

export class Battles {
  /** The start question, while it's open. */
  asking = $state<StartAsk | null>(null);
  #library: Library;
  #view: View;

  constructor(library: Library, view: View) {
    this.#library = library;
    this.#view = view;
  }

  /** Asks to start a battle (or pick up the one from the same place). */
  async ask(start: BattleStart) {
    const items = start.items.slice(0, MAX_ITEMS);
    if (items.length < 2) {
      this.#library.say(`A battle needs at least two ${start.kind === "albums" ? "albums" : "songs"}.`);
      return;
    }
    let open: BattleSummary | null = null;
    try {
      const r = await get<{ battle: BattleSummary | null }>(
        `/api/battle/open?source=${encodeURIComponent(start.source)}`,
      );
      open = r.battle;
    } catch {
      /* nothing to pick up, then */
    }
    this.asking = { ...start, items, open };
  }

  /** Starts the battle asked about: picks up the open one, or a new one. */
  async begin(pickUp: boolean) {
    const a = this.asking;
    if (!a) return;
    this.asking = null;
    try {
      if (pickUp && a.open) {
        this.#view.openBattle({ id: a.open.id, name: a.open.title });
        return;
      }
      // Starting over leaves the old one finished, not deleted.
      if (a.open) await post(`/api/battle/${a.open.id}/finish`);
      const r = await post<{ battle: BattleView }>("/api/battle", {
        kind: a.kind,
        title: a.title,
        source: a.source,
        items: a.items,
      });
      this.#view.openBattle({ id: r.battle.id, name: r.battle.title });
    } catch (e) {
      this.#library.say(e);
    }
  }

  /** Asks to battle a playlist's or folder's songs. */
  async askList(
    playlists: { playableTracks(w: { playlist: number } | { folder: number }): Promise<Track[]> },
    what: { playlist: number; name: string } | { folder: number; name: string },
  ) {
    try {
      const w = "folder" in what ? { folder: what.folder } : { playlist: what.playlist };
      const tracks = await playlists.playableTracks(w);
      await this.ask({
        kind: "songs",
        title: what.name,
        source: "folder" in what ? `folder:${what.folder}` : `playlist:${what.playlist}`,
        items: tracks.map(trackItem),
      });
    } catch (e) {
      this.#library.say(e);
    }
  }

  /** Asks to battle an album's songs (its track list, or the one given). */
  async askRelease(page: ArtistKey, title: string, tracks?: SearchResult[]) {
    try {
      const list =
        tracks ??
        (await get<Release>(`/api/search/release?site=${page.site}&id=${encodeURIComponent(page.id)}`)).tracks;
      await this.ask({
        kind: "songs",
        title,
        source: `release:${page.site}:${page.id}`,
        items: list.filter((t) => t.url).map((t) => resultItem(t, page)),
      });
    } catch (e) {
      this.#library.say(e);
    }
  }

  /** Asks to battle albums (an artist's discography as shown). */
  askAlbums(releases: ReleaseRef[], artist: string | null, title: string, source: string) {
    return this.ask({ kind: "albums", title, source, items: releases.map((r) => albumItem(r, artist)) });
  }

  cancel() {
    this.asking = null;
  }

  async load(id: number): Promise<BattleView> {
    return (await get<{ battle: BattleView }>(`/api/battle/${id}`)).battle;
  }

  async pick(id: number, a: number, b: number, winner: number | null): Promise<BattleView> {
    return (await post<{ battle: BattleView }>(`/api/battle/${id}/pick`, { a, b, winner })).battle;
  }

  async undo(id: number): Promise<BattleView> {
    return (await post<{ battle: BattleView }>(`/api/battle/${id}/undo`)).battle;
  }

  async finish(id: number): Promise<BattleView> {
    return (await post<{ battle: BattleView }>(`/api/battle/${id}/finish`)).battle;
  }

  async remove(id: number) {
    await del(`/api/battle/${id}`);
  }

  /** Suggested ratings for every item, given the ones already rated. */
  async suggest(id: number, anchors: { index: number; rating: number }[]): Promise<number[]> {
    return (await post<{ ratings: number[] }>(`/api/battle/${id}/suggest`, { anchors })).ratings;
  }
}
