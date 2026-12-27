// Listen later as the UI sees it: what's waiting, the pick to show now, and
// the steps of saving, finishing and removing. The backend's `later` module
// owns the data. Nothing here downloads a song or adds it to the library.

import { getContext, setContext } from "svelte";
import { del, get, post } from "./api";
import type { Library } from "./library.svelte";
import type { Undo } from "./undo.svelte";
import type { MenuItem } from "../components/RowMenu.svelte";
import type { ArtistKey, LaterItem, LaterKind, LaterList, ReleaseKind, SearchResult } from "./types";

const KEY = Symbol("later");

export function provideLater(l: Later) {
  setContext(KEY, l);
}

/** Listen later, or null when the module is off. */
export function useLater(): Later | null {
  return getContext<Later | undefined>(KEY) ?? null;
}

/** A song from the sites, as the lists show it. */
export type SongToSave = Pick<
  SearchResult,
  "url" | "source_id" | "title" | "artist" | "album" | "duration" | "cover_url" | "artist_page" | "release_page"
>;

/** An artist or release page to save. */
export interface PageToSave extends ArtistKey {
  kind: "artist" | "release";
  title: string;
  artist?: string | null;
  cover_url?: string | null;
  release_kind?: ReleaseKind | null;
  year?: number | null;
  artist_page?: ArtistKey | null;
}

/** A saved song in the shape the song lists, the player and the library take. */
export function asResult(i: LaterItem): SearchResult {
  return {
    url: i.url,
    source_id: i.source_id ?? "",
    title: i.title,
    artist: i.artist,
    album: i.album,
    duration: i.duration,
    cover_url: i.cover_url,
    library: null,
    artist_page: i.artist_page,
    release_page: i.release_page,
    plays: null,
    track_number: null,
  };
}

/**
 * A square picture for a saved artist. Big YouTube Music artists have only a
 * wide banner and no picture of their own; a square crop of the banner's
 * middle stands in, the way the site's own lists show them.
 */
export function artistPicture(a: { image: string | null; banner: string | null }): string | null {
  if (a.image) return a.image;
  if (!a.banner) return null;
  try {
    const u = new URL(a.banner);
    const i = a.banner.lastIndexOf("=");
    if (u.hostname.endsWith("googleusercontent.com") && i > 0) return `${a.banner.slice(0, i)}=w544-h544-p-l90-rj`;
  } catch {
    /* not a link */
  }
  return a.banner;
}

/** "today", "yesterday", "3 days ago", "2 weeks ago", "5 months ago". */
export function savedAgo(iso: string, now = Date.now()): string {
  const then = Date.parse(iso);
  if (Number.isNaN(then)) return "";
  const days = Math.floor((now - then) / 86_400_000);
  if (days <= 0) return "today";
  if (days === 1) return "yesterday";
  if (days < 14) return `${days} days ago`;
  if (days < 60) return `${Math.floor(days / 7)} weeks ago`;
  if (days < 730) return `${Math.floor(days / 30)} months ago`;
  return `${Math.floor(days / 365)} years ago`;
}

export const KIND_NAME: Record<LaterKind, string> = { song: "Song", artist: "Artist", release: "Album" };

export class Later {
  items = $state<LaterItem[]>([]);
  pick = $state<LaterItem | null>(null);
  /** Goes up on every change, so screens can follow. */
  version = $state(0);

  constructor(
    private library: Library,
    /** Where removals are remembered for Undo. */
    private undo: Undo | null = null,
  ) {}

  async load() {
    try {
      const r = await get<LaterList>("/api/later");
      this.items = r.items;
      this.pick = r.pick;
      this.version++;
    } catch (e) {
      this.library.say(e);
    }
  }

  /** The saved entry for this song, if it's waiting. */
  song(r: Pick<SearchResult, "url" | "source_id">): LaterItem | null {
    return (
      this.items.find((i) => i.kind === "song" && (i.url === r.url || (!!r.source_id && i.source_id === r.source_id))) ??
      null
    );
  }

