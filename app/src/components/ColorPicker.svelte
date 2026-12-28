<script lang="ts">
  // Murmur's own color picker: a square for how vivid and how bright, a strip
  // for the hue, and the color in writing. Everything applies as it moves.
  import { fromHsv, hex, parseColor, toHsv } from "../lib/color";
  import Slider from "./Slider.svelte";

  let {
    color,
    label,
    x,
    y,
    shown = null,
    note = "",
    onPick,
    onClose,
  }: {
    color: string;
    label: string;
    /** Where its corner goes, in the window. */
    x: number;
    y: number;
    /** The color the app shows instead, when text couldn't be read on the picked one. */
    shown?: string | null;
    note?: string;
    onPick: (color: string) => void;
    onClose: () => void;
  } = $props();

  // Its own, not worked out from the color each time: black and grey have no hue to read back.
  // svelte-ignore state_referenced_locally
  let [hue, vivid, bright] = $state(toHsv(parseColor(color) ?? [0, 0, 0]));
  // svelte-ignore state_referenced_locally
  let typed = $state(color.toUpperCase());

  let box: HTMLDivElement | undefined = $state();
  let square: HTMLDivElement | undefined = $state();
  let place = $state<{ left: number; top: number } | null>(null);
  $effect(() => {
    // Kept inside the window, also when the note makes it taller.
    void shown;
    const r = box?.getBoundingClientRect();
    place = {
      left: Math.max(0, Math.min(x, window.innerWidth - (r?.width ?? 0))),
      top: Math.max(0, Math.min(y, window.innerHeight - (r?.height ?? 0))),
    };
  });
  $effect(() => square?.focus({ preventScroll: true }));

  function pick() {
    const c = hex(fromHsv(hue, vivid, bright));
    typed = c.toUpperCase();
    onPick(c);
  }

  const within = (v: number) => Math.min(1, Math.max(0, v));
  function drag(e: PointerEvent) {
    if (e.type === "pointerdown") {
      if (e.button !== 0) return;
      square!.setPointerCapture?.(e.pointerId);
    } else if (!square!.hasPointerCapture?.(e.pointerId)) return;
    const r = square!.getBoundingClientRect();
    vivid = within((e.clientX - r.left) / r.width);
    bright = within(1 - (e.clientY - r.top) / r.height);
    pick();
  }
  function nudge(e: KeyboardEvent) {
    const by = e.shiftKey ? 0.1 : 0.01;
    if (e.key === "ArrowLeft") vivid = within(vivid - by);
    else if (e.key === "ArrowRight") vivid = within(vivid + by);
    else if (e.key === "ArrowUp") bright = within(bright + by);
    else if (e.key === "ArrowDown") bright = within(bright - by);
    else return;
    e.preventDefault();
    pick();
  }
  function type(text: string) {
    typed = text;
    const c = /^\s*#?[0-9a-f]{6}\s*$/i.test(text) ? parseColor(text) : null;
    if (!c) return;
    [hue, vivid, bright] = toHsv(c);
    onPick(hex(c));
  }
</script>

<svelte:window
  onpointerdowncapture={(e) => {
    if (!box?.contains(e.target as Node)) onClose();
  }}
  onresize={onClose}
/>

<div
  class="picker"
  role="dialog"
  tabindex="-1"
  aria-label={label}
  bind:this={box}
  style:left={`${place?.left ?? x}px`}
  style:top={`${place?.top ?? y}px`}
  onkeydown={(e) => {
    if (e.key !== "Escape") return;
    e.stopPropagation();
    onClose();
  }}
>
  <div
    class="square"
    role="slider"
    tabindex="0"
    aria-label="Vividness and brightness"
    aria-valuenow={Math.round(bright * 100)}
    aria-valuetext={typed}
    bind:this={square}
    style:background-color={hex(fromHsv(hue, 1, 1))}
    onpointerdown={drag}
    onpointermove={drag}
    onkeydown={nudge}
  >
    <span class="dot" style:left={`${vivid * 100}%`} style:top={`${(1 - bright) * 100}%`} style:background={hex(fromHsv(hue, vivid, bright))}></span>
  </div>
  <Slider
    class="hue"
    max={359}
    text={`${Math.round(hue)}°`}
    aria-label="Hue"
    value={hue}
    style={`--slider-thumb: ${hex(fromHsv(hue, 1, 1))}`}
    oninput={(e) => {
      hue = Number(e.currentTarget.value);
      pick();
    }}
  />
  <div class="written">
    <span class="swatch" style:background={hex(fromHsv(hue, vivid, bright))}></span>
    <input class="hex" type="text" aria-label="Color code" spellcheck="false" maxlength="7" value={typed} oninput={(e) => type(e.currentTarget.value)} onblur={() => (typed = hex(fromHsv(hue, vivid, bright)).toUpperCase())} />
  </div>
  {#if shown}
    <p class="note" role="status">
      <span class="two" aria-hidden="true"><i style:background={hex(fromHsv(hue, vivid, bright))}></i><i style:background={shown}></i></span>
      {note}
    </p>
  {/if}
</div>

<style>
  .picker {
    position: fixed;
    z-index: 11;
    width: var(--picker-width);
    padding: var(--space-4);
    background: var(--color-float);
    backdrop-filter: var(--float-filter);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-float);
    font-size: var(--font-size-sm);
  }
  .square {
    position: relative;
    height: var(--picker-height);
    border-radius: var(--radius-sm);
    background-image: var(--picker-shades);
    cursor: crosshair;
    touch-action: none;
  }
  .dot {
    position: absolute;
    width: var(--picker-dot);
    height: var(--picker-dot);
    margin: calc(var(--picker-dot) / -2);
    border-radius: 50%;
    box-shadow: var(--picker-ring);
    pointer-events: none;
  }
  .picker :global(.hue) {
    --slider-thickness: var(--picker-strip);
    --slider-thumb-size: var(--picker-dot);
    --slider-thumb-shadow: var(--picker-ring);
    --slider-track: var(--picker-hues);
    margin: var(--space-3) 0;
  }
  .written {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }
  .swatch {
    flex: none;
    width: var(--control-size);
    height: var(--control-size);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-sm);
  }
  .hex {
    flex: 1;
    min-width: 0;
    height: var(--control-size);
    padding: 0 var(--space-4);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--color-text);
  }
  .note {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    margin: var(--space-4) 0 0;
    color: var(--color-text-secondary);
  }
  .two {
    flex: none;
    display: flex;
  }
  .two i {
    width: var(--icon-md);
    height: var(--icon-md);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: 50%;
  }
  .two i + i {
    margin-left: calc(-1 * var(--space-3));
  }
</style>
