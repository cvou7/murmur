<script lang="ts">
  // The one slider in Murmur, the volume's look: a thin filled track, a round
  // thumb, and the value in its own unit over the thumb while the pointer or
  // the keyboard is on it, or it's being dragged.
  import type { HTMLInputAttributes } from "svelte/elements";

  let {
    value,
    min = 0,
    max = 100,
    step = 1,
    text = "",
    from,
    fill = value,
    vertical = false,
    quiet = false,
    el = $bindable(),
    class: name = "",
    onpointerdown,
    ...rest
  }: Omit<HTMLInputAttributes, "value" | "min" | "max" | "step" | "type"> & {
    value: number;
    min?: number;
    max?: number;
    step?: number | "any";
    /** The value with its unit, as shown and read out. Empty: no label. */
    text?: string;
    /** Where the filled part starts: the middle, for a value that goes both ways. */
    from?: number;
    /** Where it ends, when that isn't where the thumb is (a muted volume). */
    fill?: number;
    vertical?: boolean;
    /** The value is already written beside it: no label over the thumb. */
    quiet?: boolean;
    el?: HTMLInputElement;
  } = $props();

  const share = (v: number) => (max > min ? Math.min(1, Math.max(0, (v - min) / (max - min))) : 0);
  const start = $derived(from === undefined ? 0 : share(from));
  const end = $derived(share(fill));
  // A drag that wanders off the slider keeps the label showing.
  let dragging = $state(false);
</script>

<svelte:window onpointerup={() => (dragging = false)} onpointercancel={() => (dragging = false)} />

<span class="slider {name}" class:vertical class:dragging style:--at={share(value)} style:--start={Math.min(start, end)} style:--end={Math.max(start, end)} style:--from={from === undefined ? "0%" : null}>
  <input
    bind:this={el}
    type="range"
    {min}
    {max}
    {step}
    {value}
    aria-valuetext={text || undefined}
    onpointerdown={(e) => {
      dragging = true;
      onpointerdown?.(e);
    }}
    {...rest}
  />
  {#if text && !quiet}<span class="tip tabular" aria-hidden="true">{text}</span>{/if}
</span>

<style>
  .slider {
    --thumb: var(--slider-thumb-size, var(--space-4));
    --way: to right;
    --from: calc(var(--thumb) / 2 + (100% - var(--thumb)) * var(--start));
    position: relative;
    display: inline-flex;
    align-items: center;
    width: var(--slider-length, 100%);
    min-width: 0;
  }
  input {
    width: 100%;
    height: var(--slider-thickness, var(--progress-height));
    margin: 0;
    appearance: none;
    border-radius: var(--radius-pill);
    /* The thumb's middle stops half its width short of each end; so does the fill. */
    background: var(
      --slider-track,
      linear-gradient(
        var(--way),
        var(--color-volume-track) var(--from),
        var(--color-progress-fill) 0 calc(var(--thumb) / 2 + (100% - var(--thumb)) * var(--end)),
        var(--color-volume-track) 0
      )
    );
    cursor: pointer;
  }
  input:disabled {
    cursor: default;
  }
  input::-webkit-slider-thumb {
    appearance: none;
    width: var(--thumb);
    height: var(--thumb);
    border-radius: var(--radius-pill);
    background: var(--slider-thumb, var(--color-text));
    box-shadow: var(--slider-thumb-shadow, none);
  }
  /* Upright, the most at the top. */
  .vertical {
    --way: to top;
    flex-direction: column;
    justify-content: center;
    width: auto;
    height: var(--slider-length);
  }
  .vertical input {
    writing-mode: vertical-lr;
    direction: rtl;
    width: var(--slider-thickness, var(--progress-height));
    height: 100%;
    margin: 0;
  }
  /* The same small label as the time over the waveform. Not there at all until
     wanted, so it can't make a popup scroll sideways. */
  .tip {
    display: none;
    position: absolute;
    bottom: calc(100% + var(--space-3));
    left: calc(var(--thumb) / 2 + (100% - var(--thumb)) * var(--at));
    transform: translateX(-50%);
    padding: var(--border-width) var(--space-2);
    border-radius: var(--radius-sm);
    background: var(--color-surface-raised);
    box-shadow: var(--shadow-float);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
    white-space: nowrap;
    pointer-events: none;
    z-index: 5;
  }
  .vertical .tip {
    left: 50%;
    bottom: calc(var(--thumb) + (100% - var(--thumb)) * var(--at) + var(--space-3));
  }
  .slider:hover .tip,
  .slider.dragging .tip,
  input:focus-visible + .tip {
    display: block;
  }
</style>