  /** The saved entry for this artist or release page, if it's waiting. */
  page(kind: "artist" | "release", k: ArtistKey): LaterItem | null {
    return this.items.find((i) => i.kind === kind && i.site === k.site && i.key === k.id) ?? null;
  }

  async #save(body: Record<string, unknown>) {
    try {
      await post("/api/later", body);
      await this.load();
      this.library.notice = "Saved for later";
    } catch (e) {
      this.library.say(e);
    }
  }

  /** Fills in a saved thing's art quietly, for things saved before it was known. */
  async fillArt(i: LaterItem, cover_url: string) {
    if (i.cover_url || i.kind === "song") return;
    try {
      await post("/api/later", {
        kind: i.kind,
        site: i.site,
        id: i.key,
        title: i.title,
        cover_url,
      });
      await this.load();
    } catch {
      /* art is a nicety */
    }
  }

  saveSong(s: SongToSave) {
    return this.#save({
      kind: "song",
      url: s.url,
      source_id: s.source_id || null,
      title: s.title,
      artist: s.artist,
      album: s.album,
      duration: s.duration,
      cover_url: s.cover_url,
      artist_page: s.artist_page ?? null,
      release_page: s.release_page ?? null,
    });
  }

  savePage(p: PageToSave) {
    return this.#save({
      kind: p.kind,
      site: p.site,
      id: p.id,
      title: p.title,
      artist: p.artist ?? null,
      cover_url: p.cover_url ?? null,
      release_kind: p.release_kind ?? null,
      year: p.year ?? null,
      artist_page: p.artist_page ?? null,
    });
  }

  async #act(id: number, run: () => Promise<unknown>) {
    // Off the screen at once; the backend's answer settles the rest.
    this.items = this.items.filter((i) => i.id !== id);
    if (this.pick?.id === id) this.pick = null;
    try {
      await run();
    } catch (e) {
      this.library.say(e);
    }
    await this.load();
  }

  /** Listened to: off the list. */
  done(id: number) {
    return this.#act(id, () => post(`/api/later/${id}/done`));
  }

  /** Forgets it. */
  remove(id: number) {
    const item = this.items.find((i) => i.id === id);
    return this.#act(id, async () => {
      await del(`/api/later/${id}`);
      if (item && this.undo) this.undo.push(`Removed ${item.title} from listen later`, () => this.#putBack(item));
    });
  }

  /** Saves a removed thing again, as it was saved the first time. */
  async #putBack(i: LaterItem) {
    const body: Record<string, unknown> =
      i.kind === "song"
        ? {
            kind: "song",
            url: i.url,
            source_id: i.source_id,
            title: i.title,
            artist: i.artist,
            album: i.album,
            duration: i.duration,
            cover_url: i.cover_url,
            artist_page: i.artist_page,
            release_page: i.release_page,
          }
        : {
            kind: i.kind,
            site: i.site,
            id: i.key,
            title: i.title,
            artist: i.artist,
            cover_url: i.cover_url,
            release_kind: i.release_kind,
            year: i.year ?? null,
            artist_page: i.artist_page,
          };
    await post("/api/later", body);
    await this.load();
  }

  /** The pick goes to the back of the line; the next one shows. */
  async notNow(id: number) {
    try {
      await post(`/api/later/${id}/not-now`);
    } catch (e) {
      this.library.say(e);
    }
    await this.load();
  }

  /** "Save for later" or "Remove from listen later" for an album's or artist's menu. */
  pageItem(p: PageToSave): MenuItem {
    const saved = this.page(p.kind, p);
    return saved
      ? { label: "Remove from listen later", run: () => void this.remove(saved.id) }
      : { label: "Save for later", run: () => void this.savePage(p) };
  }

  /** "Save for later" or "Remove from listen later" for a song's menu. */
  songItem(r: SongToSave): MenuItem {
    const saved = this.song(r);
    return saved
      ? { label: "Remove from listen later", run: () => void this.remove(saved.id) }
      : { label: "Save for later", run: () => void this.saveSong(r) };
  }
}
