// The layout in use, the saved ones, and edit mode. The backend
// keeps them, so they're in Murmur's backups; a copy here lets the window open
// in its layout without waiting for the answer. With the layout module off the
// shell makes a store that stays at the default and reads and writes nothing.

import { getContext, setContext } from "svelte";
import { get, put } from "./api";
import {
  atHome,
  canHide,
  DEFAULT_LAYOUT,
  DEFAULT_SNAPSHOT,
  piecesIn,
  readLayout,
  readLook,
  sameSnapshot,
  setFloat,
  setHidden,
  setTopPages,
  topPages,
  PIECE_NAMES,
  type Box,
  type CardId,
  type FloatId,
  type Layout,
  type PieceId,
  type ReadyLayout,
  type Snapshot,
  type ZoneId,
} from "./layout";
import type { Undo } from "./undo.svelte";
import type { View } from "./view.svelte";

const STORE = "murmur.layout";
const KEY = Symbol("layout");
/** A floating panel being dragged changes many times a second. */
const SEND_AFTER = 300;

export interface SavedLayout extends Snapshot {
  id: number;
  name: string;
}

interface Kept {
  current: Layout;
  saved: SavedLayout[];
}

/** What was kept, however old or odd. */
function readKept(raw: { current?: unknown; saved?: unknown }): Kept {
  const saved = Array.isArray(raw.saved) ? (raw.saved as Partial<SavedLayout>[]) : [];
  return {
    current: readLayout(raw.current),
    saved: saved
      .filter((s) => s && Number.isInteger(s.id) && typeof s.name === "string")
      .map((s) => ({ id: s.id!, name: s.name!, layout: readLayout(s.layout), look: readLook(s.look) })),
  };
}

/** Pieces whose showing the view already keeps: hiding one is the same as
 *  closing it with its own button. */
const BY_VIEW: Partial<Record<PieceId, { shown: (v: View) => boolean; show: (v: View, on: boolean) => void }>> = {
  "panel.library": { shown: (v) => !v.panelHidden, show: (v, on) => v.setPanelHidden(!on) },
  "panel.playing": { shown: (v) => v.nowPlaying, show: (v, on) => v.setNowPlaying(on) },
  "row.wave": { shown: (v) => v.wideWaveform, show: (v, on) => v.setWideWaveform(on) },
  "row.bass": { shown: (v) => v.bassStrip, show: (v, on) => v.setBassStrip(on) },
};
const FIXED: readonly PieceId[] = ["panel.page", "row.body", "row.bar"];

export class LayoutStore {
  current = $state.raw<Layout>(DEFAULT_LAYOUT);
  saved = $state.raw<SavedLayout[]>([]);
  editing = $state(false);
  /** The saved layout whose name is being typed. */
  naming = $state<number | null>(null);
  /** What's being dragged, and where it would go, for the marks on screen. */
  drag = $state.raw<{ id: PieceId; name: string; x: number; y: number; target: DOMRect | null; panel: boolean } | null>(null);
  #view: View | null;
  #undo: Undo | null;
  /** The backend doesn't have the latest yet. */
  #unsent = false;
  #sending = false;
  #timer: ReturnType<typeof setTimeout> | null = null;

  constructor(view: View | null = null, undo: Undo | null = null) {
    this.#view = view;
    this.#undo = undo;
    if (!view) return;
    try {
      const raw = JSON.parse(localStorage.getItem(STORE) ?? "{}") as { current?: unknown; saved?: unknown; unsent?: unknown };
      this.#adopt(readKept(raw));
      this.#unsent = raw.unsent === true;
    } catch {
      /* unreadable: the default layout */
    }
  }

