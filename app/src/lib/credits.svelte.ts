// Song credits as the UI sees them: songs whose artists the backend's
// `credits` module found more of, or wants the user to pick, and songs whose
// artists it changed (for Undo). The module owns the data and does the checks
// in the background; this keeps a copy and refreshes it now and then.

import { getContext, setContext } from "svelte";
import { get, post } from "./api";
import type { Library } from "./library.svelte";

const KEY = Symbol("credits");

export function provideCredits(c: Credits) {
  setContext(KEY, c);
}

/** Credits, or null when the module is off: no screen, panel entry or marks then. */
export function useCredits(): Credits | null {
  return getContext<Credits | undefined>(KEY) ?? null;
}

export interface CreditChoice {
  artists: string[];
  /** Who says so: "now", "YouTube Music", "MusicBrainz", "the title, as one artist"… */
  from: string[];
}

export interface CreditItem {
  track_id: number;
  title: string;
  artist: string | null;
  /** found: confirmed by a site, with Apply · review: the user picks. */
  state: "found" | "review" | "accepted" | "dismissed" | "clear" | "failed";
  /** Murmur changed the artists on its own (a credit in the title). */
  auto: boolean;
  before: string | null;
  choices: CreditChoice[];
}

/** Names compared the way the backend does: case and punctuation aside. */
function key(name: string): string {
  return name
    .toLowerCase()
    .replace(/&/g, " and ")
    .replace(/['’‘]/g, "")
    .replace(/[^\p{L}\p{N}]+/gu, "");
}

export interface NamePart {
  name: string;
  /** In one list and not the other: added on the new side, gone on the old. */
  changed: boolean;
}

/** Each side's names, marking the ones the other side doesn't have. */
export function diffArtists(before: string[], after: string[]): { before: NamePart[]; after: NamePart[] } {
  const b = new Set(before.map(key));
  const a = new Set(after.map(key));
  return {
    before: before.map((name) => ({ name, changed: !a.has(key(name)) })),
    after: after.map((name) => ({ name, changed: !b.has(key(name)) })),
  };
}

/** Why a choice is offered, as a short sentence. */
export function reason(from: string[]): string {
  const f = from.filter((x) => x !== "now");
  const sites = f.filter((x) => x === "YouTube Music" || x === "MusicBrainz");
  const parts: string[] = [];
  if (sites.length) parts.push(`Listed this way on ${fromText(sites)}`);
  if (f.includes("artists in your library")) parts.push("each name is an artist in your library");
  for (const x of f) {
    const m = x.match(/^the (title|description)(?:, as (separate artists|one artist))?$/);
    if (m) parts.push(`from the song's ${m[1]}${m[2] ? `, read as ${m[2]}` : ""}`);
  }
  const text = parts.join("; ");
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/** The artists an item had before Murmur looked, as a list. */
export function nowArtists(item: CreditItem): string[] {
  return item.choices[0]?.from.includes("now") ? item.choices[0].artists : item.artist ? [item.artist] : [];
}

/** "YouTube Music and MusicBrainz", "the title". */
export function fromText(from: string[]): string {
  const f = from.filter((x) => x !== "now");
  if (f.length <= 1) return f[0] ?? "";
  return `${f.slice(0, -1).join(", ")} and ${f[f.length - 1]}`;
}

/** Artists as the app shows them. */
export function artistsText(a: string[]): string {
  return a.join(", ");
}

/** How often the list is refreshed while the app is open. */
const EVERY_MS = 30_000;

export class Credits {
  pending = $state<CreditItem[]>([]);
  changed = $state<CreditItem[]>([]);
  /** Song ids waiting for the user, for the marks in Songs. */
  marked = $derived(new Set(this.pending.map((p) => p.track_id)));
  private timer: ReturnType<typeof setInterval> | null = null;

  constructor(private library: Library) {}

  start() {
    void this.load();
    this.timer = setInterval(() => void this.load(), EVERY_MS);
  }

  stop() {
    if (this.timer) clearInterval(this.timer);
    this.timer = null;
  }

  async load() {
    try {
      const r = await get<{ pending: CreditItem[]; changed: CreditItem[] }>("/api/credits");
      this.pending = r.pending;
      this.changed = r.changed;
    } catch {
      /* the backend says why elsewhere; the list stays as it was */
    }
  }

  private async act(fn: () => Promise<unknown>) {
    try {
      await fn();
      this.library.changed();
    } catch (e) {
      this.library.say(e);
    }
    await this.load();
  }

  apply(id: number, choice: number) {
    return this.act(() => post(`/api/credits/${id}/apply`, { choice }));
  }

  /** Applies the found credits of the songs the user has in front of them. */
  applyFound(ids: number[]) {
    return this.act(() => post("/api/credits/apply", { track_ids: ids }));
  }

  dismiss(id: number) {
    return this.act(() => post(`/api/credits/${id}/dismiss`));
  }

  undo(id: number) {
    return this.act(() => post(`/api/credits/${id}/undo`));
  }
}
