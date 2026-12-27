<script lang="ts">
  // What the uploader wrote about a SoundCloud song, as written, under a fold.
  // Links in it stay plain text and aren't clickable.
  import Fold from "./Fold.svelte";

  let {
    text,
    hidden = false,
    onHide,
    card = false,
    stats = null,
  }: { text: string; hidden?: boolean; onHide?: (hidden: boolean) => void; card?: boolean; stats?: string | null } = $props();

  // In the card a long description (some hold whole lyrics) is cut to about
  // seven comments' height, with Show more (to fourteen's) and Show less.
  let opened = $state(false);
  let box = $state<HTMLDivElement | null>(null);
  let longer = $state(false);
  let moreBelow = $state(false);
  let moreAbove = $state(false);
  function measure() {
    if (!box) return;
    longer = box.scrollHeight > box.clientHeight + 1 || opened;
    moreAbove = box.scrollTop > 1;
    moreBelow = box.scrollTop + box.clientHeight < box.scrollHeight - 1;
  }
  $effect(() => {
    text;
    opened;
    requestAnimationFrame(measure);
  });
</script>

<Fold {card} title={card ? "About the song" : "Description"} open={!hidden} onToggle={(open) => onHide?.(!open)}>
  {#if stats}<p class="stats tabular">{stats}</p>{/if}
  <div class="limit edge-fade" class:card class:opened class:above={card && moreAbove} class:below={card && moreBelow} bind:this={box} onscroll={measure}>
  {#if text}<p class="text">{text}</p>{/if}
  </div>
  {#if card && longer}
    <button class="more" onclick={() => (opened = !opened)}>{opened ? "Show less" : "Show more"}</button>
  {/if}
</Fold>

<style>
  .limit.card {
    --glow-room: var(--space-4);
    margin-inline: calc(-1 * var(--glow-room));
    padding-inline: var(--glow-room);
    max-height: calc(var(--control-size) * 15);
    /* Folded, it doesn't catch the mouse wheel; opened up, it scrolls. */
    overflow-y: hidden;
    transition:
      max-height var(--duration-normal) var(--ease),
      --fade-top var(--duration-normal) var(--ease),
      --fade-bottom var(--duration-normal) var(--ease);
  }
  .limit.card.opened {
    overflow-y: auto;
    max-height: calc(var(--control-size) * 30);
  }
  @media (prefers-reduced-motion: reduce) {
    .limit.card {
      transition: none;
    }
  }
  .more {
    margin-top: var(--space-2);
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-secondary);
    font: inherit;
    font-size: var(--font-size-sm);
  }
  .more:hover {
    color: var(--color-text);
    text-decoration: underline;
  }
  .stats {
    margin: 0 0 var(--space-4);
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  /* In the Now Playing card the words are set like the lyrics. */
  :global(.card) .text {
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
    line-height: var(--line-height-normal);
    color: var(--color-text-secondary);
  }
  .text {
    margin: 0;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
    user-select: text;
  }
</style>
