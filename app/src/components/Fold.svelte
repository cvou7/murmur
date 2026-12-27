<script lang="ts">
  // A section heading that folds its content away: a chevron beside the title,
  // pointing down when open and right when closed. Whether it's open is the
  // user's choice, kept by the caller (comments and descriptions share it).
  import type { Snippet } from "svelte";
  import FoldHead from "./FoldHead.svelte";

  let {
    title,
    count = null,
    open,
    onToggle,
    card = false,
    aside,
    children,
  }: {
    title: string;
    count?: number | null;
    open: boolean;
    onToggle: (open: boolean) => void;
    /** A card in the Now Playing panel, not a page section. */
    card?: boolean;
    /** Small text at the right end of the title's line, while it's open. */
    aside?: Snippet;
    children?: Snippet;
  } = $props();
</script>

<section class="fold" class:card aria-label={title}>
  <div class="top">
    <h2><FoldHead {title} {count} {open} {onToggle} /></h2>
    {#if open}{@render aside?.()}{/if}
  </div>
  {#if open}{@render children?.()}{/if}
</section>

<style>
  .fold {
    margin-top: var(--space-7);
  }
  .fold.card {
    margin: 0 0 var(--space-5);
    padding: var(--space-4) var(--space-4) var(--space-3);
    border-radius: var(--radius-md);
    background: var(--color-surface-raised);
  }
  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    margin-bottom: var(--space-4);
  }
  .card .top {
    margin-bottom: var(--space-3);
  }
  .card h2 {
    font-size: var(--font-size-md);
  }
  /* The same heading as the artist page's sections. */
  h2 {
    margin: 0;
    font-size: var(--font-size-xl);
    font-weight: var(--font-weight-bold);
  }
</style>
