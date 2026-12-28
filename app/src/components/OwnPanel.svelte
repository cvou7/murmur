<script lang="ts">
  // One part of Now Playing in a panel of its own, beside, above
  // or below the others, or floating.
  import type { ComponentProps } from "svelte";
  import { PIECE_NAMES } from "../lib/layout";
  import Icon from "./Icon.svelte";
  import NowPlayingCard from "./NowPlayingCard.svelte";

  let {
    id,
    cur,
    onClose,
    ...rest
  }: Omit<ComponentProps<typeof NowPlayingCard>, "cur" | "own"> & {
    cur: ComponentProps<typeof NowPlayingCard>["cur"] | null;
    onClose: () => void;
  } = $props();

  const name = $derived(PIECE_NAMES[id]);
</script>

<aside class="panel sheet own {id.slice(5)}" aria-label={name}>
  <button class="close" title="Hide" aria-label={`Hide ${name}`} onclick={onClose}><Icon name="close" size="sm" /></button>
  {#if cur}
    <div class="fill"><NowPlayingCard {id} {cur} own {...rest} /></div>
  {/if}
  <!-- Only when the part above has drawn nothing. -->
  <div class="nothing">
    <h3>{name}</h3>
    <p>{cur ? "Nothing here for this song." : "Nothing playing."}</p>
  </div>
</aside>

<style>
  .panel {
    position: relative;
    height: 100%;
    overflow-y: auto;
    padding: var(--space-5);
    container-type: size;
  }
  /* The panel is the card: no second box inside it, and room for the X. */
  .fill > :global(section) {
    margin: 0;
    padding: 0;
    background: none;
    box-shadow: none;
  }
  .fill > :global(section + section) {
    margin-top: var(--space-6);
  }
  .fill > :global(section:first-child > :first-child) {
    padding-right: var(--space-6);
  }
  .fill > :global(.info) {
    margin: 0;
    padding-right: var(--space-6);
  }
  .fill > :global(.art) {
    width: min(100cqw, 100cqh);
    margin: 0 auto;
    padding: 0;
  }
  .cover {
    display: grid;
    place-items: center;
  }
  /* Lyrics run the panel's whole height. */
  .lyrics .fill,
  .lyrics .fill > :global(section) {
    height: 100%;
  }
  .lyrics .fill > :global(section) {
    display: flex;
    flex-direction: column;
    --lyrics-height: none;
  }
  .lyrics .fill :global(.holder),
  .lyrics .fill :global(.fade) {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .lyrics .fill :global(.lines) {
    flex: 1;
    min-height: 0;
  }
  .nothing {
    color: var(--color-text-tertiary);
  }
  .fill:not(:empty) + .nothing {
    display: none;
  }
  h3 {
    margin: 0 0 var(--space-3);
    font-size: var(--font-size-md);
    font-weight: var(--font-weight-bold);
    color: var(--color-text);
  }
  p {
    margin: 0;
  }
  .close {
    position: absolute;
    z-index: 3;
    top: var(--space-3);
    right: var(--space-3);
    width: var(--control-size);
    height: var(--control-size);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-secondary);
  }
  .close:hover {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  /* As in Now Playing: the X shows with the pointer or the keyboard here. */
  @media (hover: hover) {
    .close {
      opacity: 0;
    }
    .panel:hover .close,
    .panel:has(:focus-visible) .close {
      opacity: 1;
    }
  }
</style>
