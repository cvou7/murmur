<script lang="ts">
  // Faint shapes where content is about to appear: song rows,
  // cards, or lines of lyrics, so the page keeps its shape while it loads
  // and the real thing fades in over them. Like the dots, they appear only
  // after a short wait, so quick loads show nothing at all.
  import { onMount } from "svelte";

  let {
    kind = "rows",
    count,
    label = "Loading",
  }: {
    /** rows: song rows · cards: a row of covers · lines: lyrics · text: a couple of lines. */
    kind?: "rows" | "cards" | "lines" | "text";
    count?: number;
    /** What's loading, for screen readers. */
    label?: string;
  } = $props();

  const DEFAULT: Record<string, number> = { rows: 6, cards: 5, lines: 5, text: 2 };
  const n = $derived(count ?? DEFAULT[kind]);
  /** Line lengths that look like lyrics or text, not a ruler. */
  const WIDTHS = ["72%", "54%", "86%", "63%", "45%", "78%", "58%"];

  const WAIT_MS = 400;
  let shown = $state(false);
  onMount(() => {
    const t = setTimeout(() => (shown = true), WAIT_MS);
    return () => clearTimeout(t);
  });
</script>

<div class="skeleton {kind}" class:shown role="status" aria-label={label}>
  {#each { length: n } as _, i (i)}
    {#if kind === "rows"}
      <div class="row" aria-hidden="true">
        <span class="art"></span>
        <span class="words">
          <span class="bar" style:width={WIDTHS[i % WIDTHS.length]}></span>
          <span class="bar small" style:width={WIDTHS[(i + 3) % WIDTHS.length]}></span>
        </span>
      </div>
    {:else if kind === "cards"}
      <div class="card" aria-hidden="true">
        <span class="cover"></span>
        <span class="bar" style:width={WIDTHS[i % WIDTHS.length]}></span>
        <span class="bar small" style:width={WIDTHS[(i + 2) % WIDTHS.length]}></span>
      </div>
    {:else}
      <span class="bar {kind}" aria-hidden="true" style:width={WIDTHS[i % WIDTHS.length]}></span>
    {/if}
  {/each}
</div>

<style>
  .skeleton {
    opacity: 0;
    transition: opacity var(--duration-normal) var(--ease);
    pointer-events: none;
  }
  .skeleton.shown {
    opacity: 1;
  }
  .rows,
  .lines,
  .text {
    display: flex;
    flex-direction: column;
  }
  .lines {
    gap: var(--space-5);
    padding-block: var(--space-3);
  }
  .text {
    gap: var(--space-3);
  }
  .cards {
    display: flex;
    gap: var(--card-gap);
    overflow: hidden;
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    height: var(--row-height);
    padding-inline: var(--space-4);
  }
  .art {
    flex: none;
    width: var(--art-xs);
    height: var(--art-xs);
    border-radius: var(--radius-sm);
  }
  .words {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
  .card {
    flex: none;
    width: var(--card-width);
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
  .cover {
    width: var(--card-width);
    height: var(--card-width);
    border-radius: var(--radius-md);
    margin-bottom: var(--space-2);
  }
  .art,
  .cover,
  .bar {
    display: block;
    background: var(--color-surface-active);
    animation: breathe var(--duration-breathe) var(--ease) infinite alternate;
  }
  .bar {
    height: var(--font-size-md);
    border-radius: var(--radius-sm);
  }
  .bar.small {
    height: var(--font-size-sm);
    opacity: 0.7;
  }
  .bar.lines {
    height: var(--font-size-xl);
  }
  @keyframes breathe {
    from {
      opacity: 0.55;
    }
    to {
      opacity: 1;
    }
  }
</style>
