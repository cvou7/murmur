<script lang="ts">
  // "Sayako → Sayako, katai": a song's artists before and after, with the
  // names that change brighter (added) or struck through (gone), so the
  // difference reads at a glance.
  import { diffArtists } from "../lib/credits.svelte";

  let { before, after }: { before: string[]; after: string[] } = $props();
  const d = $derived(diffArtists(before, after));
</script>

<span class="change">
  <span class="side before">
    {#if d.before.length}
      {#each d.before as p, i}<span class:gone={p.changed}>{p.name}</span>{#if i < d.before.length - 1}<span class="sep">{", "}</span>{/if}{/each}
    {:else}
      <span class="none">No artist</span>
    {/if}
  </span>
  <span class="arrow" aria-label="becomes">→</span>
  <span class="side after">
    {#each d.after as p, i}<span class:added={p.changed}>{p.name}</span>{#if i < d.after.length - 1}<span class="sep">{", "}</span>{/if}{/each}
  </span>
</span>

<style>
  .change {
    display: inline-flex;
    align-items: baseline;
    gap: var(--space-3);
    min-width: 0;
    max-width: 100%;
    font-size: var(--font-size-sm);
  }
  .side {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  .before {
    color: var(--color-text-tertiary);
  }
  .after {
    color: var(--color-text-secondary);
  }
  .arrow {
    flex: none;
    color: var(--color-text-tertiary);
  }
  .gone {
    text-decoration: line-through;
  }
  .added {
    color: var(--color-text);
    font-weight: var(--font-weight-medium);
  }
  .none {
    font-style: italic;
  }
</style>
