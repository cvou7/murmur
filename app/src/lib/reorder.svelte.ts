// Dragging whole rows to reorder a list: one implementation for playlists
// and the queue. It tracks which rows are being moved and which gap they
// would drop into (0..count), scrolls the list when the pointer nears an
// edge, and hands back the move when the rows are dropped. What the move
// does (save a playlist, reorder the queue) stays with the list.

/** Where the list is on screen; read fresh at each drag event. */
export interface ReorderGeometry {
  /** The scrolling element, which is nudged when the pointer nears its edge. */
  scroller: HTMLElement;
  /** Client Y of the list's first row's top edge (scrolled out of view or not). */
  top: number;
  /** How many rows the whole list has. */
  count: number;
  /** Height of anything pinned over the top of the scroller (play row, column heads). */
  inset?: number;
}

/** Goes up by one when the size of lists changes (Edit layout), so a list that
 *  draws only the rows in view measures them again. */
export const rows = $state({ sized: 0 });

export function rowHeight(): number {
  return (
    parseFloat(
      getComputedStyle(document.documentElement).getPropertyValue(
        "--row-height",
      ),
    ) || 52
  );
}

export class RowReorder<Id> {
  /** The rows being moved (a selection moves together). */
  ids = $state<Id[]>([]);
  /** The gap they would drop into, or null. */
  slot = $state<number | null>(null);
  #geometry: () => ReorderGeometry | null;

  constructor(geometry: () => ReorderGeometry | null) {
    this.#geometry = geometry;
  }

  /** Rows from somewhere else are held over the list: it scrolls for them too. */
  #guest = false;

  get active(): boolean {
    return this.ids.length > 0;
  }

  has(id: Id): boolean {
    return this.ids.includes(id);
  }

  /** A drag of these rows began. */
  start(ids: Id[]) {
    this.ids = ids;
  }

  /** The last drag event the pointer was seen on, so it is only counted once. */
  #seen: DragEvent | null = null;
  #y = 0;
  #raf = 0;
  #last = 0;

  /** The pointer is dragging near the list: scroll it, smoothly, faster the
   *  closer to the edge (even over what is pinned above the rows), so a song
   *  can be dragged a long way. The scroll runs on animation frames, not on
   *  the drag events, which come too unevenly to scroll by. */
  edge(e: DragEvent) {
    if (!(this.active || this.#guest) || this.#seen === e) return;
    this.#seen = e;
    this.#y = e.clientY;
    if (!this.#raf) {
      this.#last = performance.now();
      this.#raf = requestAnimationFrame(this.#tick);
    }
  }

  #tick = (now: number) => {
    this.#raf = 0;
    const g = this.active || this.#guest ? this.#geometry() : null;
    if (!g) return;
    const dt = Math.min(50, now - this.#last) / 1000;
    this.#last = now;
    const h = rowHeight();
    const zone = h * 2;
    const box = g.scroller.getBoundingClientRect();
    const top = box.top + (g.inset ?? 0) + zone;
    const bottom = box.bottom - zone;
    let speed = 0;
    if (this.#y < top) speed = -(Math.min(1, (top - this.#y) / zone) ** 1.5);
    else if (this.#y > bottom)
      speed = Math.min(1, (this.#y - bottom) / zone) ** 1.5;
    if (speed !== 0) {
      g.scroller.scrollTop += speed * 1000 * dt;
      // The rows moved under a still pointer: so does the gap they would drop into.
      if (this.slot != null)
        this.slot = Math.max(
          0,
          Math.min(g.count, Math.round((this.#y - g.top) / h)),
        );
    }
    this.#raf = requestAnimationFrame(this.#tick);
  };

  #slotAt(clientY: number, e?: DragEvent): number | null {
    const g = this.#geometry();
    if (!g) return null;
    const h = rowHeight();
    if (e) this.edge(e);
    return Math.max(0, Math.min(g.count, Math.round((clientY - g.top) / h)));
  }

  /** Pointer over the list: shows where the rows would land. */
  over(e: DragEvent) {
    if (!this.active) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "move";
    this.slot = this.#slotAt(e.clientY, e);
  }

  /** Something from outside is held over the list: shows the gap it would go
   *  into, and scrolls the list near its edges. */
  hover(e: DragEvent) {
    this.#guest = true;
    this.slot = this.#slotAt(e.clientY, e);
  }

  /** The rows were dropped: the rows and the gap, or null if this isn't ours. */
  drop(e: DragEvent): { ids: Id[]; slot: number } | null {
    if (!this.active) return null;
    e.preventDefault();
    const ids = this.ids;
    const slot = this.slot ?? this.#slotAt(e.clientY);
    this.end();
    return slot == null ? null : { ids, slot };
  }

  /** The drag is over, dropped or not. */
  end() {
    cancelAnimationFrame(this.#raf);
    this.#raf = 0;
    this.ids = [];
    this.slot = null;
    this.#guest = false;
  }
}
