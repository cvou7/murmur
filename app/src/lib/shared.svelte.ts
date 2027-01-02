// Shared playlists as the UI sees them: who's in each one, what the user may
// do there, and the two dialogs (share, join). The backend's shared module
// owns the data and does the syncing; the playlist itself is an ordinary one.
//
// An invite code is a secret: it goes from the backend's answer straight to
// the clipboard and the dialog that shows it, and is kept nowhere.

import { getContext, setContext } from "svelte";
import { del, get, post, put, url } from "./api";
import type { Library } from "./library.svelte";
import type { Playlists } from "./playlists.svelte";

export type Role = "edit" | "listen";

export interface Friend {
  id: string;
  name: string;
  me: boolean;
  /** Null for the owner. */
  role: Role | "removed" | null;
  left: boolean;
  online: boolean;
  /** Connected straight to them; false through a relay, null when they're away. */
  direct: boolean | null;
}

export interface SharedList {
  id: string;
  playlist_id: number | null;
  /** `waiting`: joining, nobody answered yet. `removed` and `closed`: over,
   * and the playlist stayed as an ordinary one. */
  status: "waiting" | "on" | "removed" | "closed";
  title: string | null;
  mine: boolean;
  can_edit: boolean;
  people: Friend[];
  /** Invite codes that still work. */
  codes: number;
  version: string;
}

interface Answer {
  name: string | null;
  relay: boolean | null;
  lists: SharedList[];
}

const KEY = Symbol("shared");

export function provideShared(s: Shared) {
  setContext(KEY, s);
}

/** Shared playlists, or null when the module is off. */
export function useShared(): Shared | null {
  return getContext<Shared | undefined>(KEY) ?? null;
}

/** What to call somebody who gave no name. */
export function nameOf(p: Pick<Friend, "name">): string {
  return p.name || "Somebody";
}

/** The people still in it. */
export function inIt(l: Pick<SharedList, "people">): Friend[] {
  return l.people.filter((p) => !p.left && p.role !== "removed");
}

/** "Ben", "Ben and Cam", "Ben, Cam and 2 others": everybody but the user. */
export function withWhom(l: Pick<SharedList, "people">): string {
  const names = inIt(l).filter((p) => !p.me).map(nameOf);
  if (names.length < 3) return names.join(" and ");
  const more = names.length - 2;
  return `${names[0]}, ${names[1]} and ${more} ${more === 1 ? "other" : "others"}`;
}

/** Where somebody is, in a few words. */
export function presence(p: Pick<Friend, "me" | "online" | "direct">): string {
  if (p.me) return "You";
  if (!p.online) return "Offline";
  return p.direct === false ? "Online, through a relay" : "Online";
}

/** Why a playlist stopped being shared, or null while it is. */
export function endedNote(l: SharedList): string | null {
  if (l.mine || l.playlist_id == null) return null;
  const owner = l.people.find((p) => p.role == null);
  const who = owner ? nameOf(owner) : "The owner";
  if (l.status === "closed") return `${who} stopped sharing this playlist. This copy is yours now and won't update.`;
  if (l.status === "removed") return `${who} took you out of this playlist. This copy is yours now and won't update.`;
  return null;
}

/** What deleting a playlist does beyond the playlist itself. */
export function deleteNote(l: SharedList | null): string | null {
  if (!l) return null;
  return l.mine
    ? "This also stops sharing it. Your friends keep their copies, which won't update any more."
    : "You also leave the shared playlist. Your friends keep theirs.";
}

export class Shared {
  /** The name friends see; null until it's asked for the first time. */
  name = $state<string | null>(null);
  /** Whether the relay that finds friends answers; null while nothing is shared. */
  relay = $state<boolean | null>(null);
  lists = $state.raw<SharedList[]>([]);
  /** The playlist whose sharing dialog is open. */
  sharing = $state<{ id: number; name: string } | null>(null);
  /** The join dialog is open. */
  joining = $state(false);

