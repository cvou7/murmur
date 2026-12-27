// Auto playlists as the UI sees them: the list for the library
// panel, and making, changing and deleting them. The backend's
// `autoplaylists` module owns the rules and works the songs out each time.

import { getContext, setContext } from "svelte";
import { del, get, getBlob, post, put, putBytes } from "./api";
import { preparePicture } from "./picture";
import type { Undo } from "./undo.svelte";
import type { Library } from "./library.svelte";
import { blankSpec, type AutoPlaylist, type Spec } from "./autorules";
import type { Track } from "./types";

const KEY = Symbol("autoplaylists");

export function provideAutoPlaylists(a: AutoPlaylists) {
  setContext(KEY, a);
}

/** The auto playlists, or null when the module is off. */
export function useAutoPlaylists(): AutoPlaylists | null {
  return getContext<AutoPlaylists | undefined>(KEY) ?? null;
}

/** One auto playlist with the songs that match now, in order. */
export interface AutoView extends AutoPlaylist {
  tracks: Track[];
  duration: number;
}

export interface Preview {
  count: number;
  duration: number;
  tracks: Track[];
}

export class AutoPlaylists {
  list = $state<AutoPlaylist[]>([]);
  /** Goes up when one is made, changed or deleted, so open pages reload. */
  version = $state(0);
  /** One whose page should open with its rules (the panel's "Edit rules"). */
  openRules = $state<number | null>(null);

  constructor(
    private library: Library,
    /** Where a picture change is remembered, to take it back. */
    private undo?: Undo,
  ) {}

  async load() {
    try {
      const r = await get<{ auto_playlists: AutoPlaylist[] }>("/api/autoplaylists");
      this.list = r.auto_playlists;
    } catch (e) {
      this.library.say(e);
    }
  }

  /** Makes an empty one, named like a new playlist; its rules come after. */
  createBlank(): Promise<AutoPlaylist | null> {
    const taken = new Set(this.list.map((a) => a.name));
    let n = 1;
    while (taken.has(`My auto playlist ${n}`)) n++;
    return this.create(`My auto playlist ${n}`, blankSpec());
  }

  async create(name: string, spec: Spec): Promise<AutoPlaylist | null> {
    try {
      const made = await post<AutoPlaylist>("/api/autoplaylists", { name, ...spec });
      await this.load();
      this.version++;
      return made;
    } catch (e) {
      this.library.say(e);
      return null;
    }
  }

  async update(id: number, name: string, spec: Spec): Promise<AutoPlaylist | null> {
    try {
      const saved = await put<AutoPlaylist>(`/api/autoplaylists/${id}`, { name, ...spec });
      await this.load();
      this.version++;
      return saved;
    } catch (e) {
      this.library.say(e);
      return null;
    }
  }

  async remove(id: number): Promise<boolean> {
    try {
      await del(`/api/autoplaylists/${id}`);
      await this.load();
      this.version++;
      return true;
    } catch (e) {
      this.library.say(e);
      return false;
    }
  }

  /** Gives it a picture of the user's choosing, in place of the songs' covers. */
  async setPicture(id: number, file: Blob): Promise<AutoPlaylist | null> {
    return this.#picture(id, "Changed the picture of", async () =>
      putBytes<AutoPlaylist>(`/api/autoplaylists/${id}/picture`, await preparePicture(file)),
    );
  }

  /** Goes back to the cover from the songs. */
  async clearPicture(id: number): Promise<AutoPlaylist | null> {
    return this.#picture(id, "Went back to the cover from the songs in", () => del<AutoPlaylist>(`/api/autoplaylists/${id}/picture`));
  }

  async #picture(id: number, did: string, change: () => Promise<AutoPlaylist>): Promise<AutoPlaylist | null> {
    try {
      const had = this.list.find((a) => a.id === id)?.picture != null;
      const was = had ? await getBlob(`/api/autoplaylists/${id}/picture`) : null;
      const changed = await change();
      await this.#changed();
      this.undo?.push(
        `${did} ${changed.name}`,
        async () => {
          if (was) await putBytes(`/api/autoplaylists/${id}/picture`, was);
          else await del(`/api/autoplaylists/${id}/picture`);
          await this.#changed();
        },
        false,
      );
      return changed;
    } catch (e) {
      this.library.say(e);
      return null;
    }
  }

  async #changed() {
    await this.load();
    this.version++;
  }

  /** How many songs would match, and the first few. Null when it can't be told. */
  async preview(spec: Spec): Promise<Preview | { error: string }> {
    try {
      return await post<Preview>("/api/autoplaylists/preview", spec);
    } catch (e) {
      return { error: e instanceof Error ? e.message : String(e) };
    }
  }
}
