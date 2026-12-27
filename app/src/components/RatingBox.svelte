<script lang="ts">
  // A song's rating: the number, or a faint "–" when unrated.
  // Click it and type a number from 0 to 10 (7.4, or 7,4) into an empty
  // box (the dash is gone while editing), Enter saves,
  // Escape leaves it as it was and an empty box clears it. While the box is
  // open the mouse wheel moves the number by 0.1. Where `wheel` is set (the
  // player bar) the wheel nudges it without opening it; lists leave that
  // off, so scrolling a list never changes a rating by accident.
  import { formatRating, nudge, parseRating } from "../lib/ratings.svelte";

  let {
    value,
    onSave,
    label,
    wheel = false,
    editing = $bindable(false),
    autoOpen = false,
    onDone,
    quiet = false,
  }: {
    value: number | null;
    onSave: (v: number | null) => void;
    /** What the song is, for screen readers ("Rating for Song"). */
    label: string;
    wheel?: boolean;
    editing?: boolean;
    /** Opens as a box straight away (the menu's "Rate…"). */
    autoOpen?: boolean;
    /** The box closed, saved or not. */
    onDone?: () => void;
    /** Unrated reads as a faint "Rate" instead of "–" (the player bar). */
    quiet?: boolean;
  } = $props();

  let text = $state("");
  let bad = $state(false);
  let input: HTMLInputElement | undefined = $state();
  /** A wheel nudge not saved yet, shown meanwhile. */
  let pending = $state<number | null | undefined>(undefined);
  let timer: ReturnType<typeof setTimeout> | undefined;

  const shown = $derived(pending !== undefined ? pending : value);

  // svelte-ignore state_referenced_locally
  if (autoOpen) editing = true;

  $effect(() => {
    if (!editing) return;
    text = formatRating(value);
    bad = false;
    queueMicrotask(() => {
      input?.focus({ preventScroll: true });
      input?.select();
    });
  });

  /** A row that can be dragged (playlists, folders, Songs) would be picked up
   *  by a mouse drag meant to select the number, so it stays put while the
   *  box is open. */
  function holdRow(node: HTMLElement) {
    const row = node.closest('[draggable="true"]');
    row?.setAttribute("draggable", "false");
    return { destroy: () => row?.setAttribute("draggable", "true") };
  }

  function close() {
    editing = false;
    onDone?.();
  }

  function commit() {
    if (!editing) return;
    const v = parseRating(text);
    if (v === undefined) {
      bad = true;
      return;
    }
    if (v !== value) onSave(v);
    close();
  }

  function keydown(e: KeyboardEvent) {
    // The list and the player never see keys typed here.
    e.stopPropagation();
    if (e.key === "Enter") {
      e.preventDefault();
      commit();
    } else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      step((e.key === "ArrowUp" ? 1 : -1) * (e.shiftKey ? FAST : 1));
    }
  }

  /** Escape leaves the rating as it was, wherever the focus is: a number that
   *  couldn't be read keeps the box open after a click elsewhere. Heard
   *  first and kept here, so full view or a selection behind stays put. */
  function escape(e: KeyboardEvent) {
    if (!editing || e.key !== "Escape") return;
    e.preventDefault();
    e.stopPropagation();
    close();
  }

  function step(by: number) {
    const now = parseRating(text);
    text = formatRating(nudge(now === undefined ? value : now, by));
    bad = false;
  }

  /** Steps of 0.1 that Shift moves at a time: a whole point. */
  const FAST = 10;

  /** One wheel notch as steps: up is more, Shift a whole point. Windows turns
   *  Shift+wheel into a sideways scroll, so that counts too. */
  function notch(e: WheelEvent): number {
    const d = e.deltaY || e.deltaX;
    if (!d) return 0;
    return (d < 0 ? 1 : -1) * (e.shiftKey ? FAST : 1);
  }

  function wheelOnBox(e: WheelEvent) {
    e.preventDefault();
    const n = notch(e);
    if (n) step(n);
  }

  function wheelOnValue(e: WheelEvent) {
    if (!wheel) return;
    e.preventDefault();
    const n = notch(e);
    if (!n) return;
    // Just taken down to unrated by the wheel: back up starts at 0.1.
    pending = pending === null && n > 0 ? nudge(0, n) : nudge(shown, n);
    clearTimeout(timer);
    // Saved once the wheel rests, not on every notch.
    timer = setTimeout(() => {
      const v = pending;
      pending = undefined;
      if (v !== undefined && v !== value) onSave(v);
    }, 600);
  }

  $effect(() => () => clearTimeout(timer));
</script>

<svelte:window onkeydowncapture={escape} />

{#if editing}
  <input
    class="box tabular"
    class:bad
    use:holdRow
    bind:this={input}
    bind:value={text}
    inputmode="decimal"
    maxlength="4"
    aria-label={`${label}, 0 to 10`}
    title="0 to 10 · Enter saves · Esc cancels · empty clears"
    onkeydown={keydown}
    oninput={() => (bad = false)}
    onwheel={wheelOnBox}
    onblur={commit}
    onclick={(e) => e.stopPropagation()}
    ondblclick={(e) => e.stopPropagation()}
  />
{:else}
  <button
    class="value tabular"
    class:unrated={shown == null}
    title={shown == null ? "Rate" : `Rated ${formatRating(shown)} · click to change`}
    aria-label={shown == null ? `Rate ${label}` : `${label}: rated ${formatRating(shown)}. Change rating`}
    onclick={(e) => {
      e.stopPropagation();
      editing = true;
    }}
    ondblclick={(e) => e.stopPropagation()}
    onwheel={wheelOnValue}
  >
    {shown == null ? (quiet ? "Rate" : "–") : formatRating(shown)}
  </button>
{/if}

<style>
  /* The box takes the number's room exactly, so nothing moves. Its outline is
     drawn inside that room, close around the number, so it doesn't look to
     have grown. */
  .value,
  .box {
    width: var(--rating-width);
    height: var(--control-size);
    padding: 0 var(--space-2);
    border: none;
    background: none;
    font: inherit;
    font-size: var(--font-size-sm);
    text-align: center;
  }
  .value {
    color: var(--color-text-secondary);
    cursor: pointer;
    transition: color var(--duration-fast) var(--ease);
  }
  .value.unrated {
    color: var(--color-text-tertiary);
  }
  .value:hover {
    color: var(--color-text);
  }
  .box {
    --width: 5ch;
    width: var(--width);
    height: calc(var(--control-size) - 2 * var(--space-2));
    margin: var(--space-2) calc((var(--rating-width) - var(--width)) / 2);
    padding: 0;
    border: var(--border-width) solid var(--color-text-secondary);
    border-radius: var(--radius-sm);
    color: var(--color-text);
    outline: none;
  }
  /* The number opens selected: a soft gray, not the system's blue. */
  .box::selection {
    background: var(--color-text-selection);
    color: var(--color-text);
  }
  .box.bad {
    border-color: var(--color-danger);
  }
</style>
