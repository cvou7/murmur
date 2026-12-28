<script lang="ts">
  import { coverUrl } from "../lib/api";
  import { keptUnder } from "../lib/under.svelte";
  import type { CoverLook } from "../lib/coverlooks";
  import CoverChange from "./CoverChange.svelte";
  import Icon from "./Icon.svelte";

  let {
    trackId = null,
    src = null,
    size = "sm",
    pulse = false,
    roomy = false,
    blend = 0,
    look = "fade",
  }: {
    /** A library track: its embedded cover. */
    trackId?: number | null;
    /** Any other image, such as a stream's thumbnail. */
    src?: string | null;
    size?: "xs" | "sm" | "md" | "fill";
    /** The song playing: swells with the music (React module). */
    pulse?: boolean;
    /** The surroundings leave space for the full swell (full screen), so no pixel cap. */
    roomy?: boolean;
    /** Seconds of a crossfade under way: a new image comes in over the old one for that long. */
    blend?: number;
    /** How it comes in: Settings, Appearance, Cover change. */
    look?: CoverLook;
  } = $props();
  let failed = $state(false);
  /** Image hosts sometimes refuse a burst (too many requests at once): try
   *  again a little later before showing the placeholder. */
  let attempt = $state(0);
  /** The last image that wouldn't load: not one to blend out of. */
  let broken = $state<string | null>(null);
  const RETRIES = [1500, 5000];
  const url = $derived(src ?? (trackId != null ? coverUrl(trackId) : null));

  $effect(() => {
    // A new image gets a fresh try.
    void url;
    failed = false;
    attempt = 0;
  });

  const before = keptUnder(() => url, () => blend);

  // The two images on screen while one turns into the other.
  let old = $state<HTMLImageElement | null>(null);
  let next = $state<HTMLImageElement | null>(null);
  /** The change that couldn't be drawn, so it's a plain fade instead. */
  let undrawn = $state<string | null>(null);
  const still = window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
  const drawn = $derived(before.current != null && blend > 0 && !still && undrawn !== url && look !== "fade" ? look : null);

  let timer: ReturnType<typeof setTimeout> | undefined;
  function onError() {
    failed = true;
    broken = url;
    const wait = RETRIES[attempt];
    if (wait == null) return;
    const tried = url;
    clearTimeout(timer);
    timer = setTimeout(() => {
      if (url !== tried) return;
      attempt += 1;
      failed = false;
    }, wait + Math.random() * 1000);
  }
  $effect(() => () => clearTimeout(timer));

  /** Room around a swelling cover, in pixels per side (the --space-4 token). The cap is worked out
   *  in pixels so it holds when the panel is dragged wider and the art gets bigger. */
  const ROOM = 12;
  let width = $state(0);
  let box: HTMLDivElement | undefined = $state();
  // Only a swelling cover needs its width (and a browser without ResizeObserver, such as the
  // test environment, simply keeps the plain 8% cap).
  $effect(() => {
    if (!pulse || !box || typeof ResizeObserver === "undefined") return;
    const el = box;
    width = el.clientWidth;
    const watch = new ResizeObserver(() => (width = el.clientWidth));
    watch.observe(el);
    return () => watch.disconnect();
  });
  const coverMax = $derived(roomy ? 1.14 : width > 0 ? Math.min(1.08, 1 + (2 * ROOM) / width) : 1.08);
</script>

<div
  class="cover {size}"
  class:pulse
  class:roomy
  bind:this={box}
  style={pulse ? `--cover-max:${coverMax.toFixed(4)}` : undefined}
>
  {#if url && !failed}
    {#if before.current && before.current !== broken}
      <img class="under" bind:this={old} src={before.current} alt="" draggable="false" referrerpolicy="no-referrer" />
    {/if}
    {#key `${url} ${attempt}`}
      <img bind:this={next} class:coming={before.current != null && !drawn} class:waiting={before.current != null && drawn} style:animation-duration={before.current ? `${blend}s` : null} src={url} alt="" loading="lazy" draggable="false" referrerpolicy="no-referrer" onerror={onError} onload={() => broken === url && (broken = null)} />
      {#if drawn && old && next}
        <CoverChange from={old} to={next} look={drawn} seconds={blend} onFail={() => (undrawn = url)} />
      {/if}
    {/key}
  {:else}
    <Icon name="songs" size="sm" />
  {/if}
</div>

<style>
  .cover {
    flex: none;
    display: grid;
    place-items: center;
    overflow: hidden;
    border-radius: var(--radius-art);
    background: var(--color-placeholder-art);
    color: var(--color-text-tertiary);
  }
  /* The React module's loop sets this; without it the cover stays still. It grows a little with the
     bass, and never more than about 8% (what Strong used to reach) and never more than the room around it (12px a side),
     so a wider panel with bigger art still fits. */
  .pulse {
    transform: scale(min(var(--react-cover-scale, 1), var(--cover-max, 1.08)));
    will-change: transform;
  }
  /* Full screen has space to spare: the same swell, one and three-quarter times as big (up to 14%). */
  .roomy,
  :global(.shell.punchall) .pulse {
    /* The smear on hard kicks (Intense and Feel it) is for the full-screen cover only. */
    filter: blur(calc(var(--react-blur, 0) * var(--space-2)));
    transform: scale(min(calc(1 + (var(--react-cover-scale, 1) - 1) * 1.75), var(--cover-max, 1.14)));
  }
  .xs {
    width: var(--art-xs);
    height: var(--art-xs);
  }
  .sm {
    width: var(--art-sm);
    height: var(--art-sm);
  }
  .md {
    width: var(--art-md);
    height: var(--art-md);
  }
  .fill {
    width: 100%;
    aspect-ratio: 1;
    box-shadow: var(--shadow-art);
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    grid-area: 1 / 1;
  }
  .coming {
    animation: coming linear both;
  }
  /* Drawn over the old one instead (CoverChange). */
  .waiting {
    opacity: 0;
  }
  @keyframes coming {
    from {
      opacity: 0;
    }
  }
</style>
