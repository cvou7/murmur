// Playlists as the UI sees them: the list for the library panel and menus,
// and the steps of adding songs. The backend's playlists module owns the
// data. Adding a song from the sites puts it in the library first (through
// the core, with the usual download question), then in the playlist.

import { hasFile } from "./track";
import { getContext, setContext } from "svelte";
import { del, get, getBlob, patch, post, putBytes } from "./api";
import { preparePicture } from "./picture";
import type { Library, SongToAdd } from "./library.svelte";
import { divider, type MenuItem, type Tick } from "../components/RowMenu.svelte";
import type { Undo } from "./undo.svelte";
import type {
  Added,
  Playlist,
  PlaylistFolder,
  PlaylistRef,
  PlaylistSummary,
  SearchResult,
  Site,
  SitePlaylist,
  Track,
} from "./types";
import type { DragSongs } from "./drag.svelte";
import { playlistTile } from "./covergrid";
import type { CoverTile } from "./types";

const KEY = Symbol("playlists");

export function providePlaylists(p: Playlists) {
  setContext(KEY, p);
}

/** The playlists, or null when the playlists module is off. */
export function usePlaylists(): Playlists | null {
  return getContext<Playlists | undefined>(KEY) ?? null;
}

/** "Added to Gym", "Already in Gym", or both for several songs. */
export function addedMessage(r: Pick<Added, "added" | "already">, name: string): string {
  if (r.added === 0) return r.already === 1 ? `Already in ${name}` : `All ${r.already} songs are already in ${name}`;
  const what = r.added === 1 ? "" : `${r.added} songs `;
  const skipped = r.already > 0 ? ` (${r.already} already there)` : "";
  return `Added ${what}to ${name}${skipped}`;
}

/** A name for a playlist made on the spot: "My playlist 3". */
export function nextName(existing: readonly Pick<PlaylistSummary, "name">[]): string {
  const taken = new Set(existing.map((p) => p.name.toLowerCase()));
  for (let n = existing.length + 1; ; n++) {
    const name = `My playlist ${n}`;
    if (!taken.has(name.toLowerCase())) return name;
  }
}

/** A name for a folder made on the spot: "New folder 2". */
export function nextFolderName(existing: readonly Pick<PlaylistFolder, "name">[]): string {
  const taken = new Set(existing.map((f) => f.name.toLowerCase()));
  for (let n = 1; ; n++) {
    const name = n === 1 ? "New folder" : `New folder ${n}`;
    if (!taken.has(name.toLowerCase())) return name;
  }
}

/** Takes back a copy: the playlist, and the streaming entries it added that
 * are still streaming only and in no other playlist. Files are never touched. */
export async function removeCopy(playlistId: number, added: readonly number[]): Promise<void> {
  await del(`/api/playlists/${playlistId}`).catch((e) => {
    if (!(e && typeof e === "object" && "status" in e && e.status === 404)) throw e;
  });
  if (!added.length) return;
  const m = await get<{ tracks: { [id: string]: unknown[] } }>(
    `/api/playlists/membership?tracks=${added.join(",")}`,
  ).catch(() => ({ tracks: {} as { [id: string]: unknown[] } }));
  for (const id of added) {
    if ((m.tracks[String(id)] ?? []).length) continue;
    // Refused (409) for a song downloaded since: it stays.
    await del(`/api/tracks/${id}?undo_add=true`).catch(() => undefined);
  }
}

/** Name order, as the backend sorts (case ignored). */
function byName(a: string, b: string): number {
  return a.localeCompare(b, undefined, { sensitivity: "base" });
}

/** What's saved for a site playlist: what the site says it is. */
export interface SiteDetails {
  site: Site;
  site_id: string;
  title: string;
  owner?: string | null;
  cover_url?: string | null;
  track_count?: number | null;
}

/** A site playlist ID in the one form the backend keeps (no `VL` browse
 * prefix on YouTube, SoundCloud in lower case), to tell if it's saved. */
export function siteKey(site: Site, id: string): string {
  return site === "youtube" ? `youtube:${id.replace(/^VL/, "")}` : `soundcloud:${id.toLowerCase()}`;
}

/** A song taken out of a playlist as it was, so it can go back (undo). */
export interface RestoreItem {
  track_id: number;
  position: number;
  added_at: string;
}

export class Playlists {
  list = $state<PlaylistSummary[]>([]);
  /** Folders of playlists, by name. */
  folders = $state<PlaylistFolder[]>([]);
  /** YouTube Music and SoundCloud playlists saved as the sites have them, by title. */
  sites = $state<SitePlaylist[]>([]);
  /** Goes up whenever a playlist or its songs change, so screens can reload. */
  version = $state(0);
  /** The playlist just made from the panel, whose name is being typed. */
  naming = $state<number | null>(null);
  /** The folder just made, whose name is being typed. */
  namingFolder = $state<number | null>(null);
  /**
   * Songs a Murmur playlist file couldn't bring back, by their
   * library id: the file name they had, if known. They show by name only.
   */
  unavailable = $state<Record<number, string | null>>({});

  /** Playlists the user can't change: a friend shares them to listen only. */
  locked = $state.raw<ReadonlySet<number>>(new Set());