  #events: EventSource | null = null;
  #seen: Map<string, string> | null = null;
  #loading = false;
  #again = false;

  constructor(
    private library: Library,
    private playlists: Playlists,
  ) {}

  start() {
    this.#events = new EventSource(url("/api/shared/events"));
    // One comes as soon as it's open, also after a dropped connection.
    this.#events.addEventListener("changed", () => void this.load());
  }

  stop() {
    this.#events?.close();
    this.#events = null;
  }

  /** Reads everything; what comes in while reading is read once more after. */
  async load() {
    if (this.#loading) {
      this.#again = true;
      return;
    }
    this.#loading = true;
    try {
      do {
        this.#again = false;
        this.#take(await get<Answer>("/api/shared"));
      } while (this.#again);
    } catch {
      /* the next event asks again */
    } finally {
      this.#loading = false;
    }
  }

  #take(a: Answer) {
    this.name = a.name;
    this.relay = a.relay;
    const before = this.#seen;
    const was = new Map(this.lists.map((l) => [l.id, l.status]));
    this.lists = a.lists;
    this.playlists.locked = new Set(
      a.lists.flatMap((l) => (l.status === "on" && !l.can_edit && l.playlist_id != null ? [l.playlist_id] : [])),
    );
    this.#seen = new Map(a.lists.map((l) => [l.id, `${l.status}${l.version}`]));
    if (!before) return;
    // Songs a friend added are new in the library too.
    if (a.lists.some((l) => before.get(l.id) !== `${l.status}${l.version}`)) {
      this.playlists.version++;
      this.library.changed();
    }
    for (const l of a.lists) {
      if (was.get(l.id) === "waiting" && l.status === "on" && !this.joining) {
        this.library.notice = `You're in ${l.title ?? "the shared playlist"} now`;
      }
    }
  }

  /** How a playlist is shared, or null when it isn't. */
  of(playlist: number | null | undefined): SharedList | null {
    return this.lists.find((l) => l.status === "on" && l.playlist_id === playlist && playlist != null) ?? null;
  }

  /** A playlist whose sharing ended and hasn't been acknowledged. */
  ended(playlist: number | null | undefined): SharedList | null {
    return this.lists.find((l) => l.playlist_id === playlist && playlist != null && endedNote(l) != null) ?? null;
  }

  /** Joins nobody answered yet, and ones that were turned down. */
  get pending(): SharedList[] {
    return this.lists.filter((l) => l.status === "waiting" || (l.status === "removed" && l.playlist_id == null));
  }

  // These throw, so the dialogs can show what went wrong where it happened.

  async #setName(name: string) {
    if (name.trim() === this.name) return;
    await put("/api/shared/name", { name });
  }

  async share(playlist: number, name: string) {
    await this.#setName(name);
    await post("/api/shared", { playlist_id: playlist });
    await this.load();
  }

  /** Makes an invite code. */
  async invite(l: SharedList, role: Role): Promise<{ code: string; days: number }> {
    const made = await post<{ code: string; days: number }>(`/api/shared/${l.id}/codes`, { role });
    await this.load();
    return made;
  }

  async endCodes(l: SharedList) {
    await del(`/api/shared/${l.id}/codes`);
    await this.load();
  }

  async setRole(l: SharedList, who: string, role: Role | "removed") {
    await put(`/api/shared/${l.id}/people/${who}`, { role });
    await this.load();
  }

  /** Leaves, or for the owner stops sharing. */
  async leave(l: SharedList) {
    await post(`/api/shared/${l.id}/leave`);
    await this.load();
  }

  /** Gives the id of the list being joined. */
  async join(code: string, name: string): Promise<string> {
    await this.#setName(name);
    const { id } = await post<{ id: string }>("/api/shared/join", { code });
    await this.load();
    return id;
  }

  async forget(l: SharedList) {
    await del(`/api/shared/${l.id}`);
    await this.load();
  }
}
