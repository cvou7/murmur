// Songs, playlists and folders kept out of Last.fm and ListenBrainz
// , and, as a separate list, off the Discord profile. The backend's core keeps the list and decides, so every service asks
// the same question; their plays still go into Murmur's own play log. This
// holds a copy so menus can show the state, and exists only while a
// scrobbling module is on: with both off there's nothing to exclude from.

import { getContext, setContext } from "svelte";
import { get, put } from "./api";
import type { Library } from "./library.svelte";
import type { MenuItem } from "../components/RowMenu.svelte";

export const PRIVACY_CONTEXT = Symbol("privacy");
const KEY = PRIVACY_CONTEXT;

export function providePrivacy(p: Privacy) {
  setContext(KEY, p);
}

/** Privacy settings, or null when no scrobbling module is on: no menu item or Settings list then. */
export function usePrivacy(): Privacy | null {
  return getContext<Privacy | undefined>(KEY) ?? null;
}

export interface Exclusions {
  songs: { id: number; title: string; artist: string | null }[];
  folders: string[];
  playlists: number[];
}

export type Kind = "song" | "folder" | "playlist";
export type Scope = "scrobble" | "discord";

/** How each list reads in menus and Settings. */
export const SCOPE_TEXT: Record<Scope, { menu: string; again: string; folderPrompt: string }> = {
  scrobble: { menu: "Don't scrobble", again: "Scrobble", folderPrompt: "Folder to keep out of scrobbles" },
  discord: { menu: "Don't show on Discord", again: "Show on Discord", folderPrompt: "Folder to keep off Discord" },
};

export class Privacy {
  list = $state<Exclusions>({ songs: [], folders: [], playlists: [] });
  #songs = $derived(new Set(this.list.songs.map((s) => s.id)));
  #playlists = $derived(new Set(this.list.playlists));

  /** The other list when both are on (the Discord one hangs off the scrobble one). */
  also: Privacy | null = null;

  constructor(
    private library: Library,
    readonly scope: Scope = "scrobble",
  ) {}

  /** This list and the other, for menus that offer both. */
  get all(): Privacy[] {
    return this.also ? [this, this.also] : [this];
  }

  get text() {
    return SCOPE_TEXT[this.scope];
  }

  async load() {
    try {
      this.list = await get<Exclusions>(`/api/privacy?scope=${this.scope}`);
    } catch (e) {
      this.library.say(e);
    }
  }

  song(id: number | null | undefined): boolean {
    return id != null && this.#songs.has(id);
  }

  playlist(id: number): boolean {
    return this.#playlists.has(id);
  }

  async set(kind: Kind, refs: (string | number)[], excluded: boolean) {
    try {
      this.list = await put<Exclusions>("/api/privacy", { scope: this.scope, kind, refs: refs.map(String), excluded });
    } catch (e) {
      this.library.say(e);
    }
  }

  /** The menu item for these library songs: on when all of them are kept out. */
  songItem(ids: number[]): MenuItem {
    const all = ids.length > 0 && ids.every((id) => this.song(id));
    return { label: this.text.menu, on: all, run: () => void this.set("song", ids, !all) };
  }

  /** One item per list for a playlist. */
  playlistItems(id: number): MenuItem[] {
    return this.all.map((p) => p.playlistItem(id));
  }

  /** The same for a playlist. */
  playlistItem(id: number): MenuItem {
    const on = this.playlist(id);
    return { label: this.text.menu, on, run: () => void this.set("playlist", [id], !on) };
  }
}

