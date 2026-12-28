<script lang="ts">
  // One movable piece. Outside edit mode it's only its content,
  // with nothing around it. While the layout is edited it's a handle: drag to
  // move, click to hide or show. A `row` is drawn as its name in a list.
  import type { ComponentProps, Snippet } from "svelte";
  import { PIECE_NAMES, type PieceId, type ZoneId } from "../lib/layout";
  import { useLayout } from "../lib/layout.svelte";
  import { piece } from "../lib/layoutdrag";
  import Icon from "./Icon.svelte";

  let {
    id,
    zone,
    row = false,
    icon,
    children,
  }: {
    id: PieceId;
    zone: ZoneId;
    row?: boolean;
    icon?: ComponentProps<typeof Icon>["name"];
    children?: Snippet;
  } = $props();

  const layout = useLayout();
  const name = $derived(PIECE_NAMES[id]);
  const off = $derived(layout.isHidden(id));
  const fixed = $derived(!layout.canHide(id));
</script>

{#if !layout.editing}
  {@render children?.()}
{:else}
  <div
    class="piece"
    class:row
    class:off
    class:held={layout.drag?.id === id}
    data-piece={id}
    data-handle={id}
    role="button"
    tabindex="0"
    aria-label={fixed ? name : `${name}, ${off ? "hidden" : "shown"}`}
    title={fixed ? `${name}: drag to move` : `${name}: drag to move, click to ${off ? "show" : "hide"}`}
    use:piece={{ store: layout, id, name, zone }}
  >
    {#if row}
      {#if icon}<span class="glyph"><Icon name={icon} /></span>{/if}
      <span class="name">{name}</span>
      <span class="eye"><Icon name={off ? "eye-off" : "eye"} size="sm" /></span>
    {:else}
      <div class="inside" inert>{@render children?.()}</div>
    {/if}
  </div>
{/if}

<style>
  .piece {
    flex: none;
    border-radius: var(--radius-md);
    background: var(--color-surface-raised);
    cursor: grab;
    touch-action: none;
    transition:
      background var(--duration-fast) var(--ease),
      opacity var(--duration-fast) var(--ease);
  }
  /* Neighbours in the player bar read as pieces of their own. */
  .piece:not(.row) {
    margin-inline: var(--border-width);
  }
  .piece:hover {
    background: var(--color-surface-active);
  }
  .off {
    background: transparent;
  }
  .off > * {
    opacity: 0.35;
  }
  .held {
    opacity: 0.35;
  }
  .inside {
    display: flex;
    align-items: center;
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    min-height: var(--input-height);
    padding: var(--space-2) var(--space-4);
    color: var(--color-text);
    font-weight: var(--font-weight-medium);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .glyph,
  .eye {
    display: grid;
    place-items: center;
    color: var(--color-text-secondary);
  }
</style>