  #adopt(k: Kept) {
    this.current = k.current;
    this.saved = k.saved;
  }

  /** Takes over what the backend keeps. It has none on the first start with
   *  this version, or after restoring an older backup: then it gets the ones
   *  here. So it does when it missed the last change. */
  async load() {
    if (!this.#view) return;
    await this.#read();
    // The old "Top bar" setting carries over, without undoing a split of the user's own.
    const asked = this.#view.takeTopPages();
    const before = this.current;
    if (asked === "all" || (asked === "main" && topPages(before) === "all")) this.current = setTopPages(before, asked);
    if (this.current !== before) this.#save();
  }

  async #read() {
    let kept: { current?: unknown; saved?: unknown } | null | undefined;
    try {
      kept = (await get<{ layout?: typeof kept }>("/api/layout")).layout;
    } catch {
      return; // the copy here goes on; the next change is sent as usual
    }
    if (kept === undefined) return;
    if (this.#unsent) return this.#send();
    if (kept) {
      this.#adopt(readKept(kept));
      this.#cache();
    } else if (this.saved.length || !sameSnapshot({ ...DEFAULT_SNAPSHOT, layout: this.current }, DEFAULT_SNAPSHOT)) {
      this.#save();
    }
  }

  /** The window closes: what waits goes out now. */
  stop() {
    if (this.#timer !== null) void this.#send();
  }

  #save() {
    if (!this.#view) return;
    this.#unsent = true;
    this.#cache();
    if (this.#timer !== null) clearTimeout(this.#timer);
    this.#timer = setTimeout(() => void this.#send(), SEND_AFTER);
  }

  #cache() {
    try {
      localStorage.setItem(STORE, JSON.stringify({ current: this.current, saved: this.saved, unsent: this.#unsent }));
    } catch {
      /* storage full or blocked: the backend has it too */
    }
  }

  /** One at a time, so an older layout never lands after a newer one. What
   *  doesn't arrive goes with the next change, or at the next start. */
  async #send() {
    if (this.#timer !== null) clearTimeout(this.#timer);
    this.#timer = null;
    if (this.#sending) return;
    this.#sending = true;
    try {
      while (this.#unsent) {
        const [current, saved] = [this.current, this.saved];
        await put("/api/layout", { current, saved });
        if (this.current !== current || this.saved !== saved) continue;
        this.#unsent = false;
        this.#cache();
      }
    } catch {
      /* kept here, marked as unsent */
    } finally {
      this.#sending = false;
    }
  }

  /** The pieces a zone draws, in order: those that exist now and aren't
   *  hidden. Edit mode draws hidden ones too, dimmed. */
  show(zone: ZoneId, exists: (id: PieceId) => boolean, always: PieceId | null = null, home: readonly CardId[] = []): PieceId[] {
    return piecesIn(atHome(this.current, home), zone).filter((p) => exists(p) && (this.editing || p === always || !this.current.hidden.includes(p)));
  }

  isHidden(id: PieceId): boolean {
    const own = BY_VIEW[id];
    if (own && this.#view) return !own.shown(this.#view);
    return this.current.hidden.includes(id);
  }

  canHide(id: PieceId): boolean {
    return canHide(id) && !FIXED.includes(id);
  }

  toggle(id: PieceId, name: string) {
    if (!this.canHide(id)) return;
    const hide = !this.isHidden(id);
    this.edit(`${hide ? "Hid" : "Showed"} ${name}`, () => {
      const own = BY_VIEW[id];
      if (own && this.#view) own.show(this.#view, !hide);
      else this.current = setHidden(this.current, id, hide);
    });
  }

  float(id: FloatId): Box | null {
    return this.current.floats[id] ?? null;
  }

  /** A floating panel moved or resized by hand; like a panel's width, not an undo step. */
  setBox(id: FloatId, box: Box) {
    this.current = setFloat(this.current, id, box);
    this.#save();
  }

  /** A column's width or panels' heights dragged by hand; not an undo step either. */
  size(what: "widths" | "heights", to: Partial<Record<PieceId, number>>) {
    this.current = { ...this.current, [what]: { ...this.current[what], ...to } };
    this.#save();
  }

  /** Shows or hides a part of Now Playing that's a panel of its own. Closed by
   *  its X, which nothing in sight brings back, it's a change with Undo. */
  showOwn(id: CardId, on: boolean, undo = false) {
    const change = () => (this.current = setHidden(this.current, id, !on));
    if (undo) return this.edit(`Hid ${PIECE_NAMES[id]}`, change, true);
    change();
    this.#save();
  }

  /** Runs a change that Ctrl+Z takes back. */
  edit(text: string, change: () => void, toast = false) {
    const before = this.snapshot();
    change();
    const after = this.snapshot();
    if (sameSnapshot(before, after)) return;
    this.#save();
    this.#undo?.push(
      text,
      async () => {
        // Widths dragged since then stay, unless this change set them.
        const now = this.snapshot().look;
        this.#restore({
          layout: before.layout,
          look: {
            ...before.look,
            panelWidth: before.look.panelWidth === after.look.panelWidth ? now.panelWidth : before.look.panelWidth,
            rightWidth: before.look.rightWidth === after.look.rightWidth ? now.rightWidth : before.look.rightWidth,
          },
        });
      },
      toast,
    );
  }

  set(next: Layout, text: string) {
    this.edit(text, () => (this.current = next));
  }

  snapshot(): Snapshot {
    return { layout: this.current, look: this.#view ? this.#view.look() : DEFAULT_SNAPSHOT.look };
  }

  #restore(s: Snapshot) {
    this.current = s.layout;
    this.#view?.setLook(s.look);
    this.#save();
  }

  /** Switches to a saved or ready-made layout, or (null) back to the default. */
  use(saved: ReadyLayout | null) {
    this.edit(saved ? `Switched to ${saved.name}` : "Reset the layout", () => this.#restore(saved ?? DEFAULT_SNAPSHOT), true);
  }

  isCurrent(saved: Snapshot | null): boolean {
    return sameSnapshot(this.snapshot(), saved ?? DEFAULT_SNAPSHOT);
  }

  /** Keeps the layout in use under a new name, ready to be typed. */
  keep() {
    const id = Math.max(0, ...this.saved.map((s) => s.id)) + 1;
    const taken = new Set(this.saved.map((s) => s.name));
    let n = this.saved.length + 1;
    while (taken.has(`Layout ${n}`)) n++;
    this.saved = [...this.saved, { id, name: `Layout ${n}`, ...this.snapshot() }];
    this.naming = id;
    this.#save();
  }

  rename(id: number, name: string) {
    this.naming = null;
    const to = name.trim();
    if (!to) return;
    this.saved = this.saved.map((s) => (s.id === id ? { ...s, name: to } : s));
    this.#save();
  }

  /** A change to the list of saved layouts, with Undo. */
  #editSaved(text: string, next: SavedLayout[]) {
    const before = this.saved;
    this.saved = next;
    this.#save();
    this.#undo?.push(text, async () => {
      this.saved = before;
      this.#save();
    });
  }

  replace(id: number) {
    const s = this.saved.find((x) => x.id === id);
    if (!s) return;
    this.#editSaved(
      `Changed ${s.name}`,
      this.saved.map((x) => (x.id === id ? { ...x, ...this.snapshot() } : x)),
    );
  }

  remove(id: number) {
    const s = this.saved.find((x) => x.id === id);
    if (s) this.#editSaved(`Deleted ${s.name}`, this.saved.filter((x) => x.id !== id));
  }

  start() {
    const v = this.#view;
    if (!v) return;
    v.setFullScreen(false);
    v.setMiniFull(false);
    v.setLibraryExpanded(false);
    v.advancedOpen = false;
    if (v.queueOpen) v.toggleQueue();
    this.editing = true;
  }

  done() {
    this.editing = false;
    this.naming = null;
    this.drag = null;
  }
}

export function provideLayout(l: LayoutStore) {
  setContext(KEY, l);
}

let plain: LayoutStore | null = null;
/** The shell's layout; a part drawn on its own gets the default one. */
export function useLayout(): LayoutStore {
  return getContext<LayoutStore | undefined>(KEY) ?? (plain ??= new LayoutStore());
}
