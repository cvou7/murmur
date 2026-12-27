<script lang="ts">
  // Sort and Columns for a song list, next to the search: two
  // small icon buttons that open Murmur's own menus. Sort picks what the list
  // is ordered by (every sort lives here, none in the column headers) and
  // has a small arrow button beside it that reverses it; Columns turns the list's columns on and off, staying open
  // so several can change at once.
  import { flipSort, isReversed, sortKeys, SORT_LABELS, startSort, type Sort } from "../lib/find";
  import { columnChoices, COLUMN_LABELS, type ColumnId, type ListKind } from "../lib/columns";
  import Icon from "./Icon.svelte";
  import RowMenu, { divider, type MenuEntry } from "./RowMenu.svelte";

  let {
    kind,
    sort,
    onSort,
    ownLabel,
    have,
    hidden,
    onColumn,
    noRoom = [],
  }: {
    kind: ListKind;
    sort: Sort | null;
    onSort: (s: Sort | null) => void;
    /** What the list's own order is called: "Playlist order", "Library order". */
    ownLabel: string;
    have: { plays: boolean; ratings: boolean };
    hidden: readonly ColumnId[];
    onColumn: (id: ColumnId, shown: boolean) => void;
    /** Turned on, but the list is too narrow to show them right now. */
    noRoom?: readonly ColumnId[];
  } = $props();

  type Open = { which: "sort" | "columns"; x: number; y: number } | null;
  let open = $state<Open>(null);

  const sortItems = $derived<MenuEntry[]>([
    { label: ownLabel, checked: sort == null || sort.key === "own", run: () => onSort(null) },
    divider,
    ...sortKeys(have).map((k) => ({
      label: SORT_LABELS[k],
      checked: sort?.key === k,
      run: () => onSort(startSort(k)),
    })),
  ]);

  const columnItems = $derived<MenuEntry[]>(
    columnChoices(kind, have).map((c) => ({
      label: noRoom.includes(c) ? `${COLUMN_LABELS[c]} (no room)` : COLUMN_LABELS[c],
      icon: "columns" as const,
      on: !hidden.includes(c),
      stay: true,
      run: () => onColumn(c, hidden.includes(c)),
    })),
  );

  function show(e: MouseEvent, which: "sort" | "columns") {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    open = { which, x: r.left, y: r.bottom + 4 };
  }

  const rev = $derived(sort ? isReversed(sort) : false);
  const sortName = $derived(sort ? (sort.key === "own" ? ownLabel : SORT_LABELS[sort.key]) : null);
  const sortTip = $derived(sortName ? `Sorted by ${sortName.toLowerCase()}` : "Sort");
</script>

<span class="tools">
  <button class="tool" class:on={sort != null && sort.key !== "own"} title={sortTip} aria-label={sortTip} aria-haspopup="menu" onclick={(e) => show(e, "sort")}>
    <Icon name="sort" size="sm" />
    {#if sort && sort.key !== "own"}<span class="what">{SORT_LABELS[sort.key]}</span>{/if}
  </button>
  <button class="tool flip" title={rev ? "Reversed order" : "Reverse order"} aria-label="Reverse order" aria-pressed={rev} onclick={() => onSort(flipSort(sort))}>
    <Icon name={rev ? "down" : "up"} size="sm" />
  </button>
  <button class="tool" title="Columns" aria-label="Columns" aria-haspopup="menu" onclick={(e) => show(e, "columns")}>
    <Icon name="columns" size="sm" />
  </button>
</span>

{#if open}
  <RowMenu x={open.x} y={open.y} items={open.which === "sort" ? sortItems : columnItems} onClose={() => (open = null)} />
{/if}

<style>
  .tools {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
  }
  .tool {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    height: var(--control-size);
    min-width: var(--control-size);
    padding: 0 var(--space-3);
    justify-content: center;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .flip {
    padding: 0;
    color: var(--color-text);
  }
  .tool:hover,
  .tool.on {
    color: var(--color-text);
  }
  .tool:hover {
    background: var(--color-surface-hover);
  }
</style>
