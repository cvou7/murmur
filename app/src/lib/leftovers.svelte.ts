// Leftover files as the UI sees them: music files on this computer that
// aren't in the library. The backend's `library` module lists them and does
// everything to them; this keeps the list and what's ticked in it.

import { get, post } from "./api";
import type { Library } from "./library.svelte";
import { formatSize } from "./songinfo";

export interface Leftover {
  path: string;
  size: number;
  why: "removed" | "merged" | "swapped" | "earlier" | "not_added";
  /** The song it was merged into, or that plays another file now. */
  song: { id: number; title: string; artist: string | null } | null;
  /** The user said to leave it where it is. */
  kept: boolean;
}

interface Failed {
  path: string;
  why: string;
}

const cut = (path: string) => Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
export const fileName = (path: string) => path.slice(cut(path) + 1);
export const folderOf = (path: string) => path.slice(0, Math.max(cut(path), 0));
export const filesText = (n: number) => (n === 1 ? "1 file" : `${n.toLocaleString()} files`);

/** Why the file isn't in the library, in words. */
export function whyText(l: Leftover): string {
  const song = l.song && `“${l.song.title}”${l.song.artist ? ` by ${l.song.artist}` : ""}`;
  switch (l.why) {
    case "removed":
      return "You removed its song from your library";
    case "merged":
      return song ? `Merged into ${song}` : "Merged into a song that has left your library since";
    case "swapped":
      return song ? `${song} plays another file now` : "Its song played another file, and has left your library since";
    case "earlier":
      return "Taken out of your library a while ago";
    case "not_added":
      return "Not added to your library yet";
  }
}

/** "3 files, 41.2 MB". */
export function totalText(list: Leftover[]): string {
  return `${filesText(list.length)}, ${formatSize(list.reduce((n, l) => n + l.size, 0))}`;
}

export class Leftovers {
  files = $state<Leftover[] | null>(null);
  error = $state<string | null>(null);
  busy = $state(false);
  /** Paths ticked in the list. */
  picked = $state<string[]>([]);
  #library: Library;

  constructor(library: Library) {
    this.#library = library;
  }

  /** The ones to decide about, and the ones left alone. */
  get open(): Leftover[] {
    return (this.files ?? []).filter((l) => !l.kept);
  }
  get kept(): Leftover[] {
    return (this.files ?? []).filter((l) => l.kept);
  }

  async load() {
    try {
      this.files = (await get<{ files: Leftover[] }>("/api/library/leftovers")).files;
      this.error = null;
    } catch (e) {
      this.error = e instanceof Error ? e.message : String(e);
    }
    const here = new Set(this.files?.map((l) => l.path));
    this.picked = this.picked.filter((p) => here.has(p));
  }

  pick(paths: string[], on: boolean) {
    const rest = this.picked.filter((p) => !paths.includes(p));
    this.picked = on ? [...rest, ...paths] : rest;
  }

  /** One change at a time; the list is read again after it. */
  async #run(fn: () => Promise<void>) {
    if (this.busy) return;
    this.busy = true;
    try {
      await fn();
    } catch (e) {
      this.#library.say(e);
    }
    await this.load();
    this.busy = false;
  }

  #failed(failed: Failed[], what: string) {
    if (!failed.length) return;
    const [f] = failed;
    this.#library.say(failed.length === 1 ? `${fileName(f.path)} ${what}: ${f.why}` : `${filesText(failed.length)} ${what}. The first: ${f.why}`);
  }

  /** Sends files to the Recycle Bin (the user confirmed it). */
  delete(paths: string[]) {
    return this.#run(async () => {
      const r = await post<{ undo: number | null; deleted: number; failed: Failed[] }>("/api/library/leftovers/delete", { paths });
      if (r.undo != null)
        this.#library.undo?.push(`${filesText(r.deleted)} went to the Recycle Bin`, async () => {
          const b = await post<{ files_missing: number }>(`/api/library/leftovers/undo/${r.undo}`);
          await this.load();
          if (b.files_missing) this.#library.say(`${filesText(b.files_missing)} couldn't be taken out of the Recycle Bin.`);
        });
      this.#failed(r.failed, r.failed.length === 1 ? "wasn't deleted" : "weren't deleted");
    });
  }

  /** Makes them songs in the library again, where they are. */
  add(paths: string[]) {
    return this.#run(async () => {
      const r = await post<{ track_ids: number[]; failed: Failed[] }>("/api/library/leftovers/add", { paths });
      const n = r.track_ids.length;
      if (n) {
        this.#library.changed();
        this.#library.restored();
        this.#library.say(`Added ${filesText(n)} to your library.`);
      }
      this.#failed(r.failed, r.failed.length === 1 ? "wasn't added" : "weren't added");
    });
  }

  /** "Leave it": sets them aside, or takes that back. */
  leave(paths: string[], leave = true) {
    return this.#run(async () => {
      await post("/api/library/leftovers/leave", { paths, leave });
      this.pick(paths, false);
      if (leave)
        this.#library.undo?.push(`Left ${filesText(paths.length)} where ${paths.length === 1 ? "it is" : "they are"}`, async () => {
          await post("/api/library/leftovers/leave", { paths, leave: false });
          await this.load();
        });
    });
  }

  async reveal(path: string) {
    try {
      await post("/api/library/leftovers/reveal", { path });
    } catch (e) {
      this.#library.say(e);
    }
  }
}
