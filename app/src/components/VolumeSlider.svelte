<script lang="ts">
  // The volume slider, with its percentage over the thumb while the pointer or
  // the keyboard is on it, or it's being dragged.
  let {
    volume,
    muted,
    onSet,
  }: {
    volume: number;
    muted: boolean;
    onSet: (volume: number) => void;
  } = $props();

  const level = $derived(muted ? 0 : volume);
  // A drag that wanders off the slider keeps the number showing.
  let dragging = $state(false);
</script>

<svelte:window onpointerup={() => (dragging = false)} onpointercancel={() => (dragging = false)} />

<span class="volume-wrap" class:dragging>
  <input
    class="volume"
    type="range"
    min="0"
    max="100"
    step="1"
    aria-label="Volume"
    aria-valuetext={muted ? "Muted" : `${volume}%`}
    value={volume}
    style:--fill={`${level}%`}
    onpointerdown={() => (dragging = true)}
    oninput={(e) => onSet(Number(e.currentTarget.value))}
  />
  <span class="tip tabular" style:--at={volume / 100} aria-hidden="true">{muted ? "Muted" : `${volume}%`}</span>
</span>

<style>
  .volume-wrap {
    position: relative;
    display: flex;
    align-items: center;
    flex: none;
  }
  .volume {
    width: var(--volume-width);
    height: var(--progress-height);
    margin: 0;
    appearance: none;
    border-radius: var(--radius-pill);
    background: linear-gradient(
      to right,
      var(--color-progress-fill) var(--fill),
      var(--color-volume-track) var(--fill)
    );
    cursor: pointer;
  }
  .volume::-webkit-slider-thumb {
    appearance: none;
    width: var(--space-4);
    height: var(--space-4);
    border-radius: var(--radius-pill);
    background: var(--color-text);
  }
  /* The same small label as the time over the waveform. */
  .tip {
    position: absolute;
    bottom: calc(100% + var(--space-3));
    /* Over the middle of the thumb, which stops half its width short of each end. */
    left: calc(var(--space-4) / 2 + (100% - var(--space-4)) * var(--at));
    transform: translateX(-50%);
    padding: var(--border-width) var(--space-2);
    border-radius: var(--radius-sm);
    background: var(--color-surface-raised);
    box-shadow: var(--shadow-float);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
    white-space: nowrap;
    pointer-events: none;
    visibility: hidden;
    z-index: 5;
  }
  .volume-wrap:hover .tip,
  .volume-wrap.dragging .tip,
  .volume:focus-visible + .tip {
    visibility: visible;
  }
</style>
