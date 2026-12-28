// Long song lists keep only the rows near the view in the page; the room the
// others would take is padding above and below them. Thousands of rows all in
// the page took seconds to draw and froze it on the way out. Short lists are
// drawn whole.
import { tick } from "svelte";
import { rowHeight, rows } from "./reorder.svelte";
import { visibleRange } from "./virtual";

/** Lists up to this long are drawn whole. */
export const WINDOW_FROM = 200;
/** Rows kept drawn above and below the view. */
const OVERSCAN = 25;

export interface Windowed {
  /** The rows to draw: from `start` up to, not including, `end`. */
  readonly start: number;
  readonly end: number;
  /** Put on the list element: the room of the rows left out. */
  readonly style: string;
  /** Keeps every row drawn so far until `release`: a row being dragged must
   *  stay in the page, or its drag never ends. */
  hold(): void;
  release(): void;
  /** Scrolls so that row `i` is drawn and in view. */
  show(i: number): Promise<void>;
}

/**
 * The part of a list of `total()` rows to draw, following the scroll of the
 * `[data-scroll]` element around `list()`. Call from a component's script.
 */
export function windowed(total: () => number, list: () => HTMLElement | undefined): Windowed {
  let seen = $state({ start: 0, end: WINDOW_FROM });
  let height = $state(52);
  let held = false;

  const scroller = () => list()?.closest<HTMLElement>("[data-scroll]") ?? null;
  /** How far the list's first row is below the top of the scroller. */
  const offset = (el: HTMLElement, box: HTMLElement) => el.getBoundingClientRect().top - box.getBoundingClientRect().top;

  function measure() {
    const el = list();
    const box = scroller();
    const count = total();
    if (!el || !box || count <= WINDOW_FROM || box.clientHeight === 0) return;
    height = rowHeight();
    const next = visibleRange(Math.max(0, -offset(el, box)), box.clientHeight, height, count, OVERSCAN);
    // Past the end (the list just got shorter): the last screenful.
    next.start = Math.min(next.start, Math.max(0, next.end - 1));
    if (held) {
      next.start = Math.min(next.start, seen.start);
      next.end = Math.max(next.end, seen.end);
    }
    if (next.start !== seen.start || next.end !== seen.end) seen = next;
  }

  $effect(() => {
    total();
    void rows.sized;
    const box = scroller();
    if (!box) return;
    box.addEventListener("scroll", measure, { passive: true });
    const sized = typeof ResizeObserver === "function" ? new ResizeObserver(measure) : null;
    sized?.observe(box);
    void tick().then(measure);
    return () => {
      box.removeEventListener("scroll", measure);
      sized?.disconnect();
    };
  });

  const range = $derived.by(() => {
    const count = total();
    if (count <= WINDOW_FROM) return { start: 0, end: count };
    const end = Math.min(seen.end, count);
    return { start: Math.min(seen.start, Math.max(0, end - 1)), end };
  });

  return {
    get start() {
      return range.start;
    },
    get end() {
      return range.end;
    },
    get style() {
      const count = total();
      if (count <= WINDOW_FROM) return "";
      return `padding-top: ${range.start * height}px; padding-bottom: ${(count - range.end) * height}px`;
    },
    hold() {
      held = true;
    },
    release() {
      held = false;
      measure();
    },
    async show(i) {
      const el = list();
      const box = scroller();
      if (!el || !box || total() <= WINDOW_FROM) return;
      height = rowHeight();
      box.scrollTop += offset(el, box) + i * height - (box.clientHeight - height) / 2;
      measure();
      await tick();
    },
  };
}
