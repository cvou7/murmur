<script lang="ts">
  // The first-open tour: one short sentence at a time beside the real thing on
  // screen. The app stays usable under it, so each step can be tried; the tour
  // itself never opens, changes or plays anything.
  import { onMount, tick, untrack } from "svelte";
  import { endTour, placeCard, tourSteps, type Box, type TourSong } from "../lib/tour.svelte";

  let {
    modules,
    song = null,
    sounding = false,
    pages = [],
    gone = [],
    hidden = false,
  }: {
    modules: readonly string[];
    song?: TourSong;
    /** A song is really playing. */
    sounding?: boolean;
    /** Names of a few pages, for the step about the icons. */
    pages?: readonly string[];
    /** The `data-tour` names of parts the user has hidden. */
    gone?: readonly string[];
    /** Out of the way for now (full screen, Edit layout), keeping its place. */
    hidden?: boolean;
  } = $props();

  // As they were at the start: opening or hiding a part on the way doesn't
  // change which step this is.
  const began = untrack(() => ({ pages, gone }));
  const steps = $derived(tourSteps(modules, song, began.pages, began.gone));

  /** Room between the ring, the card and the window's edges, in pixels. */
  const GAP = 12;
  /** How far the ring stands off what it goes around. */
  const PAD = 4;

  let at = $state(0);
  const step = $derived(steps[at]);
  const last = $derived(at === steps.length - 1);

  // The search step is done once a song starts, not by one that was playing.
  let was = untrack(() => sounding);
  $effect(() => {
    const now = sounding;
    if (now && !was && untrack(() => step?.id === "search" && !last)) at++;
    was = now;
  });

  let online = $state(navigator.onLine);

  let dialog: HTMLDivElement | undefined = $state();
  let target = $state.raw<Box | null>(null);
  let cardWidth = $state(0);
  let cardHeight = $state(0);
  let windowWidth = $state(0);
  let windowHeight = $state(0);
  // A step to try waits under the top bar at the right, clear of the results.
  const spot = $derived(
    step?.aside
      ? { left: Math.max(GAP, windowWidth - cardWidth - 2 * GAP), top: (target ? target.top + target.height : 0) + GAP }
      : placeCard(target, { width: cardWidth, height: cardHeight }, { width: windowWidth, height: windowHeight }, GAP),
  );

  function find(): Box | null {
    for (const name of step?.targets ?? []) {
      const r = document.querySelector(`[data-tour="${name}"]`)?.getBoundingClientRect();
      if (!r || !r.width || !r.height) continue;
      // Kept inside the window, so the ring around a whole panel still shows.
      const left = Math.max(PAD, r.left - PAD);
      const top = Math.max(PAD, r.top - PAD);
      const width = Math.min(windowWidth - PAD, r.right + PAD) - left;
      const height = Math.min(windowHeight - PAD, r.bottom + PAD) - top;
      return { left, top, width, height };
    }
    return null;
  }

  // Panels slide and the window resizes under the tour: it looks each frame.
  function follow() {
    cardWidth = dialog?.offsetWidth ?? 0;
    cardHeight = dialog?.offsetHeight ?? 0;
    const next = find();
    if (next?.left !== target?.left || next?.top !== target?.top || next?.width !== target?.width || next?.height !== target?.height) target = next;
  }

  onMount(() => {
    if (!steps.length) return endTour();
    const before = document.activeElement as HTMLElement | null;
    dialog?.focus();
    let frame = requestAnimationFrame(function look() {
      follow();
      frame = requestAnimationFrame(look);
    });
    return () => {
      cancelAnimationFrame(frame);
      if (dialog?.contains(document.activeElement)) before?.focus?.();
    };
  });

  // Focus goes back to the card when the button that had it is gone. It isn't
  // taken from the app, where the user may be trying something.
  async function move(to: number) {
    at = to;
    await tick();
    if (document.activeElement === document.body) dialog?.focus();
  }
  const next = () => (last ? endTour() : void move(at + 1));
  const back = () => void move(Math.max(0, at - 1));

  // Keys pressed in the card stay there: Space or an arrow must not also drive
  // the player. Shortcuts and Tab go on to the app.
  function onKey(e: KeyboardEvent) {
    if (e.ctrlKey || e.metaKey || e.altKey || e.key === "Tab") return;
    e.stopPropagation();
    if (e.key === "Escape") return endTour();
    if (e.key === "ArrowRight") return void (e.preventDefault(), next());
    if (e.key === "ArrowLeft") return void (e.preventDefault(), back());
    if (e.key === "Enter" && e.target === dialog) return void (e.preventDefault(), next());
  }
