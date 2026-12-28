<script lang="ts">
  // The rating box opened from a song menu's "Rate…", where the
  // menu item was clicked. One song or a selection: the box starts from
  // their rating when they all share it. Enter saves, Escape or a click
  // elsewhere closes it.
  import type { Ratings } from "../lib/ratings.svelte";
  import RatingBox from "./RatingBox.svelte";

  let { ratings }: { ratings: Ratings } = $props();

  const ask = $derived(ratings.asking!);
  const shared = $derived.by(() => {
    const rs = ask.ids.map((id) => ratings.rating(id));
    return rs.every((r) => r === rs[0]) ? rs[0] : null;
  });
  const what = $derived(ask.ids.length === 1 ? "this song" : `${ask.ids.length} songs`);

  let box: HTMLDivElement | undefined = $state();
  let x = $state(0);
  let y = $state(0);
  $effect(() => {
    // Kept inside the window.
    const r = box?.getBoundingClientRect();
    const w = r?.width ?? 0;
    const h = r?.height ?? 0;
    x = Math.max(0, Math.min(ask.x, window.innerWidth - w));
    y = Math.max(0, Math.min(ask.y, window.innerHeight - h));
  });
</script>

<div class="pop" bind:this={box} style:left={`${x}px`} style:top={`${y}px`} role="dialog" aria-label={`Rate ${what}`}>
  <span class="label">Rate {what}</span>
  <RatingBox
    value={shared}
    label={`Rate ${what}`}
    autoOpen
    onSave={(v) => void ratings.set(ask.ids, v)}
    onDone={() => (ratings.asking = null)}
  />
</div>

<style>
  .pop {
    position: fixed;
    z-index: 11;
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    background: var(--color-float);
    backdrop-filter: var(--float-filter);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-float);
  }
  .label {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
    white-space: nowrap;
  }
</style>
