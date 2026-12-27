<script lang="ts">
  // One series of bars (plays), no legend: the heading says what it is. The
  // bar under the pointer is read out above; the tallest says the scale.
  import { counted, type Bar } from "../lib/stats";

  let { bars, label }: { bars: Bar[]; label: string } = $props();

  let over = $state<number | null>(null);
  const max = $derived(Math.max(1, ...bars.map((b) => b.plays)));
  /** Only so many names fit under the bars. */
  const every = $derived(Math.max(1, Math.ceil(bars.length / 8)));
  const shown = $derived(over != null ? bars[over] : null);
</script>

<p class="readout tabular" aria-hidden="true">
  {shown ? `${shown.title} · ${counted(shown.plays, "play")}` : `Most: ${counted(Math.max(0, ...bars.map((b) => b.plays)), "play")}`}
</p>
<div class="chart" role="list" aria-label={label} onpointerleave={() => (over = null)}>
  {#each bars as b, i (i)}
    <div class="slot" role="listitem" aria-label={`${b.title}: ${counted(b.plays, "play")}`} onpointerenter={() => (over = i)}>
      {#if b.plays}<div class="bar" class:over={over === i} style:height={`${(b.plays / max) * 100}%`}></div>{/if}
    </div>
  {/each}
</div>
<div class="axis" aria-hidden="true">
  {#each bars as b, i (i)}
    <span>{#if i % every === 0}<em>{b.label}</em>{/if}</span>
  {/each}
</div>

<style>
  .readout {
    margin: 0 0 var(--space-3);
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  .chart,
  .axis {
    display: flex;
    gap: var(--chart-gap);
  }
  .chart {
    height: var(--chart-height);
    border-bottom: var(--border-width) solid var(--color-border-strong);
  }
  .slot,
  .axis span {
    flex: 1;
    min-width: 0;
  }
  .slot {
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
    align-items: center;
  }
  .bar {
    width: 100%;
    max-width: var(--chart-bar-max);
    min-height: var(--drop-line);
    background: var(--color-text-secondary);
    border-radius: var(--radius-sm) var(--radius-sm) 0 0;
  }
  .bar.over {
    background: var(--color-text);
  }
  .axis {
    margin-top: var(--space-2);
    height: var(--space-6);
    overflow: hidden;
    color: var(--color-text-tertiary);
    font-size: var(--font-size-xs);
  }
  .axis em {
    font-style: normal;
    white-space: nowrap;
  }
</style>
