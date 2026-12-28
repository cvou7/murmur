<script lang="ts">
  // The equalizer's preset picker and ten bands, shared by Settings > Sound and
  // the player bar's Sound popup.
  import RowMenu, { type MenuEntry } from "./RowMenu.svelte";
  import Slider from "./Slider.svelte";
  import { BANDS, MAX_GAIN, PRESETS, presetName, type SoundStore } from "../lib/sound.svelte";

  let { sound, compact = false }: { sound: SoundStore; compact?: boolean } = $props();

  let menu = $state<{ x: number; y: number } | null>(null);
  const preset = $derived(presetName(sound.eq));
  const items = $derived<MenuEntry[]>(
    PRESETS.map((p) => ({ label: p.label, checked: preset === p.label, run: () => void sound.set({ eq: p.gains.slice() }) })),
  );
  function open(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.bottom };
  }

  const db = (g: number) => `${g > 0 ? "+" : ""}${g}`;
</script>

<button class="pick" aria-haspopup="menu" aria-label={`Preset: ${preset}`} onclick={open}>
  <span>{preset}</span>
  <span class="chev" aria-hidden="true">⌄</span>
</button>
{#if compact}<span class="unit">dB</span>{/if}
<div class="bands" class:compact>
  {#each BANDS as band, i (band)}
    <label class="band">
      <span class="gain tabular">{db(sound.eq[i])}{compact ? "" : " dB"}</span>
      <Slider
        vertical
        min={-MAX_GAIN}
        max={MAX_GAIN}
        from={0}
        text={`${db(sound.eq[i])} dB`}
        aria-label={`${band} Hz`}
        value={sound.eq[i]}
        oninput={(e) => ((sound.holding = true), (sound.eq[i] = Number(e.currentTarget.value)))}
        onchange={() => void sound.set({ eq: [...sound.eq] })}
      />
      <span class="hz">{band}</span>
    </label>
  {/each}
</div>

{#if menu}
  <RowMenu x={menu.x} y={menu.y} {items} onClose={() => (menu = null)} />
{/if}

<style>
  .bands {
    display: flex;
    justify-content: space-between;
    width: 100%;
    max-width: var(--sound-width);
    margin-top: var(--space-4);
  }
  /* The popup's bands are too close to say it on each. */
  .unit {
    margin-left: var(--space-3);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
  }
  .gain {
    white-space: nowrap;
  }
  .band {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
    /* Fixed: "-12" is wider than "0", which would push the other sliders about. */
    width: var(--space-6);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
  }
  .band :global(.slider) {
    --slider-length: var(--band-height);
  }
  .compact .band :global(.slider) {
    --slider-length: var(--band-height-compact);
  }
</style>
