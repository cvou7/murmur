<script lang="ts">
  // The tall, thin pill along the right side of a list that follows the song
  // (lyrics, comments), shown once the user has scrolled away from the current
  // line: an arrow toward it. One click glides back and the list follows the
  // song again. Out of the way until hovered.
  import Icon from "./Icon.svelte";

  let { direction, onclick, big = false }: { direction: "up" | "down"; onclick: () => void; big?: boolean } = $props();
  const label = "Back to current";
</script>

<button class="pill" class:big title={label} aria-label={label} {onclick}>
  <span class="arrow" class:up={direction === "up"}><Icon name="chevron" size={big ? "md" : "sm"} /></span>
</button>

<style>
  .pill {
    position: absolute;
    top: 50%;
    /* Just inside the list's scrollbar: the lists reach a card's padding
       (--space-4) further out than this box, and the scrollbar sits there. */
    right: calc(var(--space-4) - var(--scrollbar-width) - var(--space-1));
    transform: translateY(-50%);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: var(--space-6);
    height: calc(var(--control-size) * 1.5);
    padding: 0;
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-surface-active);
    box-shadow: var(--shadow-float);
    color: var(--color-text);
    opacity: 0.7;
    transition: opacity var(--duration-fast) var(--ease);
    animation: appear var(--duration-fast) var(--ease);
  }
  /* Full screen: larger, and a light glass over the cover-tinted backdrop, at
     the column's right edge, clear of the lyrics (light glass, not dark). */
  .pill.big {
    right: var(--space-2);
    width: var(--space-7);
    height: calc(var(--control-size) * 2.5);
    background: color-mix(in srgb, var(--color-text) 16%, transparent);
    box-shadow: none;
    backdrop-filter: blur(var(--space-3));
  }
  .pill:hover {
    opacity: 1;
    background: var(--color-surface-hover);
  }
  .pill.big:hover {
    background: color-mix(in srgb, var(--color-text) 26%, transparent);
  }
  .arrow {
    display: inline-flex;
  }
  .arrow.up {
    transform: rotate(180deg);
  }
  @keyframes appear {
    from {
      opacity: 0;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .pill {
      animation: none;
      transition: none;
    }
  }
</style>
