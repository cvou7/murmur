// Picking several songs in a list: a click picks one, Ctrl+click
// adds or drops one, Shift+click picks the range from the last click, Ctrl+A
// picks everything shown and Escape lets go. Holding Shift and dragging over
// rows picks the rows swept over. A right-click or a drag acts on
// the whole selection when it starts on a picked row. Only one list has a
// selection at a time: picking in another lets go of the first.

import { SvelteSet } from "svelte/reactivity";

type Mods = Pick<MouseEvent, "ctrlKey" | "metaKey" | "shiftKey">;

/** The list that holds the selection now, if any. */
let holder: Selection<unknown> | null = null;

export class Selection<K> {
  #keys = new SvelteSet<K>();
  #anchor: K | null = null;
  /** The row the keyboard is on: where the next arrow press starts. */
  #cursor: K | null = null;
  /** A Shift-sweep just ended: the click that follows it is not a click. */
  #swept = false;

  get size(): number {
    return this.#keys.size;
  }

  has(k: K): boolean {
    return this.#keys.has(k);
  }

  /** Whether this list holds the selection (for Ctrl+A when several lists share a page). */
  get active(): boolean {
    return holder === (this as Selection<unknown>);
  }

  #take() {
    if (holder && holder !== (this as Selection<unknown>)) holder.clear();
    holder = this as Selection<unknown>;
  }

  /** A click on a row: picks it alone, or with Ctrl toggles it, or with
   * Shift picks the range from the last click, in the order shown. */
  click(e: Mods, k: K, order: readonly K[]) {
    if (this.#swept) {
      this.#swept = false;
      return;
    }
    this.#take();
    this.#cursor = k;
    if (e.shiftKey && this.#anchor != null) {
      const a = order.indexOf(this.#anchor);
      const b = order.indexOf(k);
      if (a >= 0 && b >= 0) {
        if (!(e.ctrlKey || e.metaKey)) this.#keys.clear();
        const [from, to] = a < b ? [a, b] : [b, a];
        for (let i = from; i <= to; i++) this.#keys.add(order[i]);
        return;
      }
    }
    if (e.ctrlKey || e.metaKey) {
      if (this.#keys.has(k)) this.#keys.delete(k);
      else this.#keys.add(k);
    } else {
      this.#keys.clear();
      this.#keys.add(k);
    }
    this.#anchor = k;
  }

  /**
   * What a right-click or drag on a row acts on: the whole selection when the
   * row is in it, otherwise just the row (which becomes the selection), in
   * the order shown.
   */
  target(k: K, order: readonly K[]): K[] {
    if (this.#keys.has(k) && this.#keys.size > 1) return this.inOrder(order);
    this.#take();
    this.#keys.clear();
    this.#keys.add(k);
    this.#anchor = this.#cursor = k;
    return [k];
  }

  /** The picked keys, in the order shown. Keys no longer shown are left out. */
  inOrder(order: readonly K[]): K[] {
    return order.filter((k) => this.#keys.has(k));
  }

  all(order: readonly K[]) {
    this.#take();
    this.#keys.clear();
    for (const k of order) this.#keys.add(k);
  }

  /** Picks the rows from place `a` to place `b` in the order shown, and only those. */
  range(a: number, b: number, order: readonly K[]) {
    this.#take();
    this.#keys.clear();
    const [from, to] = a < b ? [a, b] : [b, a];
    for (let i = Math.max(0, from); i <= Math.min(order.length - 1, to); i++) this.#keys.add(order[i]);
    this.#anchor = order[a] ?? null;
  }

  /**
   * Shift + left mouse held down on a row: dragging over rows picks them,
   * from the row it started on to the one under the pointer. Rows carry
   * their place in the order shown as `data-row`. A press that doesn't move
   * off its row stays an ordinary Shift+click.
   */
  sweep(e: MouseEvent, from: number, order: readonly K[]) {
    if (e.button !== 0 || !e.shiftKey || !onRowItself(e)) return;
    // No song drag and no text selection while sweeping.
    e.preventDefault();
    let moved = false;
    const move = (ev: MouseEvent) => {
      const el = document.elementFromPoint(ev.clientX, ev.clientY)?.closest<HTMLElement>("[data-row]");
      const at = el ? Number(el.dataset.row) : NaN;
      if (Number.isNaN(at) || (!moved && at === from)) return;
      moved = true;
      this.range(from, at, order);
    };
    const up = () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
      if (moved) {
        this.#swept = true;
        // If no click follows (released off the row), forget it.
        setTimeout(() => (this.#swept = false), 0);
      }
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
  }

  /**
   * Up or down one row from where the keyboard is: picks that row alone, or
   * with Shift everything from where the picking started to it. Returns the
   * row's place in the order shown.
   */
  step(by: -1 | 1, extend: boolean, order: readonly K[]): number | null {
    let at = this.#cursor != null && this.#keys.has(this.#cursor) ? order.indexOf(this.#cursor) : -1;
    if (at < 0) {
      // No cursor to go from: the edge of the picked rows on that side.
      const picked = this.inOrder(order);
      const edge = by > 0 ? picked[picked.length - 1] : picked[0];
      if (edge === undefined) return null;
      at = order.indexOf(edge);
    }
    const to = Math.min(order.length - 1, Math.max(0, at + by));
    const anchor = extend && this.#anchor != null && order.indexOf(this.#anchor) >= 0 ? this.#anchor : null;
    if (anchor != null) this.range(order.indexOf(anchor), to, order);
    else {
      this.#take();
      this.#keys.clear();
      this.#keys.add(order[to]);
      this.#anchor = order[to];
    }
    this.#cursor = order[to];
    return to;
  }

  /** The one row the keyboard is on, if it's picked. */
  current(order: readonly K[]): number | null {
    const at = this.#cursor != null && this.#keys.has(this.#cursor) ? order.indexOf(this.#cursor) : -1;
    return at < 0 ? null : at;
  }

  clear() {
    this.#keys.clear();
    this.#anchor = null;
    this.#cursor = null;
    if (holder === (this as Selection<unknown>)) holder = null;
  }

  /** Drops keys that are gone from the list (after a reload or a removal). */
  keep(order: readonly K[]) {
    if (!this.#keys.size) return;
    const shown = new Set(order);
    for (const k of [...this.#keys]) if (!shown.has(k)) this.#keys.delete(k);
  }
}

/** Whether a key press is going into a text box. */
export function typing(e: Event): boolean {
  const t = e.target as HTMLElement | null;
  return !!t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.isContentEditable);
}

/** Whether a click landed on the row itself rather than a button or link in it. */
export function onRowItself(e: Event): boolean {
  const t = e.target as Element | null;
  return !t?.closest("button, a, input, textarea, [role='button']");
}

/**
 * Keys for a list: Escape, Ctrl+A, Delete, and once a row is picked, up and
 * down (Shift extends) and Enter to play, as a double-click does. `order` is the list as shown. A list that
 * shares its page with others (artist pages) takes Ctrl+A only once it holds
 * the selection.
 */
export function selectionKeys<K>(
  e: KeyboardEvent,
  sel: Selection<K>,
  order: readonly K[],
  shared = false,
  /** Delete acts on the picked rows (only lists that can remove songs pass this). */
  onDelete?: (picked: K[]) => void,
) {
  if (e.defaultPrevented || typing(e)) return;
  // A menu or dialog that's open has these keys.
  if ((e.target as Element | null)?.closest?.("[role='menu'], [role='dialog'], [role='slider']")) return;
  const plain = !e.ctrlKey && !e.metaKey && !e.altKey;
  if ((e.key === "ArrowUp" || e.key === "ArrowDown") && plain && sel.size) {
    const to = sel.step(e.key === "ArrowUp" ? -1 : 1, e.shiftKey, order);
    if (to == null) return;
    e.preventDefault();
    reveal(to);
    return;
  }
  if (e.key === "Enter" && plain && !e.shiftKey && sel.size && onRowItself(e)) {
    const at = sel.current(order);
    const row = at == null ? null : document.querySelector(`[data-row="${at}"].selected`);
    // Scrolled away from in a long list: go back to it first.
    if (!row) return at == null ? undefined : reveal(at);
    e.preventDefault();
    row.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
    return;
  }
  if (e.key === "Delete" && onDelete && sel.size && !e.ctrlKey && !e.metaKey && !e.altKey) {
    const picked = sel.inOrder(order);
    if (!picked.length) return;
    e.preventDefault();
    onDelete(picked);
  } else if (e.key === "Escape" && sel.size) {
    sel.clear();
  } else if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "a") {
    if (shared && !sel.active) return;
    if (!order.length) return;
    e.preventDefault();
    sel.all(order);
  }
}

/** Scrolls the picked row at this place into view, once it's marked. */
function reveal(at: number) {
  queueMicrotask(() => {
    const row = document.querySelector(`[data-row="${at}"].selected`);
    if (row) return row.scrollIntoView?.({ block: "nearest" });
    // A long list only draws the rows in view: scroll by the distance.
    const near = document.querySelector<HTMLElement>("[data-row]");
    if (!near) return;
    let box = near.parentElement;
    while (box && box.scrollHeight <= box.clientHeight) box = box.parentElement;
    if (!box) return;
    // To the middle: the first row drawn is some way above the view.
    const there = near.getBoundingClientRect().top + (at - Number(near.dataset.row)) * near.offsetHeight;
    box.scrollBy?.({ top: there - box.getBoundingClientRect().top - box.clientHeight / 2 });
  });
}

/** "3 songs" for a menu's title, or null for one. */
export function selectionTitle(n: number, what = "song"): string | null {
  return n > 1 ? `${n} ${what}s selected` : null;
}