</script>

<svelte:window bind:innerWidth={windowWidth} bind:innerHeight={windowHeight} ononline={() => (online = true)} onoffline={() => (online = false)} />

{#if step && !hidden}
  <div
    class="ring"
    class:nowhere={!target}
    class:clear={step.aside}
    style:left={`${target?.left ?? windowWidth / 2}px`}
    style:top={`${target?.top ?? windowHeight / 2}px`}
    style:width={`${target?.width ?? 0}px`}
    style:height={`${target?.height ?? 0}px`}
    aria-hidden="true"
  ></div>
  <div
    class="card"
    role="dialog"
    aria-label={`Tour, step ${at + 1} of ${steps.length}`}
    aria-describedby="tour-text"
    tabindex="-1"
    style:left={`${spot.left}px`}
    style:top={`${spot.top}px`}
    bind:this={dialog}
    onkeydown={onKey}
  >
    <p id="tour-text" aria-live="polite">{step.text}</p>
    {#if step.id === "search" && step.aside}
      <p class="tip">{online ? "Nothing coming up? Press Next and try later." : "You're offline. Press Next and try this later."}</p>
    {:else if step.tip}
      <p class="tip">{step.tip}</p>
    {/if}
    <div class="foot">
      <span class="count tabular">{at + 1} of {steps.length}</span>
      {#if !last}<button class="skip" onclick={endTour}>Skip</button>{/if}
      {#if at > 0}<button class="ghost" onclick={back}>Back</button>{/if}
      <button class="primary" onclick={next}>{last ? "Done" : "Next"}</button>
    </div>
  </div>
{/if}

<style>
  /* The hole in the dimming: its shadow is the dimming. */
  .ring {
    position: fixed;
    /* Under the menus (10) and dialogs, so what's tried opens over it. */
    z-index: 8;
    pointer-events: none;
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-spot);
    transition:
      left var(--duration-normal) var(--ease),
      top var(--duration-normal) var(--ease),
      width var(--duration-normal) var(--ease),
      height var(--duration-normal) var(--ease);
  }
  .ring.clear {
    box-shadow: none;
  }
  /* The outline breathes on its own, so the eye finds it. */
  .ring::after {
    content: "";
    position: absolute;
    inset: 0;
    border: var(--tour-ring) solid var(--color-primary-bg);
    border-radius: inherit;
    animation: breathe var(--duration-breathe) var(--ease) infinite alternate;
  }
  .ring.nowhere::after {
    display: none;
  }
  @keyframes breathe {
    from {
      opacity: 0.45;
    }
    to {
      opacity: 1;
    }
  }
  .card {
    position: fixed;
    /* Under the menus (10) and dialogs, so what's tried opens over it. */
    z-index: 8;
    width: var(--tour-width);
    max-width: calc(100% - var(--space-6));
    padding: var(--space-5);
    background: var(--color-surface-raised);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-float);
    transition:
      left var(--duration-normal) var(--ease),
      top var(--duration-normal) var(--ease);
  }
  .card:focus {
    outline: none;
  }
  p {
    margin: 0 0 var(--space-5);
    font-weight: var(--font-weight-medium);
  }
  .tip {
    margin-top: calc(-1 * var(--space-3));
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-regular);
    color: var(--color-text-secondary);
  }
  .foot {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }
  .count {
    flex: 1;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  button {
    flex: none;
    height: var(--pill-height);
    padding: 0 var(--space-5);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: transparent;
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
  }
  .ghost:hover {
    background: var(--color-surface-hover);
  }
  .skip {
    padding: 0 var(--space-3);
    border: none;
    color: var(--color-text-secondary);
  }
  .skip:hover {
    color: var(--color-text);
    text-decoration: underline;
  }
  .primary {
    border-color: var(--color-primary-bg);
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
    font-weight: var(--font-weight-bold);
  }
  .primary:hover {
    background: var(--color-primary-bg-hover);
  }
  @media (prefers-reduced-motion: reduce) {
    .ring,
    .card {
      transition: none;
    }
    .ring::after {
      animation: none;
    }
  }
</style>
