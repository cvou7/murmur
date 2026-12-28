<script lang="ts">
  // The volume slider: the shared slider with its percentage, or "Muted".
  import Slider from "./Slider.svelte";

  let {
    volume,
    muted,
    onSet,
  }: {
    volume: number;
    muted: boolean;
    onSet: (volume: number) => void;
  } = $props();
</script>

<Slider
  class="volume"
  value={volume}
  fill={muted ? 0 : volume}
  text={muted ? "Muted" : `${volume}%`}
  aria-label="Volume"
  oninput={(e) => onSet(Number(e.currentTarget.value))}
/>

<style>
  :global(.slider.volume) {
    --slider-length: var(--volume-width);
    flex: none;
  }
</style>