  /** The playlists songs can be added to. */
  get open(): PlaylistSummary[] {
    return this.locked.size ? this.list.filter((p) => !this.locked.has(p.id)) : this.list;
  }

  constructor(
    private library: Library,
    /** Where undoable edits are remembered; without it they are just done. */
    private undo?: Undo,
  ) {}

  async load() {
    try {
      const r = await get<{
        playlists: PlaylistSummary[];
        folders?: PlaylistFolder[];
        site_playlists?: SitePlaylist[];
      }>("/api/playlists");
      this.list = r.playlists;
      this.folders = r.folders ?? [];
      this.sites = r.site_playlists ?? [];
    } catch (e) {
      this.library.say(e);
    }
    try {
      const u = await get<{ songs: { track_id: number; file_name: string | null }[] }>("/api/playlists/unavailable");
      this.unavailable = Object.fromEntries(u.songs.map((x) => [x.track_id, x.file_name]));
    } catch {
      /* only a mark on rows */
    }
  }

  /** Shows an error the way the rest of the app does. */
  say(e: unknown) {
    this.library.say(e);
  }

  /** A short note at the bottom of the window. */
  tell(text: string) {
    this.library.notice = text;
  }

  #changed(updated?: PlaylistSummary) {
    if (updated) {
      const i = this.list.findIndex((p) => p.id === updated.id);
      if (i >= 0) this.list[i] = updated;
    }
    this.version++;
  }

  /** Makes an empty playlist, at the top level or inside `folder`. */
  async create(name?: string, folder: number | null = null): Promise<PlaylistSummary | null> {
    try {
      let p = await post<PlaylistSummary>("/api/playlists", { name: name ?? nextName(this.list) });
      if (folder != null) {
        try {
          p = await post<PlaylistSummary>(`/api/playlists/${p.id}/folder`, { folder_id: folder });
        } catch (e) {
          // Not left at the top level, where it wasn't asked for.
          await del(`/api/playlists/${p.id}`).catch(() => undefined);
          throw e;
        }
      }
      await this.load();
      this.version++;
      return p;
    } catch (e) {
      this.library.say(e);
      return null;
    }
  }

  async rename(id: number, name: string): Promise<PlaylistSummary | null> {
    const was = this.list.find((p) => p.id === id)?.name;
    try {
      const p = await patch<PlaylistSummary>(`/api/playlists/${id}`, { name });
      await this.load();
      this.version++;
      if (was && was !== p.name) this.#undoable(`Renamed ${was}`, () => this.#setName(id, was), false);
      return p;
    } catch (e) {
      this.library.say(e);
      return null;
    }
  }

  /** Sets the description; an empty one clears it. */
  async describe(id: number, description: string): Promise<PlaylistSummary | null> {
    try {
      const p = await patch<PlaylistSummary>(`/api/playlists/${id}`, { description });
      this.#changed(p);
      return p;
    } catch (e) {
      this.library.say(e);
      return null;
    }
  }

  /**
   * Gives a playlist a picture of the user's choosing (scaled down first)
   * instead of the cover built from its songs. Undo puts the old one back.
   */
  async setPicture(id: number, file: Blob): Promise<PlaylistSummary | null> {
    try {
      const body = await preparePicture(file);
      const before = await this.#pictureOf(id);
      const p = await putBytes<PlaylistSummary>(`/api/playlists/${id}/picture`, body);
      this.#changed(p);
      this.#undoable(`Changed the picture of ${p.name}`, () => this.#restorePicture(id, before), false);
      return p;
    } catch (e) {
      this.library.say(e);
      return null;
    }
  }

  /** Goes back to the cover built from the playlist's songs. */
  async clearPicture(id: number): Promise<PlaylistSummary | null> {
    try {
      const before = await this.#pictureOf(id);
      const p = await del<PlaylistSummary>(`/api/playlists/${id}/picture`);
      this.#changed(p);
      this.#undoable(`Went back to the cover from the songs in ${p.name}`, () => this.#restorePicture(id, before), false);
      return p;
    } catch (e) {
      this.library.say(e);
      return null;
    }
  }

  /** The playlist's picture as it is now (for undo), or null when it has none. */
  async #pictureOf(id: number): Promise<Blob | null> {
    if (this.list.find((p) => p.id === id)?.picture == null) return null;
    return getBlob(`/api/playlists/${id}/picture`);
  }

  async #restorePicture(id: number, was: Blob | null) {
    if (was) await putBytes(`/api/playlists/${id}/picture`, was);
    else await del(`/api/playlists/${id}/picture`);
  }

  /** Puts a playlist in a folder, or at the top level with null. */
  async moveToFolder(id: number, folderId: number | null) {
    const p = this.list.find((x) => x.id === id);
    if (!p || p.folder_id === folderId) return;
    try {
      const was = p.folder_id;
      const r = await post<PlaylistSummary>(`/api/playlists/${id}/folder`, { folder_id: folderId });
      this.#changed(r);
      const f = this.folders.find((x) => x.id === folderId);
      const text = f ? `Moved ${r.name} to ${f.name}` : `Moved ${r.name} out of its folder`;
      if (this.undo) this.undo.push(text, () => this.#setFolder(id, was));
      else this.library.notice = text;
    } catch (e) {
      this.library.say(e);
    }
  }

  /** Makes a folder, at the top level or inside `parent`. */
  async createFolder(name?: string, parent: number | null = null): Promise<PlaylistFolder | null> {
    try {
      const f = await post<PlaylistFolder>("/api/playlists/folders", {
        name: name ?? nextFolderName(this.folders),
        ...(parent != null ? { parent_id: parent } : {}),
      });
      await this.load();
      this.version++;
      return f;
    } catch (e) {
      this.library.say(e);
      return null;
    }
  }

  async renameFolder(id: number, name: string): Promise<PlaylistFolder | null> {
    const was = this.folders.find((x) => x.id === id)?.name;
    try {
      const f = await patch<PlaylistFolder>(`/api/playlists/folders/${id}`, { name });
      await this.load();
      this.version++;
      if (was && was !== f.name) this.#undoable(`Renamed ${was}`, () => this.#setFolderName(id, was), false);
      return f;
    } catch (e) {
      this.library.say(e);
      return null;
    }
  }

  /** Deletes the folder only: what's inside it moves up to the folder it was in. */
  async removeFolder(id: number): Promise<boolean> {
    const folder = this.folders.find((x) => x.id === id);
    const playlists = this.list.filter((p) => p.folder_id === id).map((p) => p.id);
    const sites = this.sites.filter((p) => p.folder_id === id).map((p) => p.id);
    const folders = this.folders.filter((f) => f.parent_id === id).map((f) => f.id);
    try {
      await del(`/api/playlists/folders/${id}`);
      await this.load();
      this.version++;
      // Undo makes the folder again, where it was, and puts back what was in it.
      if (folder)
        this.#undoable(`Deleted folder ${folder.name}`, async () => {
          const f = await post<PlaylistFolder>("/api/playlists/folders", {
            name: folder.name,
            ...(folder.parent_id != null ? { parent_id: folder.parent_id } : {}),
          });
          for (const pid of playlists) await post(`/api/playlists/${pid}/folder`, { folder_id: f.id });
          for (const sid of sites) await post(`/api/playlists/site/${sid}/folder`, { folder_id: f.id });
          for (const fid of folders) await post(`/api/playlists/folders/${fid}/parent`, { parent_id: f.id });
        });
      return true;
    } catch (e) {
      this.library.say(e);
      return false;
    }
  }

  /** Puts a folder inside another, or at the top level with null. */
  async moveFolder(id: number, parent: number | null) {
    const f = this.folders.find((x) => x.id === id);
    if (!f || f.parent_id === parent || !this.canHold(id, parent)) return;
    try {
      const was = f.parent_id;
      await post<PlaylistFolder>(`/api/playlists/folders/${id}/parent`, { parent_id: parent });
      await this.load();
      this.version++;
      const to = this.folders.find((x) => x.id === parent);
      const text = to ? `Moved ${f.name} to ${to.name}` : `Moved ${f.name} to the top level`;
      this.#undoable(text, () => this.#setParent(id, was));
    } catch (e) {
      this.library.say(e);
    }
  }

  async #setParent(id: number, parent: number | null) {
    await post(`/api/playlists/folders/${id}/parent`, { parent_id: parent });
  }

  /** Whether folder `id` may go inside `parent`: not itself, not one of its own folders. */
  canHold(id: number, parent: number | null): boolean {
    for (let at = parent, n = 0; at != null && n < 1000; n++) {
      if (at === id) return false;
      at = this.folders.find((f) => f.id === at)?.parent_id ?? null;
    }
    return true;
  }

  /** The folders directly inside `parent` (null: the top level), by name. */
  foldersIn(parent: number | null): PlaylistFolder[] {
    return this.folders.filter((f) => (f.parent_id ?? null) === parent);
  }

  /** The playlists directly inside `parent` (null: the top level), by name. */
  playlistsIn(parent: number | null): PlaylistSummary[] {
    return this.list.filter((p) => (p.folder_id ?? null) === parent);
  }

  /** The saved site playlists directly inside `parent` (null: the top level), by title. */
  sitesIn(parent: number | null): SitePlaylist[] {
    return this.sites.filter((p) => (p.folder_id ?? null) === parent);
  }

  /** The saved copy of a site playlist, if it's saved. */
  savedSite(site: Site, id: string): SitePlaylist | undefined {
    const k = siteKey(site, id);
    return this.sites.find((p) => siteKey(p.site, p.site_id) === k);
  }

  /** Saves a site playlist as the site has it, in `folder` (null: where it
   * was, or the top level). Undo takes it out again. */
  async saveSite(d: SiteDetails, folder: number | null = null): Promise<SitePlaylist | null> {
    const was = this.savedSite(d.site, d.site_id);
    try {
      const saved = await post<SitePlaylist>("/api/playlists/site", {
        site: d.site,
        site_id: d.site_id,
        title: d.title,
        owner: d.owner ?? null,
        cover_url: d.cover_url ?? null,
        track_count: d.track_count ?? null,
        ...(folder != null ? { folder_id: folder } : {}),
      });
      await this.load();
      this.version++;
      const f = folder != null ? this.folders.find((x) => x.id === folder) : null;
      const text = f ? `Saved ${saved.title} to ${f.name}` : `Saved ${saved.title} to your library`;
      if (was) {
        if (folder != null && was.folder_id !== folder) this.#undoable(text, () => this.#setSiteFolder(was.id, was.folder_id));
        else this.library.notice = `${saved.title} is already in your library`;
      } else this.#undoable(text, () => del(`/api/playlists/site/${saved.id}`));
      return saved;
    } catch (e) {
      this.library.say(e);
      return null;
    }
  }

  /** What the site says now, after the playlist was opened: kept quietly. */
  async refreshSite(id: number, d: Omit<SiteDetails, "site" | "site_id">) {
    const p = this.sites.find((x) => x.id === id);
    if (!p) return;
    const same =
      p.title === d.title &&
      (p.owner ?? null) === (d.owner ?? null) &&
      (p.cover_url ?? null) === (d.cover_url ?? null) &&
      (d.track_count == null || p.track_count === d.track_count);
    if (same) return;
    try {
      const r = await patch<SitePlaylist>(`/api/playlists/site/${id}`, {
        title: d.title,
        owner: d.owner ?? null,
        cover_url: d.cover_url ?? null,
        track_count: d.track_count ?? null,
      });
      const i = this.sites.findIndex((x) => x.id === id);
      if (i >= 0) this.sites[i] = r;
    } catch {
      /* the panel keeps what it had */
    }
  }

  /** Puts a saved site playlist in a folder, or at the top level with null. */
  async moveSiteToFolder(id: number, folderId: number | null) {
    const p = this.sites.find((x) => x.id === id);
    if (!p || p.folder_id === folderId) return;
    try {
      const was = p.folder_id;
      await this.#setSiteFolder(id, folderId);
      const f = this.folders.find((x) => x.id === folderId);
      const text = f ? `Moved ${p.title} to ${f.name}` : `Moved ${p.title} out of its folder`;
      if (this.undo) this.undo.push(text, () => this.#setSiteFolder(id, was));
      else this.library.notice = text;
    } catch (e) {
      this.library.say(e);
    }
  }

  async #setSiteFolder(id: number, folderId: number | null) {
    await post(`/api/playlists/site/${id}/folder`, { folder_id: folderId });
    await this.load();
    this.version++;
  }

  /** Takes a saved site playlist out of the library (it held no songs). */
  async removeSite(id: number): Promise<boolean> {
    const p = this.sites.find((x) => x.id === id);
    try {
      await del(`/api/playlists/site/${id}`);
      this.sites = this.sites.filter((x) => x.id !== id);
      this.version++;
      if (p)
        this.#undoable(`Removed ${p.title} from your library`, () =>
          post("/api/playlists/site", {
            site: p.site,
            site_id: p.site_id,
            title: p.title,
            owner: p.owner,
            cover_url: p.cover_url,
            track_count: p.track_count,
            ...(p.folder_id != null ? { folder_id: p.folder_id } : {}),
          }),
        );
      return true;
    } catch (e) {
      this.library.say(e);
      return false;
    }
  }

  /** The "Move to folder" menu entry for a saved site playlist. */
  siteFolderMenu(p: Pick<SitePlaylist, "id" | "folder_id">): MenuItem {
    return {
      label: "Move to folder",
      items: [
        {
          label: "New folder",
          run: async () => {
            const f = await this.createFolder();
            if (f) await this.moveSiteToFolder(p.id, f.id);
          },
        },
        ...(p.folder_id != null ? [{ label: "Top level", run: () => this.moveSiteToFolder(p.id, null) }] : []),
        ...this.#folderChoices(
          (f) => void this.moveSiteToFolder(p.id, f.id),
          (f) => f.id === p.folder_id,
        ),
      ],
    };
  }

  /**
   * A new playlist of the user's own holding these site songs, in order
   * (a Murmur copy of a site playlist). Each song is the library song it
   * already is (by link), else the library song the exact name rule found
   * for it (`possible`, a downloaded one first), else its own stream, added
   * as a streaming entry with the usual download question, asked once.
   * Undo removes the playlist and the streaming entries it added, unless
   * they were downloaded or put in another playlist since. Files are never
   * touched.
   */
  async makeCopy(
    name: string,
    description: string,
    songs: SearchResult[],
    folder: number | null = null,
  ): Promise<{ playlist: PlaylistSummary; added: number[] } | null> {
    let made: PlaylistSummary | null = null;
    try {
      made = await post<PlaylistSummary>("/api/playlists", { name });
      await patch(`/api/playlists/${made.id}`, { description });
      if (folder != null) await post(`/api/playlists/${made.id}/folder`, { folder_id: folder });
      const own = (t: SearchResult) => t.library?.track_id ?? t.possible?.track_id ?? null;
      const streams = [
        ...new Map(songs.filter((t) => own(t) == null).map((t) => [t.url, { ...t, possible: null }])).values(),
      ];
      const entries = streams.length ? await this.library.addMany(streams) : [];
      const byUrl = new Map<string, number>();
      const added: number[] = [];
      streams.forEach((t, i) => {
        const e = entries[i];
        if (!e) return;
        byUrl.set(t.url, e.id);
        added.push(e.id);
      });
      const ids = songs.map((t) => own(t) ?? byUrl.get(t.url) ?? null).filter((x): x is number => x != null);
      if (ids.length) await post(`/api/playlists/${made.id}/tracks`, { track_ids: ids });
      await this.load();
      this.version++;
      const id = made.id;
      const text = `Made ${made.name}, a copy with ${ids.length} ${ids.length === 1 ? "song" : "songs"}`;
      if (this.undo) this.#undoable(text, () => removeCopy(id, added));
      else this.library.notice = text;
      return { playlist: this.list.find((p) => p.id === id) ?? made, added };
    } catch (e) {
      // Nothing half made: the playlist goes again.
      if (made) await del(`/api/playlists/${made.id}`).catch(() => undefined);
      await this.load();
      this.library.say(e);
      return null;
    }
  }

  /** "Rap / Internet": where a folder sits, for menus. */
  folderPath(id: number): string {
    const names: string[] = [];
    for (let at: number | null = id, n = 0; at != null && n < 1000; n++) {
      const f = this.folders.find((x) => x.id === at);
      if (!f) break;
      names.unshift(f.name);
      at = f.parent_id;
    }
    return names.join(" / ");
  }

  /**
   * The pictures a folder's cover is made from: one for each playlist inside
   * it (the folders inside first, as it plays), the user's own picture
   * where there is one.
   */
  folderCovers(id: number): CoverTile[] {
    const out: CoverTile[] = [];
    const walk = (folder: number, depth: number) => {
      if (depth > 1000) return;
      for (const f of this.foldersIn(folder)) walk(f.id, depth + 1);
      // Own playlists and saved site ones, by name, as the panel lists them.
      const own = this.playlistsIn(folder).map((p) => ({ name: p.name, tile: playlistTile(p) }));
      const sites = this.sitesIn(folder).map((p) => ({
        name: p.title,
        tile: p.cover_url ? { track_id: 0, src: p.cover_url } : undefined,
      }));
      for (const x of [...own, ...sites].sort((a, b) => byName(a.name, b.name))) if (x.tile) out.push(x.tile);
    };
    walk(id, 0);
    return out;
  }

  /** The songs a folder plays, in order, each once. */
  async folderTracks(id: number): Promise<Track[]> {
    const r = await get<{ tracks: Track[] }>(`/api/playlists/folders/${id}/tracks`);
    return r.tracks;
  }

  /** Folders to pick from in a menu, by where they sit ("Rap / Internet"), skipping `except`'s own. */
  #folderChoices(pick: (f: PlaylistFolder) => void, except?: (f: PlaylistFolder) => boolean): MenuItem[] {
    return this.folders
      .filter((f) => !except?.(f))
      .map((f) => ({ label: this.folderPath(f.id), icon: "folder" as const, folder: f }))
      .sort((a, b) => a.label.localeCompare(b.label, undefined, { sensitivity: "base", numeric: true }))
      .map(({ label, icon, folder }) => ({ label, icon, run: () => pick(folder) }));
  }

  /** The "Move to folder" menu entry for a playlist. */
  folderMenu(p: Pick<PlaylistSummary, "id" | "folder_id">): MenuItem {
    return {
      label: "Move to folder",
      items: [
        {
          label: "New folder",
          run: async () => {
            const f = await this.createFolder();
            if (f) await this.moveToFolder(p.id, f.id);
          },
        },
        ...(p.folder_id != null ? [{ label: "Top level", run: () => this.moveToFolder(p.id, null) }] : []),
        ...this.#folderChoices(
          (f) => void this.moveToFolder(p.id, f.id),
          (f) => f.id === p.folder_id,
        ),
      ],
    };
  }

  /** The "Move to folder" menu entry for a folder: any folder but itself and its own. */
  moveFolderMenu(f: Pick<PlaylistFolder, "id" | "parent_id">): MenuItem {
    return {
      label: "Move to folder",
      items: [
        ...(f.parent_id != null ? [{ label: "Top level", run: () => void this.moveFolder(f.id, null) }] : []),
        ...this.#folderChoices(
          (to) => void this.moveFolder(f.id, to.id),
          (to) => to.id === f.parent_id || !this.canHold(f.id, to.id),
        ),
      ],
    };
  }

  /** Deletes the playlist only: its songs stay in the library, files untouched. */
  async remove(id: number): Promise<boolean> {
    // Kept so Undo can make it again: its details and every song as it was.
    let kept: Playlist | null = null;
    let picture: Blob | null = null;
    try {
      kept = await get<Playlist>(`/api/playlists/${id}`);
      if (kept.picture != null) picture = await getBlob(`/api/playlists/${id}/picture`);
    } catch {
      /* it goes without an undo */
    }
    try {
      await del(`/api/playlists/${id}`);
      this.list = this.list.filter((p) => p.id !== id);
      this.version++;
      if (kept) {
        const was = kept;
        this.#undoable(`Deleted playlist ${was.name}`, async () => {
          const made = await post<PlaylistSummary>("/api/playlists", { name: was.name });
          if (was.description) await patch(`/api/playlists/${made.id}`, { description: was.description });
          if (was.folder_id != null) await post(`/api/playlists/${made.id}/folder`, { folder_id: was.folder_id });
          if (picture) await putBytes(`/api/playlists/${made.id}/picture`, picture);
          const items = was.entries.map((e, position) => ({ track_id: e.track.id, position, added_at: e.added_at }));
          if (items.length) await post(`/api/playlists/${made.id}/entries/restore`, { items });
        });
      }
      return true;
    } catch (e) {
      this.library.say(e);
      return false;
    }
  }

  /** Adds library songs (by track ID) and says where they went. */
  async addTracks(p: PlaylistRef, trackIds: number[], at?: number): Promise<Added | null> {
    if (!trackIds.length) return null;
    try {
      const r = await post<Added>(`/api/playlists/${p.id}/tracks`, { track_ids: trackIds });
      const added = r.added_ids ?? [];
      // Songs go in at the end; dropped between two rows, they move there
      // before anything reloads.
      if (at != null && added.length) await this.#place(p.id, added, at);
      this.#changed(r.playlist);
      const text = addedMessage(r, r.playlist.name);
      if (this.undo && added.length)
        // Undo takes just the songs that went in this time back out again.
        this.undo.push(text, async () => {
          const now = await get<Playlist>(`/api/playlists/${p.id}`);
          const gone = now.entries.filter((e) => added.includes(e.track.id)).map((e) => e.entry_id);
          if (gone.length) await post(`/api/playlists/${p.id}/entries/remove`, { entry_ids: gone });
        });
      else {
        // An earlier add's Undo toast would sit on top of this and hide it.
        this.undo?.dismiss();
        this.library.notice = text;
      }
      return r;
    } catch (e) {
      this.library.say(e);
      return null;
    }
  }

  async #place(id: number, trackIds: number[], slot: number) {
    try {
      const now = await get<Playlist>(`/api/playlists/${id}`);
      const entry_ids = now.entries.filter((e) => trackIds.includes(e.track.id)).map((e) => e.entry_id);
      if (entry_ids.length) await post(`/api/playlists/${id}/entries/move`, { entry_ids, slot });
    } catch (e) {
      this.library.say(e);
    }
  }

  /**
   * Adds songs from the sites: each goes into the library first (a streaming
   * entry, with the download question asked once for all of them), then
   * into the playlist. Returns the library entries in the same order.
   */
  async addSongs(p: PlaylistRef, songs: SongToAdd[], at?: number) {
    const tracks = await this.library.addMany(songs);
    const ids = tracks.filter((t) => t != null).map((t) => t.id);
    await this.addTracks(p, ids, at);
    return tracks;
  }

  /** Songs dropped on a playlist in the panel. A playlist's own row
   * dropped back on it does nothing. */
  async dropOn(p: PlaylistRef, what: DragSongs, at?: number) {
    if (what.kind === "tracks") {
      if (what.from?.playlist === p.id) return;
      await this.addTracks(p, what.ids, at);
    } else {
      await this.addSongs(p, what.songs, at);
    }
  }

  /** Songs dropped on "+": a new playlist holding them. */
  async dropOnNew(what: DragSongs) {
    await this.addToNew((p) => this.dropOn(p, { ...what, ...(what.kind === "tracks" ? { from: undefined } : {}) }));
  }

  /** Makes a playlist named on the spot and adds to it. */
  async addToNew(add: (p: PlaylistRef) => Promise<unknown>) {
    const p = await this.create();
    if (p) await add(p);
  }

  async removeEntry(id: number, entryId: number) {
    try {
      await del(`/api/playlists/${id}/entries/${entryId}`);
      await this.load();
      this.version++;
    } catch (e) {
      this.library.say(e);
    }
  }

  /** Takes a selection out of the playlist; the songs stay in the library. */
  async removeEntries(id: number, entryIds: number[], restore?: RestoreItem[]) {
    if (!entryIds.length) return;
    try {
      const r = await post<{ removed: number }>(`/api/playlists/${id}/entries/remove`, { entry_ids: entryIds });
      const name = this.list.find((p) => p.id === id)?.name;
      // With how they were, the removal can be undone: back to the same places.
      if (restore?.length && r.removed > 0 && this.undo) {
        const what = r.removed === 1 ? "1 song" : `${r.removed} songs`;
        this.undo.push(`Removed ${what}${name ? ` from ${name}` : ""}`, async () => {
          await post(`/api/playlists/${id}/entries/restore`, { items: restore });
          await this.load();
          this.version++;
        });
      } else if (r.removed > 1 && name) this.library.notice = `Removed ${r.removed} songs from ${name}`;
      await this.load();
      this.version++;
    } catch (e) {
      this.library.say(e);
    }
  }

  /** Every playlist inside a folder, at any depth. */
  playlistsInside(folder: number): PlaylistSummary[] {
    const out: PlaylistSummary[] = [];
    const walk = (id: number, depth: number) => {
      if (depth > 1000) return;
      for (const f of this.foldersIn(id)) walk(f.id, depth + 1);
      out.push(...this.playlistsIn(id));
    };
    walk(folder, 0);
    return out;
  }

  /**
   * Takes library songs out of several playlists at once (from a folder's
   * page). The songs stay in the library. One Undo puts every entry back
   * where it was.
   */
  async removeSongs(from: readonly PlaylistRef[], trackIds: readonly number[]) {
    const wanted = new Set(trackIds);
    const done: { id: number; name: string; items: RestoreItem[] }[] = [];
    try {
      for (const p of from) {
        const now = await get<Playlist>(`/api/playlists/${p.id}`);
        const gone: number[] = [];
        const items: RestoreItem[] = [];
        now.entries.forEach((e, position) => {
          if (!wanted.has(e.track.id)) return;
          gone.push(e.entry_id);
          items.push({ track_id: e.track.id, position, added_at: e.added_at });
        });
        if (!gone.length) continue;
        await post(`/api/playlists/${p.id}/entries/remove`, { entry_ids: gone });
        done.push({ id: p.id, name: p.name, items });
      }
    } catch (e) {
      this.library.say(e);
    }
    // Whatever did go can be undone, even if a later playlist failed.
    if (!done.length) return done;
    const songs = new Set(done.flatMap((d) => d.items.map((i) => i.track_id))).size;
    const what = songs === 1 ? "1 song" : `${songs} songs`;
    const where = done.length === 1 ? done[0].name : `${done.length} playlists`;
    const text = `Removed ${what} from ${where}`;
    if (this.undo)
      this.undo.push(text, async () => {
        for (const d of done) await post(`/api/playlists/${d.id}/entries/restore`, { items: d.items });
        await this.load();
        this.version++;
      });
    else this.library.notice = text;
    await this.load();
    this.version++;
    return done;
  }

  /** Moves a selection together into the gap before the entry at `slot`. */
  async moveEntries(id: number, entryIds: number[], slot: number, before?: number[]) {
    try {
      await post(`/api/playlists/${id}/entries/move`, { entry_ids: entryIds, slot });
      this.#undoOrder(id, before);
      await this.load();
      this.version++;
    } catch (e) {
      this.library.say(e);
    }
  }

  /** Remembers how to undo an edit; after it runs the lists are loaded again. */
  #undoable(text: string, run: () => Promise<unknown>, toast = true) {
    this.undo?.push(
      text,
      async () => {
        await run();
        await this.load();
        this.version++;
      },
      toast,
    );
  }

  async #setName(id: number, name: string) {
    await patch(`/api/playlists/${id}`, { name });
  }

  async #setFolderName(id: number, name: string) {
    await patch(`/api/playlists/folders/${id}`, { name });
  }

  async #setFolder(id: number, folderId: number | null) {
    await post(`/api/playlists/${id}/folder`, { folder_id: folderId });
    await this.load();
    this.version++;
  }

  /** A reorder can be undone (Ctrl+Z only) by setting the order it had before. */
  #undoOrder(id: number, before?: number[]) {
    if (!before?.length || !this.undo) return;
    this.undo.push(
      "Moved songs",
      async () => {
        await post(`/api/playlists/${id}/entries/order`, { entry_ids: before });
        await this.load();
        this.version++;
      },
      false,
    );
  }

  /** The songs a playlist or folder plays, in its own order, each that can play
   * (a folder's songs once each). */
  async playableTracks(what: { playlist: number } | { folder: number }): Promise<Track[]> {
    return (await this.playableEntries(what)).map((e) => e.track);
  }

  /** The same songs, each with when it joined the list, which "Date added" sorts by. */
  async playableEntries(what: { playlist: number } | { folder: number }): Promise<{ track: Track; added: string }[]> {
    const entries =
      "folder" in what
        ? (await this.folderTracks(what.folder)).map((t) => ({ track: t, added: t.added_at }))
        : (await get<{ entries: { track: Track; added_at: string }[] }>(`/api/playlists/${what.playlist}`)).entries.map(
            (e) => ({ track: e.track, added: e.added_at }),
          );
    return entries.filter(({ track: t }) => (hasFile(t) || t.source_url != null) && !this.library.isGone(t));
  }

  async move(id: number, entryId: number, to: number, before?: number[]) {
    try {
      await post(`/api/playlists/${id}/entries/${entryId}/move`, { to });
      this.#undoOrder(id, before);
      await this.load();
      this.version++;
    } catch (e) {
      this.library.say(e);
    }
  }

  /** For each library song, the playlists that hold it. */
  async membership(trackIds: number[]): Promise<Record<number, PlaylistRef[]>> {
    if (!trackIds.length) return {};
    const r = await get<{ tracks: Record<string, PlaylistRef[]> }>(
      `/api/playlists/membership?tracks=${trackIds.join(",")}`,
    );
    return r.tracks as unknown as Record<number, PlaylistRef[]>;
  }

  /**
   * A checkbox for every playlist, for "Add to playlist": ticked when it has
   * the songs, a dash when it has only some. Clicking adds them (the missing
   * ones), or takes them out of a ticked one, and leaves the menu open.
   *
   * `songs` holds one library id per song, null for one that isn't in the
   * library yet (and so is in no playlist). `add` puts those into the library
   * and the playlist, and answers with their ids. With no `songs` there's
   * nothing to tick from, so the items just add.
   */
  checklist(add: (p: PlaylistRef) => Promise<unknown>, songs: readonly (number | null | undefined)[] = []): MenuItem[] {
    const items = this.open.map((p) => ({ p, item: { label: p.name, icon: "playlist" as const } }));
    if (!songs.length) return items.map(({ p, item }) => ({ ...item, run: () => void add(p) }));

    let ids = [...new Set(songs.filter((id): id is number => id != null))];
    let missing = songs.filter((id) => id == null).length;
    let counts = $state.raw<Map<number, number> | null>(null);
    /** Boxes clicked whose change isn't done yet: shown as they will be. */
    let pending = $state.raw<ReadonlyMap<number, boolean>>(new Map());
    /** Where songs unticked here were, so ticking again puts them back there. */
    const taken = new Map<number, RestoreItem[]>();
    let asked: number | null = null;
    let latest = 0;
    /** One change at a time, in the order clicked. */
    let queue = Promise.resolve();
    const waiting = new Map<number, number>();

    /** The newest question: an older answer is out of date. */
    let newest = Promise.resolve();
    const ask = (): Promise<void> => (newest = read(++latest));
    /** Waits until the newest answer is in, whoever asked for it. */
    const settled = async () => {
      let waited;
      do await (waited = newest);
      while (waited !== newest);
    };
    const read = async (mine: number) => {
      const found = new Map<number, number>();
      try {
        // In parts: the songs go in the address.
        for (let i = 0; i < ids.length; i += 500) {
          const m = await this.membership(ids.slice(i, i + 500));
          for (const lists of Object.values(m)) for (const p of lists) found.set(p.id, (found.get(p.id) ?? 0) + 1);
        }
        if (mine === latest) counts = found;
      } catch {
        /* the boxes stay as they were */
      }
    };

    // Asked as the menu opens, so the ticks are there when the list shows.
    if (ids.length) {
      asked = this.version;
      void ask();
    }

    const box = (id: number): Tick => {
      // Asked again after the playlists change.
      const version = this.version;
      if (asked !== version && ids.length) {
        asked = version;
        void ask();
      }
      const total = ids.length + missing;
      const want = pending.get(id);
      if (want !== undefined) return { state: want ? "on" : "off", text: null };
      const n = counts?.get(id) ?? 0;
      if (!n) return { state: "off", text: null };
      if (n < total) return { state: "some", text: `${n} of ${total}` };
      return { state: "on", text: null };
    };

    const change = async (p: PlaylistRef, on: boolean) => {
      if (!on) {
        const [done] = await this.removeSongs([p], ids);
        if (done) taken.set(p.id, done.items);
        return;
      }
      const before = taken.get(p.id);
      if (before) {
        taken.delete(p.id);
        await this.#putBack(p, before);
      } else if (!missing) {
        await this.addTracks(p, ids);
      } else {
        // Now they're in the library, they have ids like any other.
        const now = await add(p);
        if (Array.isArray(now) && now.length) {
          ids = [...new Set(now as number[])];
          missing = 0;
          asked = null;
        }
      }
    };

    const toggle = (p: PlaylistRef) => {
      // What the box showed decides, so a click never removes unseen.
      const on = box(p.id).state !== "on";
      pending = new Map(pending).set(p.id, on);
      waiting.set(p.id, (waiting.get(p.id) ?? 0) + 1);
      queue = queue
        .then(() => change(p, on))
        .catch((e) => this.library.say(e))
        .then(async () => {
          // Ask what's there now and wait for it, so a box never flicks back
          // to how it was while the answer is on its way.
          if (ids.length) {
            asked = this.version;
            void ask();
            await settled();
          }
          const left = waiting.get(p.id)! - 1;
          waiting.set(p.id, left);
          if (!left) {
            const next = new Map(pending);
            next.delete(p.id);
            pending = next;
          }
        });
    };

    return items.map(({ p, item }) => ({ ...item, stay: true, box: () => box(p.id), run: () => toggle(p) }));
  }

  /** Puts unticked songs back where they were; Undo takes them out again. */
  async #putBack(p: PlaylistRef, items: RestoreItem[]) {
    await post(`/api/playlists/${p.id}/entries/restore`, { items });
    await this.load();
    this.version++;
    const songs = new Set(items.map((i) => i.track_id));
    this.#undoable(addedMessage({ added: songs.size, already: 0 }, p.name), async () => {
      const now = await get<Playlist>(`/api/playlists/${p.id}`);
      const gone = now.entries.filter((e) => songs.has(e.track.id)).map((e) => e.entry_id);
      if (gone.length) await post(`/api/playlists/${p.id}/entries/remove`, { entry_ids: gone });
    });
  }

  /** The "Add to playlist" menu entry: a new one first, then every playlist.
   *  `songs`: the library ids of what would be added, to tick who has them. */
  addMenu(add: (p: PlaylistRef) => Promise<unknown>, songs: readonly (number | null | undefined)[] = []): MenuItem {
    return {
      label: "Add to playlist",
      items: [{ label: "New playlist", run: () => this.addToNew(add) }, divider, ...this.checklist(add, songs)],
    };
  }

  /** The "In playlists" menu entry, or null when the song is in none. */
  async inMenu(trackId: number | null | undefined, open: (p: PlaylistRef, at: number) => void): Promise<MenuItem | null> {
    if (trackId == null) return null;
    try {
      const m = await this.membership([trackId]);
      const lists = m[trackId] ?? [];
      if (!lists.length) return null;
      return {
        label: `In playlists (${lists.length})`,
        items: lists.map((p) => ({ label: p.name, icon: "playlist" as const, run: () => open(p, trackId) })),
      };
    } catch {
      return null;
    }
  }
}
