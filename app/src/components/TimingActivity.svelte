<script lang="ts">
  // While a song is being timed automatically, a card at the foot
  // of the library panel, like the download card: the song, how far it is, and
  // when it's done, a click to check the times and save them.
  import { onMount } from "svelte";
  import type { LyricsStore, TimingRun } from "../lib/lyrics.svelte";
  import Icon from "./Icon.svelte";

  let { lyrics, compact = false }: { lyrics: LyricsStore; compact?: boolean } = $props();

  const run = $derived(lyrics.timing);
  const percent = $derived(Math.round((run?.progress ?? 0) * 100));
  const says = { running: "Timing lyrics", done: "Lyrics timed", failed: "Couldn't time it" };

  function open(r: TimingRun) {
    lyrics.editingTimes = true;
    lyrics.editing = { kind: "track", ...r.song, track_id: r.song.track_id! };
  }

  onMount(() => {
    // A run started before this window opened.
    void lyrics.followTiming();
    return () => lyrics.unfollowTiming();
  });
</script>

{#if run}
  <div class="fold">
    <div class="card" class:done={run.state !== "running"} class:failed={run.state === "failed"}>
      <button
        class="inner"
        class:compact
        onclick={() => open(run)}
        disabled={run.song.track_id == null}
        title={compact ? `${says[run.state]}: ${run.song.title}` : run.state === "running" ? "Open the song's lyrics" : run.state === "failed" ? "See why" : "Check the times and save them"}
      >
        <span class="glyph" aria-hidden="true">
          <Icon name={run.state === "failed" ? "warning" : run.state === "done" ? "check" : "lyrics"} />
        </span>
        {#if !compact}
          <span class="text" role="status">
            <span class="top">
              <span class="headline">{says[run.state]}</span>
              {#if run.state === "running"}<span class="count tabular">{percent}%</span>{/if}
            </span>
            <span class="sub">{run.song.title}</span>
          </span>
        {/if}
      </button>
      <span class="bar" aria-hidden="true">
        <span class="bar-fill" style:transform={`scaleX(${run.state === "running" ? run.progress : 1})`}></span>
      </span>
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
  @keyframes unfold {
    from {
      grid-template-rows: 0fr;
      margin-top: 0;
      opacity: 0;
    }
  }
  .inner.compact {
    justify-content: center;
    padding: var(--space-2);
  }
</style>
