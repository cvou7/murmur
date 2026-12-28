// Dragging pieces while the layout is edited, and floating panels at any
// time. Pointer events, not the browser's own drag and drop: a
// press that doesn't move is a click, which hides or shows the piece.

import { tick } from "svelte";
import type { Action } from "svelte/action";
import type { LayoutStore } from "./layout.svelte";
import {
  areaOf,
  dock,
  fitBox,
  FLOATS,
  isCard,
  isOut,
  movePiece,
  nudge,
  nudgePanel,
  popOut,
  setFloat,
  type Box,
  type FloatId,
  type Layout,
  type PieceId,
  type Side,
  type ZoneId,
} from "./layout";

/** How far the pointer moves before a press is a drag. */
const SLOP = 4;
/** Let go farther than this from every place it can go, a piece stays where it was. */
const REACH = 90;
/** Thickness of the line that marks a gap. */
const LINE = 2;
/** The size a panel floats at first, and the smallest it can be. */
const FLOAT_H = 520;
/** How wide a column of Now Playing's parts is until it's dragged. */
export const OWN_WIDTH = 300;
export const FLOAT_MIN = { w: 220, h: 180 };

export interface PieceArgs {
  store: LayoutStore;
  id: PieceId;
  name: string;
  zone: ZoneId;
}

interface Drop {
  rect: DOMRect;
  apply: (l: Layout) => Layout;
}

const boxes = (selector: string) =>
  [...document.querySelectorAll<HTMLElement>(selector)].map((el) => ({ el, r: el.getBoundingClientRect() }));

const away = (r: DOMRect, x: number, y: number) =>
  Math.hypot(Math.max(r.left - x, 0, x - r.right), Math.max(r.top - y, 0, y - r.bottom));

/** The gap in the nearest list of the piece's area. */
function listDrop(id: PieceId, zone: ZoneId, x: number, y: number): Drop | null {
  const near = areaOf(zone)
    .flatMap((z) => boxes(`[data-zone="${z}"]`).map((b) => ({ ...b, z })))
    .sort((a, b) => away(a.r, x, y) - away(b.r, x, y))[0];
  if (!near || away(near.r, x, y) > REACH) return null;
  const across = near.el.dataset.dir === "x";
  const items = [...near.el.querySelectorAll<HTMLElement>("[data-piece]")]
    .filter((el) => el.dataset.piece !== id)
    .map((el) => ({ id: el.dataset.piece as PieceId, r: el.getBoundingClientRect() }));
  // Lists that run across can wrap: the row under the pointer counts.
  const at = items.findIndex(({ r }) =>
    across ? y < r.top || (y <= r.bottom && x < r.left + r.width / 2) : y < r.top + r.height / 2,
  );
  const next = at < 0 ? null : items[at];
  const last = items[items.length - 1];
  const edge = next?.r ?? last?.r ?? near.r;
  const rect = across
    ? new DOMRect((next || !last ? edge.left : edge.right) - LINE / 2, edge.top, LINE, edge.height || near.r.height)
    : new DOMRect(edge.left, (next || !last ? edge.top : edge.bottom) - LINE / 2, edge.width, LINE);
  return { rect, apply: (l) => movePiece(l, id, near.z, next?.id ?? null) };
}

/** Between two rows of the window. */
function rowDrop(id: PieceId, y: number): Drop | null {
  const rows = boxes("[data-row]")
    .filter((b) => b.el.dataset.row !== id)
    .sort((a, b) => a.r.top - b.r.top);
  if (!rows.length) return null;
  const next = rows.find(({ r }) => y < r.top + r.height / 2) ?? null;
  const edge = next?.r ?? rows[rows.length - 1].r;
  return {
    rect: new DOMRect(edge.left, (next ? edge.top : edge.bottom) - LINE / 2, edge.width, LINE),
    apply: (l) => movePiece(l, id, "rows", (next?.el.dataset.row as PieceId) ?? null),
  };
}

const win = () => ({ w: window.innerWidth, h: window.innerHeight });

/** Beside, above or below another panel, whichever edge is nearest, or
 *  floating when held over the middle of the page. */
