<script lang="ts">
  // A layout as a small picture of the window: which panels show, and where.
  import { DEFAULT_LOOK, FLOATS, isCard, piecesIn, stacks, type FloatId, type PieceId, type Snapshot } from "../lib/layout";

  let { snapshot }: { snapshot: Snapshot } = $props();

  const l = $derived(snapshot.layout);
  const look = $derived(snapshot.look ?? DEFAULT_LOOK);
  const off = $derived<Partial<Record<PieceId, boolean>>>({
    ...Object.fromEntries(l.hidden.filter(isCard).map((p) => [p, true])),
    "panel.library": look.panelHidden,
    "panel.playing": !look.nowPlaying,
    "row.bass": !look.bassStrip,
    "row.wave": !look.wideWaveform,
  });
  const rows = $derived(piecesIn(l, "rows").filter((r) => !off[r]));
  const columns = $derived(
    stacks(l)
      .map((c) => c.filter((p) => !off[p] && !l.floats[p as FloatId]))
      .filter((c) => c.length),
  );
  const floats = $derived(FLOATS.filter((f) => !off[f] && l.floats[f] && piecesIn(l, "columns").includes(f)));
  /** Where a floating panel's middle is, as a share of the window. */
  function place(f: FloatId): string {
    const b = l.floats[f]!;
    const share = (at: number, size: number, room: number) => Math.min(72, Math.max(4, (at / Math.max(1, room - size)) * 72));
    return `left:${share(b.x, b.w, window.innerWidth)}%;top:${share(b.y, b.h, window.innerHeight)}%`;
  }
</script>

<span class="thumb" aria-hidden="true">
  {#each rows as r (r)}
    {#if r === "row.body"}
      <span class="body">
        {#each columns as c (c[0])}
          <span class="column" class:wide={c.includes("panel.page")} class:rail={c.length === 1 && c[0] === "panel.library" && look.panelRail}>
            {#each c as p (p)}<span class={p === "panel.page" ? "page" : "side"}></span>{/each}
          </span>
        {/each}
      </span>
    {:else}
      <span class={r === "row.bar" ? `bar ${l.bar}` : "strip"}></span>
    {/if}
  {/each}
  {#each floats as f (f)}<span class="float" style={place(f)}></span>{/each}
</span>

<style>
  .thumb {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    width: 100%;
    aspect-ratio: 16 / 10;
    padding: var(--space-3);
    border-radius: var(--radius-md);
    background: var(--color-bg);
    overflow: hidden;
  }
  .body {
    flex: 1;
    display: flex;
    gap: var(--space-2);
    min-height: 0;
  }
  .page,
  .side,
  .bar,
  .strip {
    border-radius: var(--radius-sm);
    background: var(--color-surface-active);
  }
  .column {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    width: 20%;
  }
  .column.wide {
    flex: 1;
  }
  .page {
    flex: 2;
    background: var(--color-surface-raised);
  }
  .side {
    flex: 1;
  }
  .column.rail {
    width: 8%;
  }
  .bar {
    height: 14%;
  }
  .bar.slim {
    height: 9%;
  }
  .bar.tall {
    height: 19%;
  }
  .strip {
    height: 7%;
    background: var(--color-border-strong);
  }
  .float {
    position: absolute;
    width: 24%;
    height: 48%;
    border: var(--border-width) solid var(--color-text-tertiary);
    border-radius: var(--radius-sm);
    background: var(--color-surface-active);
  }
</style>
