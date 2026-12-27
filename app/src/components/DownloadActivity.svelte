<script lang="ts">
  // The download card: while songs are downloading, a small card
  // at the foot of the library panel shows the cover and title of what's
  // coming down now, how far the batch is ("2 of 5") and a thin bar for the
  // whole batch. When
  // the batch ends it says how it went for a moment, then leaves. Quiet: no
  // popup, nothing over the content. Clicking it opens Downloads.
  import type { Library } from "../lib/library.svelte";
  import Cover from "./Cover.svelte";
  import Icon from "./Icon.svelte";
  import Loading from "./Loading.svelte";

  let { library, onOpen }: { library: Library; onOpen?: () => void } = $props();

  const states = $derived(library.batch.map((u) => library.downloads[u]));
  const total = $derived(states.length);
  const saved = $derived(states.filter((d) => d?.status === "done").length);
  const failed = $derived(states.filter((d) => d?.status === "failed").length);
  const finished = $derived(saved + failed);
  /** The one coming down now: the furthest along, else the next waiting. */
  const current = $derived.by(() => {
    const running = states.filter((d) => d?.status === "downloading");
    if (running.length) return running.reduce((a, b) => ((b!.progress ?? 0) > (a!.progress ?? 0) ? b : a));
    return states.find((d) => d?.status === "queued") ?? null;
  });
  const running = $derived(states.filter((d) => d?.status === "downloading").length);
  /** The batch as a whole, 0 to 1. */
  const progress = $derived(
    total ? (finished + states.reduce((n, d) => n + (d?.status === "downloading" ? (d.progress ?? 0) : 0), 0)) / total : 0,
  );
  const done = $derived(library.batchDone);
  const headline = $derived.by(() => {
    if (!done) return "Downloading";
    if (failed === 0) return saved === 1 ? "1 song saved" : `${saved} songs saved`;
    if (saved === 0) return failed === 1 ? "Download failed" : `${failed} downloads failed`;
    return `${saved} saved · ${failed} failed`;
  });


  function open() {
    library.dismissBatch();
    onOpen?.();
  }
</script>

{#if total > 0}
  <!-- The wrapper folds its height away as the card leaves, so the panel
       above grows smoothly instead of jumping. -->
  <div class="fold" class:leaving={library.batchLeaving}>
  <div class="card" class:done class:failed={done && failed > 0}>
    <button class="inner" onclick={open} title={onOpen ? "Open Downloads" : undefined} disabled={!onOpen && !done}>
      {#if !done && current?.cover}
        {#key current.cover}
          <span class="art" aria-hidden="true"><Cover src={current.cover} size="fill" /></span>
        {/key}
      {:else}
        <span class="glyph" aria-hidden="true">
          {#if done && failed > 0}<Icon name="warning" />{:else if done}<Icon name="check" />{:else}<Icon name="download" />{/if}
        </span>
      {/if}
      <span class="text" role="status" aria-live="polite">
        <span class="top">
          <span class="headline">{headline}</span>
          {#if !done && total > 1}<span class="count tabular">{Math.min(finished + Math.max(running, 1), total)} of {total}</span>{/if}
        </span>
        <span class="sub">
          {#if done}
            {failed > 0 ? "Open Downloads to try again" : total === 1 ? "Ready to play offline" : "All ready to play offline"}
          {:else if current?.title}
            <span class="title">{current.title}</span>
          {:else}
            <span class="waiting">Getting song info <Loading label="Getting song info" /></span>
          {/if}
        </span>
      </span>
    </button>
    <span class="bar" aria-hidden="true"><span class="bar-fill" style:transform={`scaleX(${done ? 1 : progress})`}></span></span>
  </div>
  </div>
{/if}

<style>
  .fold {
    flex: none;
    display: grid;
    grid-template-rows: 1fr;
    overflow: hidden;
    margin-top: var(--panel-gap);
    opacity: 1;
    animation: unfold var(--duration-fold) var(--ease);
    transition:
      grid-template-rows var(--duration-fold) var(--ease),
      margin-top var(--duration-fold) var(--ease),
      opacity var(--duration-normal) var(--ease);
  }
  .fold.leaving {
    grid-template-rows: 0fr;
    margin-top: 0;
    opacity: 0;
  }
  .card {
    position: relative;
    min-height: 0;
    overflow: hidden;
    background: var(--color-surface);
    border: var(--border-width) solid var(--color-border);
    border-radius: var(--radius-lg);
  }
  .inner {
    width: 100%;
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-4);
    border: none;
    background: transparent;
    color: var(--color-text);
    text-align: left;
    transition: background var(--duration-fast) var(--ease);
  }
  .inner:hover:not(:disabled) {
    background: var(--color-surface-hover);
  }
  .inner:disabled {
    cursor: default;
  }
  .art,
  .glyph {
    flex: none;
    width: var(--art-sm);
    height: var(--art-sm);
  }
  .art {
    animation: appear var(--duration-normal) var(--ease);
  }
  .glyph {
    display: grid;
    place-items: center;
    border-radius: var(--radius-art);
    background: var(--color-surface-raised);
    color: var(--color-text-secondary);
  }
  .done .glyph {
    color: var(--color-text);
  }
  .failed .glyph {
    color: var(--color-danger);
  }
  .text {
    min-width: 0;
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  .top {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-3);
  }
  .headline {
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-bold);
  }
  .count {
    flex: none;
    font-size: var(--font-size-xs);
    color: var(--color-text-tertiary);
  }
  .sub {
    min-width: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .waiting {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
  }
  .bar {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: var(--activity-bar);
    background: var(--color-border);
  }
  .bar-fill {
    display: block;
    height: 100%;
    background: var(--color-text-secondary);
    transform-origin: left;
    transition: transform var(--duration-slow) var(--ease);
  }
  .done .bar-fill {
    background: var(--color-text);
  }
  .failed .bar-fill {
    background: var(--color-danger);
  }
  @keyframes appear {
    from {
      opacity: 0;
    }
  }
  @keyframes unfold {
    from {
      grid-template-rows: 0fr;
      margin-top: 0;
      opacity: 0;
    }
  }
</style>