function panelDrop(id: FloatId, x: number, y: number, grab: { x: number; y: number }, w: number): Drop | null {
  const over = boxes("[data-column]")
    .filter((b) => b.el.dataset.column !== id && b.r.width > 0 && !FLOATS.some((f) => f === b.el.dataset.column && b.el.classList.contains("float")))
    .sort((a, b) => away(a.r, x, y) - away(b.r, x, y))[0];
  if (!over) return null;
  const { r } = over;
  const beside = over.el.dataset.column as PieceId;
  const [across, down] = [(x - r.left) / r.width, (y - r.top) / r.height];
  const page = beside === "panel.page";
  if (page && [across, down].every((at) => at > 0.3 && at < 0.7)) {
    const box = fitBox({ x: x - grab.x, y: y - grab.y, w, h: FLOAT_H }, win(), FLOAT_MIN);
    return { rect: new DOMRect(box.x, box.y, box.w, box.h), apply: (l) => setFloat(isCard(id) && !isOut(l, id) ? popOut(l, id) : l, id, box) };
  }
  const edges: [Side, number][] = [
    ["left", across],
    ["right", 1 - across],
    ["above", down],
    ["below", 1 - down],
  ];
  const side = edges.reduce((a, b) => (b[1] < a[1] ? b : a))[0];
  const strip = Math.min(w, r.width * (page ? 0.3 : 0.5));
  const part = r.height * (page ? 0.3 : 0.5);
  const rect = {
    left: () => new DOMRect(r.left, r.top, strip, r.height),
    right: () => new DOMRect(r.right - strip, r.top, strip, r.height),
    above: () => new DOMRect(r.left, r.top, r.width, part),
    below: () => new DOMRect(r.left, r.bottom - part, r.width, part),
  }[side]();
  return { rect, apply: (l) => dock(l, id, beside, side) };
}

const inside = (selector: string, x: number, y: number) => boxes(selector).some(({ r }) => r.width > 0 && away(r, x, y) === 0);

/** Makes an element the handle of a piece: drag to move it, click (or
 *  Enter) to hide or show it, arrow keys to move it a step. */
export const piece: Action<HTMLElement, PieceArgs> = (node, args) => {
  let a = args;
  let from: { x: number; y: number; pointer: number } | null = null;
  let drop: Drop | null = null;

  function target(e: PointerEvent): Drop | null {
    if (a.zone === "rows") return rowDrop(a.id, e.clientY);
    // A part of Now Playing goes in its list, or anywhere a panel can.
    const card = isCard(a.id);
    if (card && inside('[data-zone="cards"]', e.clientX, e.clientY)) return listDrop(a.id, "cards", e.clientX, e.clientY);
    if (a.zone !== "columns" && !card) return listDrop(a.id, a.zone, e.clientX, e.clientY);
    const panel = document.querySelector(`[data-column="${a.id}"]`)?.getBoundingClientRect();
    const grab = panel && from ? { x: from.x - panel.left, y: from.y - panel.top } : { x: 0, y: 0 };
    return panelDrop(a.id as FloatId, e.clientX, e.clientY, grab, panel?.width ?? OWN_WIDTH);
  }

  function down(e: PointerEvent) {
    if (e.button !== 0) return;
    from = { x: e.clientX, y: e.clientY, pointer: e.pointerId };
    node.setPointerCapture?.(e.pointerId);
  }
  function move(e: PointerEvent) {
    if (!from || e.pointerId !== from.pointer) return;
    if (!a.store.drag && Math.hypot(e.clientX - from.x, e.clientY - from.y) < SLOP) return;
    drop = target(e);
    a.store.drag = { id: a.id, name: a.name, x: e.clientX, y: e.clientY, target: drop?.rect ?? null, panel: drop != null && Math.min(drop.rect.width, drop.rect.height) > LINE };
  }
  function up(e: PointerEvent) {
    if (!from || e.pointerId !== from.pointer) return;
    const [dragged, to] = [a.store.drag != null, drop];
    cancel();
    if (!dragged) a.store.toggle(a.id, a.name);
    else if (to) a.store.set(to.apply(a.store.current), `Moved ${a.name}`);
  }
  function cancel() {
    from = null;
    drop = null;
    a.store.drag = null;
  }
  function key(e: KeyboardEvent) {
    // Alt+Left and Alt+Right are the window's Back and Forward.
    if (e.altKey) return;
    if (a.zone === "columns" && e.key.startsWith("Arrow")) return panelKey(e);
    const across = node.closest<HTMLElement>("[data-dir]")?.dataset.dir === "x";
    const by = e.key === (across ? "ArrowLeft" : "ArrowUp") ? -1 : e.key === (across ? "ArrowRight" : "ArrowDown") ? 1 : 0;
    if (e.key !== "Enter" && e.key !== " " && !e.key.startsWith("Arrow")) return;
    // Space and the arrows are the player's anywhere else.
    e.preventDefault();
    e.stopPropagation();
    if (!by) {
      if (!e.key.startsWith("Arrow")) a.store.toggle(a.id, a.name);
      return;
    }
    step((l) => nudge(l, a.id, a.zone, by as 1 | -1, (p) => document.querySelector(`[data-piece="${p}"], [data-row="${p}"]`) != null));
  }
  function step(move: (l: Layout) => Layout) {
    a.store.set(move(a.store.current), `Moved ${a.name}`);
    void tick().then(() => document.querySelector<HTMLElement>(`[data-handle="${a.id}"]`)?.focus());
  }
  const SIDES: Record<string, Side> = { ArrowLeft: "left", ArrowRight: "right", ArrowUp: "above", ArrowDown: "below" };
  function panelKey(e: KeyboardEvent) {
    e.preventDefault();
    e.stopPropagation();
    step((l) => {
      // A floating panel docks first, where it came from.
      const docked = setFloat(l, a.id as FloatId, null);
      const drawn = (p: string) => document.querySelector(`[data-column="${p}"]`) != null && !FLOATS.some((f) => f === p && docked.floats[f]);
      return nudgePanel(docked, a.id, SIDES[e.key], drawn);
    });
  }
  /** Escape lets go of the piece without moving it, and stays in edit mode. */
  function escape(e: KeyboardEvent) {
    if (e.key !== "Escape" || !a.store.drag) return;
    e.stopImmediatePropagation();
    cancel();
  }

  node.addEventListener("pointerdown", down);
  node.addEventListener("pointermove", move);
  node.addEventListener("pointerup", up);
  node.addEventListener("pointercancel", cancel);
  node.addEventListener("keydown", key);
  window.addEventListener("keydown", escape, true);
  return {
    update: (next) => (a = next),
    destroy: () => {
      if (from) cancel();
      node.removeEventListener("pointerdown", down);
      node.removeEventListener("pointermove", move);
      node.removeEventListener("pointerup", up);
      node.removeEventListener("pointercancel", cancel);
      node.removeEventListener("keydown", key);
      window.removeEventListener("keydown", escape, true);
    },
  };
};

