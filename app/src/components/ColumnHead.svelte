<script lang="ts">
  // A song list's column header with a drag edge on its left side
  // : drag it to make the column wider or narrower, double-click
  // to go back to the default width. The title column, to the left, takes
  // up the difference, so the edge stays under the pointer. Widths are
  // remembered per kind of list. Arrow keys move the edge too.
  import { onMount, tick, type Snippet } from "svelte";
  import { clampColumn, COLUMN_LABELS, type ColumnId, type ListKind } from "../lib/columns";
  import type { View } from "../lib/view.svelte";
  import { headerSort, type Sort } from "../lib/find";
  import SortLabel from "./SortLabel.svelte";
  import { COLUMN_SORT } from "../lib/columns";

  let {
    view,
    kind,
    id,
    align = "left",
    sort = null,
    onSort,
    children,
  }: {
    view: View;
    kind: ListKind;
    id: ColumnId;
    align?: "left" | "right" | "center";
    /** The list's sort and how to change it: the heading then sorts by a click. */
    sort?: Sort | null;
    onSort?: (s: Sort | null) => void;
    children: Snippet;
  } = $props();
  const sortKey = $derived(COLUMN_SORT[id] ?? null);
  const sorted = $derived(sortKey != null && sort?.key === sortKey);

  let cell: HTMLElement | undefined = $state();
  let drag = $state<{ x: number; from: number } | null>(null);
  const STEP = 8;
  /** Title and Artist keep at least this much room (same as --title-min). */
  const TITLE_MIN = 160;

  /** The column's width, told to screen readers on the edge that resizes it. */
  let width = $state(0);
  const measure = () => (width = Math.round(cell?.getBoundingClientRect().width ?? 0));
  onMount(() => void measure());

  function down(e: PointerEvent) {
    if (e.button !== 0 || !cell) return;
    e.preventDefault();
    e.stopPropagation();
    drag = { x: e.clientX, from: cell.getBoundingClientRect().width };
    (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
  }

  function move(e: PointerEvent) {
    if (!drag) return;
    // The edge is on the left: moving it left makes the column wider, but
    // never so wide that Title and Artist (the third cell of the row) shrink
    // below their minimum.
    const want = clampColumn(drag.from - (e.clientX - drag.x), sorted ? id : null);
    const title = cell?.parentElement?.children[2] as HTMLElement | undefined;
    const now = cell?.getBoundingClientRect().width ?? want;
    const room = title ? title.getBoundingClientRect().width - TITLE_MIN : Infinity;
    view.setColumnWidth(kind, id, want > now ? clampColumn(Math.min(want, now + Math.max(0, room)), sorted ? id : null) : want);
  }

  function up() {
    drag = null;
  }

  // Dragging the heading sideways moves the whole column;
  // a plain click still sorts. The grid puts each column where its place in
  // the saved order says, so a move only changes that order.
  let move_ = $state<{ x: number; started: boolean } | null>(null);
  let justMoved = false;
  const MOVE_AFTER = 6;

  function startMove(e: PointerEvent) {
    if (e.button !== 0 || (e.target as HTMLElement).closest(".edge")) return;
    move_ = { x: e.clientX, started: false };
  }

  function dragMove(e: PointerEvent) {
    if (!move_) return;
    if (!move_.started) {
      if (Math.abs(e.clientX - move_.x) < MOVE_AFTER) return;
      move_.started = true;
      cell?.setPointerCapture?.(e.pointerId);
    }
    const heads = [...(cell?.parentElement?.querySelectorAll<HTMLElement>(":scope > [data-col]") ?? [])].filter((h) => h !== cell);
    // In the order they're drawn, not the order they're written.
    heads.sort((a, b) => view.rank(kind, a.dataset.col as ColumnId) - view.rank(kind, b.dataset.col as ColumnId));
    // The first heading whose middle is right of the pointer; none: the end.
    let before: ColumnId | null = null;
    for (const h of heads) {
      const r = h.getBoundingClientRect();
      if (e.clientX < r.left + r.width / 2) {
        before = h.dataset.col as ColumnId;
        break;
      }
    }
    if (before !== id) view.moveColumn(kind, id, before);
  }

  function endMove() {
    justMoved = move_?.started ?? false;
    move_ = null;
  }

  function cancelMove() {
    move_ = null;
  }

  /** The click that ends a drag isn't a sort. */
  function swallowClick(e: MouseEvent) {
    if (!justMoved) return;
    justMoved = false;
    e.stopPropagation();
    e.preventDefault();
  }

  function key(e: KeyboardEvent) {
    if (!cell || (e.key !== "ArrowLeft" && e.key !== "ArrowRight")) return;
    e.preventDefault();
    const w = cell.getBoundingClientRect().width;
    const title = cell.parentElement?.children[2] as HTMLElement | undefined;
    const room = title ? title.getBoundingClientRect().width - TITLE_MIN : Infinity;
    const grow = e.key === "ArrowLeft";
    if (grow && room < STEP) return;
    view.setColumnWidth(kind, id, clampColumn(w + (grow ? STEP : -STEP), sorted ? id : null));
    void tick().then(measure);
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<span
  class="head-cell"
  class:right={align === "right"}
  class:center={align === "center"}
  class:moving={move_ != null}
  style:order={view.rank(kind, id)}
  data-col={id}
  title="Drag to move this column"
  bind:this={cell}
  onpointerdown={startMove}
  onpointermove={dragMove}
  onpointerup={endMove}
  onpointercancel={cancelMove}
  onclickcapture={swallowClick}
>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <span
    class="edge"
    class:dragging={drag != null}
    role="separator"
    aria-orientation="vertical"
    aria-label={`Resize ${COLUMN_LABELS[id]}`}
    aria-valuenow={width}
    aria-valuetext={`${width} pixels wide`}
    onfocus={measure}
    title="Drag to resize, double-click to reset"
    tabindex="0"
    onpointerdown={down}
    onpointermove={move}
    onpointerup={up}
    onpointercancel={up}
    ondblclick={() => view.setColumnWidth(kind, id, null)}
    onkeydown={key}
    onclick={(e) => e.stopPropagation()}
  ></span>
  {#if onSort && sortKey}
    <SortLabel {sort} key={sortKey} onSort={(s) => onSort(s)}>{@render children()}</SortLabel>
  {:else}
    {@render children()}
  {/if}
</span>

<style>
  .head-cell {
    position: relative;
    min-width: 0;
    touch-action: none;
  }
  .head-cell.moving {
    cursor: grabbing;
    color: var(--color-text);
  }
  .right {
    text-align: right;
  }
  .center {
    text-align: center;
  }
  /* The grab zone sits in the gap before the column (the rows' gap is
     --space-4), wider than the line so it's easy to catch. */
  .edge {
    position: absolute;
    top: calc(var(--space-2) * -1);
    bottom: calc(var(--space-2) * -1);
    left: calc(var(--space-4) / -2 - var(--space-3));
    width: calc(var(--space-3) * 2);
    cursor: col-resize;
    touch-action: none;
    z-index: 1;
  }
  .edge::after {
    content: "";
    position: absolute;
    top: var(--space-2);
    bottom: var(--space-2);
    left: 50%;
    width: var(--border-width);
    background: var(--color-text-tertiary);
    opacity: 0;
    transition: opacity var(--duration-fast) var(--ease);
  }
  /* Hovering the header row shows every edge faintly, so they're easy to find. */
  :global(:hover) > .head-cell > .edge::after {
    opacity: 0.5;
  }
  .edge:hover::after,
  .edge.dragging::after,
  .edge:focus-visible::after {
    opacity: 1;
    width: calc(var(--border-width) * 2);
    background: var(--color-text-secondary);
  }
  .edge:focus-visible {
    outline: none;
  }
</style>
