<script lang="ts">
  // Artists or albums in order of plays, each with a thin bar against the
  // first one.
  import { counted, type Ranked } from "../lib/stats";
  import Cover from "./Cover.svelte";

  let {
    items,
    label,
    onOpen,
    canOpen = () => true,
    onMenu,
  }: {
    items: Ranked[];
    label: string;
    onOpen?: (r: Ranked) => void;
    /** Only what has a page is a button. */
    canOpen?: (r: Ranked) => boolean;
    onMenu?: (e: MouseEvent, r: Ranked) => void;
  } = $props();
  const max = $derived(Math.max(1, ...items.map((i) => i.plays)));
</script>

<ol aria-label={label}>
  {#each items as item, i (item.key)}
    {@const open = !!onOpen && canOpen(item)}
    <li>
      <svelte:element
        this={open ? "button" : "div"}
        class="row"
        class:open
        type={open ? "button" : undefined}
        role={open ? undefined : "presentation"}
        onclick={open ? () => onOpen?.(item) : undefined}
        oncontextmenu={(e: MouseEvent) => open && onMenu?.(e, item)}
      >
        <span class="rank tabular">{i + 1}</span>
        <Cover trackId={item.trackId} size="xs" />
        <span class="text">
          <span class="name">{item.name}</span>
          {#if item.by}<span class="by">{item.by}</span>{/if}
          <span class="track"><span class="fill" style:width={`${(item.plays / max) * 100}%`}></span></span>
        </span>
        <span class="plays tabular">{counted(item.plays, "play")}</span>
      </svelte:element>
    </li>
  {/each}
</ol>

<style>
  ol {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    width: 100%;
    padding: var(--space-3) var(--space-3);
    border: none;
    border-radius: var(--radius-md);
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
  }
  .row.open:hover {
    background: var(--color-surface-hover);
  }
  .rank {
    width: var(--space-6);
    flex: none;
    text-align: right;
    color: var(--color-text-tertiary);
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  .name,
  .by {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .by,
  .plays {
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  .plays {
    flex: none;
  }
  .track {
    display: block;
    height: var(--progress-height);
    border-radius: var(--radius-pill);
    background: var(--color-progress-track);
  }
  .fill {
    display: block;
    height: 100%;
    border-radius: var(--radius-pill);
    background: var(--color-text-secondary);
  }
</style>
