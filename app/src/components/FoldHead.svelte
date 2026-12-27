<script lang="ts">
  // The title that folds a section away: a chevron beside it, pointing down
  // when open and right when closed.
  import Icon from "./Icon.svelte";

  let {
    title,
    count = null,
    open,
    onToggle,
  }: {
    title: string;
    count?: number | null;
    open: boolean;
    onToggle: (open: boolean) => void;
  } = $props();
</script>

<button class="head" aria-expanded={open} title={open ? `Hide ${title.toLowerCase()}` : `Show ${title.toLowerCase()}`} onclick={() => onToggle(!open)}>
  <span class="chev" class:closed={!open}><Icon name="chevron" size="sm" /></span>
  {title}{#if count}<span class="count tabular">{count}</span>{/if}
</button>

<style>
  .head {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
  }
  .chev {
    display: inline-flex;
    transition:
      transform var(--duration-fast) var(--ease),
      width var(--duration-fast) var(--ease),
      margin var(--duration-fast) var(--ease),
      opacity var(--duration-fast) var(--ease);
  }
  .chev.closed {
    transform: rotate(-90deg);
  }
  /* An open section's arrow shows with the pointer or the keyboard on it; a
     folded one keeps it, so it's clear it opens. Hidden, it takes no room:
     the title sits flush and moves over as the arrow comes in. */
  @media (hover: hover) {
    .chev:not(.closed) {
      width: 0;
      margin-right: calc(-1 * var(--space-2));
      overflow: hidden;
      opacity: 0;
    }
    :global(section:hover) .chev,
    .head:focus-visible .chev {
      width: var(--icon-sm);
      margin-right: 0;
      opacity: 1;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .chev {
      transition: none;
    }
  }
  .count {
    margin-left: var(--space-3);
    color: var(--color-text-secondary);
    font-weight: var(--font-weight-medium);
    font-size: var(--font-size-sm);
  }
</style>