/** A floating panel moves by its heading and resizes by its corner. */
export const floating: Action<HTMLElement, { store: LayoutStore; id: FloatId }> = (node, args) => {
  let a = args;
  let from: { x: number; y: number; box: Box; size: boolean } | null = null;

  const fit = (b: Box) => fitBox(b, win(), FLOAT_MIN);

  function down(e: PointerEvent) {
    const box = a.store.float(a.id);
    const el = e.target as Element;
    if (!box || e.button !== 0) return;
    const size = el.closest(".float-corner") != null;
    if (!size && (!el.closest("header, .head, .mover") || el.closest("button, input, a, [data-handle]"))) return;
    e.preventDefault();
    from = { x: e.clientX, y: e.clientY, box: fit(box), size };
    node.setPointerCapture?.(e.pointerId);
  }
  function move(e: PointerEvent) {
    if (!from) return;
    if (e.buttons === 0) return end();
    const dx = e.clientX - from.x;
    const dy = e.clientY - from.y;
    const b = from.box;
    a.store.setBox(
      a.id,
      // Resizing stops at the window's edge instead of pushing the panel back.
      from.size
        ? fit({ ...b, w: Math.min(b.w + dx, window.innerWidth - b.x), h: Math.min(b.h + dy, window.innerHeight - b.y) })
        : fit({ ...b, x: b.x + dx, y: b.y + dy }),
    );
  }
  function end() {
    from = null;
  }

  node.addEventListener("pointerdown", down);
  node.addEventListener("pointermove", move);
  node.addEventListener("pointerup", end);
  node.addEventListener("pointercancel", end);
  return {
    update: (next) => (a = next),
    destroy: () => {
      node.removeEventListener("pointerdown", down);
      node.removeEventListener("pointermove", move);
      node.removeEventListener("pointerup", end);
      node.removeEventListener("pointercancel", end);
    },
  };
};
