<script lang="ts">
  // The one loading indicator in Murmur: three
  // dots bouncing in turn. `label` is what's loading, for screen readers.
  // They fade in only after a short wait, so a quick load never flashes
  // them; their room is kept meanwhile so nothing jumps.
  // Lists, cards and lyrics use Skeleton instead: shapes where the content goes.
  import { onMount } from "svelte";

  let { label = "Loading" }: { label?: string } = $props();
  /** How long a load can take before the dots show. */
  const WAIT_MS = 400;
  let shown = $state(false);
  onMount(() => {
    const t = setTimeout(() => (shown = true), WAIT_MS);
    return () => clearTimeout(t);
  });
</script>

<span class="dots" class:shown role="status" aria-label={label}><span></span><span></span><span></span></span>

<style>
  .dots {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) 0;
    pointer-events: none;
    opacity: 0;
    transition: opacity var(--duration-normal) var(--ease);
  }
  .dots.shown {
    opacity: 1;
  }
  .dots span {
    width: var(--loading-dot);
    height: var(--loading-dot);
    border-radius: var(--radius-pill);
    background: var(--color-text-tertiary);
    animation: bounce var(--duration-bounce) var(--ease) infinite;
  }
  .dots span:nth-child(2) {
    animation-delay: calc(var(--duration-bounce) * 0.15);
  }
  .dots span:nth-child(3) {
    animation-delay: calc(var(--duration-bounce) * 0.3);
  }
  @keyframes bounce {
    0%,
    60%,
    100% {
      transform: translateY(0);
    }
    30% {
      transform: translateY(-100%);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .dots span {
      animation: none;
    }
  }
</style>
