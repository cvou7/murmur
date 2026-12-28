<script lang="ts">
  // A whole panel's or strip's handle while the layout is edited.
  import { isCard, putBack, PIECE_NAMES, type PieceId } from "../lib/layout";
  import { useLayout } from "../lib/layout.svelte";
  import { piece } from "../lib/layoutdrag";
  import Icon from "./Icon.svelte";

  let { id }: { id: PieceId } = $props();

  const layout = useLayout();
  const zone = $derived(id.startsWith("row.") ? ("rows" as const) : ("columns" as const));
  const name = $derived(PIECE_NAMES[id]);
  const off = $derived(layout.isHidden(id));
  const fixed = $derived(!layout.canHide(id));
</script>

<div class="top">
<div
  class="grip"
  class:off
  data-handle={id}
  role="button"
  tabindex="0"
  aria-label={fixed ? `${name} position` : `${name} position, ${off ? "hidden" : "shown"}`}
  title={fixed ? `${name}: drag to move` : `${name}: drag to move, click to ${off ? "show" : "hide"}`}
  use:piece={{ store: layout, id, name, zone }}
>
  <Icon name="grip" size="sm" />
  <span class="name">{name}</span>
  {#if !fixed}<Icon name={off ? "eye-off" : "eye"} size="sm" />{/if}
</div>
{#if isCard(id)}
  <button title="Put it back in Now Playing" aria-label={`Put ${name} back in Now Playing`} onclick={() => layout.set(putBack(layout.current, id), `Moved ${name}`)}>
    <Icon name="undo" size="sm" />
  </button>
{/if}
</div>

<style>
  .top {
    flex: none;
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  button {
    flex: none;
    width: var(--control-size);
    height: var(--control-size);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-secondary);
  }
  button:hover {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  .grip {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: var(--space-3);
    height: var(--control-size);
    padding: 0 var(--space-4);
    border-radius: var(--radius-md);
    background: var(--color-surface-active);
    color: var(--color-text);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-bold);
    cursor: grab;
    touch-action: none;
  }
  .grip:hover {
    background: var(--color-border-strong);
  }
  .off {
    color: var(--color-text-tertiary);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
