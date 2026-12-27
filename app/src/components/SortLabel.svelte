<script lang="ts">
  // A column heading that sorts its list when clicked: the first
  // click sorts the way people expect, the next flips it. A small arrow shows
  // which heading the list is sorted by.
  import type { Snippet } from "svelte";
  import { headerSort, isReversed, SORT_LABELS, type Sort, type SortKey } from "../lib/find";
  import Icon from "./Icon.svelte";

  let {
    sort,
    key,
    onSort,
    children,
  }: {
    sort: Sort | null;
    key: SortKey;
    onSort: (s: Sort | null) => void;
    children: Snippet;
  } = $props();
  const active = $derived(sort?.key === key);
</script>

<button
  class="label"
  class:active
  title={key === "own" ? "Custom order, click again to reverse" : `Sort by ${SORT_LABELS[key].toLowerCase()}`}
  onclick={(e) => {
    e.stopPropagation();
    onSort(headerSort(sort, key));
  }}
>
  <span class="text">{@render children()}</span>
  {#if active && sort}<span class="arrow"><Icon name={isReversed(sort) ? "down" : "up"} size="sm" /></span>{/if}
</button>

<style>
  .label {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    max-width: 100%;
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
    cursor: pointer;
    white-space: nowrap;
    min-width: 0;
  }
  /* A narrow column cuts the words short; the arrow always stays. */
  .text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .arrow {
    flex: none;
    display: inline-flex;
  }
  .label:hover,
  .active {
    color: var(--color-text);
  }
</style>
