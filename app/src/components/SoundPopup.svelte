<script lang="ts">
  // The quick Sound popup over the player bar: the equalizer, speed and
  // crossfade, without leaving what you're doing. The rest (volume
  // normalizing) stays in Settings > Sound, one click from here.
  import { onMount, tick } from "svelte";
  import EqControls from "./EqControls.svelte";
  import Said from "./Said.svelte";
  import Slider from "./Slider.svelte";
  import Switch from "./Switch.svelte";
  import { SPEEDS, speedLabel, type SoundStore } from "../lib/sound.svelte";

  let {
    sound,
    anchor,
    onAll,
    onClose,
  }: {
    sound: SoundStore;
    /** What opened it: it opens beside this, and a click on it is left to it. */
    anchor: HTMLElement;
    /** Opens Settings > Sound. */
    onAll: () => void;
    onClose: () => void;
  } = $props();

  let root: HTMLDivElement | undefined = $state();
  let place = $state<{ left: number; bottom?: number; top?: number; max: number } | null>(null);

  function position() {
    if (!root) return;
    // The button can be gone (More, after the layout changes): then it stays
    // where it was.
    if (!anchor.isConnected) return;
    const a = anchor.getBoundingClientRect();
    const gap = 8;
    const width = root.offsetWidth;
    const left = Math.max(gap, Math.min(a.right - width, window.innerWidth - width - gap));
    // Above the player bar; below it when the bar was moved to the top.
    const above = a.top - gap * 2;
    const below = window.innerHeight - a.bottom - gap * 2;
    place = above >= below ? { left, bottom: window.innerHeight - a.top + gap, max: above } : { left, top: a.bottom + gap, max: below };
  }

  onMount(() => {
    void sound.load();
    position();
    void tick().then(() => root?.focus({ preventScroll: true }));
  });

  function inside(t: EventTarget | null) {
    // The preset list is a menu of its own, drawn inside this.
    // The player bar's Sound button toggles this itself, whatever opened it.
    if (t instanceof Element && t.closest("[data-sound-button]")) return true;
    return t instanceof Node && (root?.contains(t) || anchor.contains(t));
  }

  function keydown(e: KeyboardEvent) {
    // Escape closes the preset list first, then this; nothing under it.
    if (e.key !== "Escape" || root?.querySelector("[role='menu']")) return;
    e.preventDefault();
    e.stopPropagation();
    // Read first: closing takes the prop away.
    const back = anchor;
    onClose();
    back.focus({ preventScroll: true });
  }
</script>

<svelte:window onpointerdown={(e) => !inside(e.target) && onClose()} onkeydowncapture={keydown} onresize={position} />

<div
  class="pop"
  class:placed={place}
  bind:this={root}
  role="dialog"
  aria-label="Sound"
  tabindex="-1"
  style:left={place ? `${place.left}px` : null}
  style:top={place?.top != null ? `${place.top}px` : null}
  style:bottom={place?.bottom != null ? `${place.bottom}px` : null}
>
  <div class="body" style:max-height={place ? `${place.max}px` : null}>
    <section>
      <Switch checked={sound.eqOn} onchange={(on) => void sound.set({ eq_on: on })}>
        <span class="name">Equalizer</span>
      </Switch>
      {#if sound.eqOn}
        <div class="eq"><EqControls {sound} compact /></div>
      {/if}
    </section>

    <section>
      <div class="head">
        <span class="name" id="pop-speed">Speed</span>
        <span class="value tabular">{sound.speed === 1 ? "Normal" : speedLabel(sound.speed)}</span>
      </div>
      <div class="speeds">
        {#each SPEEDS as s (s)}
          <button class={sound.speed === s ? "primary" : "ghost"} aria-pressed={sound.speed === s} onclick={() => void sound.set({ speed: s })}>
            {s === 1 ? "Normal" : speedLabel(s)}
          </button>
        {/each}
      </div>
      <Slider
        class="wide"
        min={0.5}
        max={2}
        step={0.05}
        text={speedLabel(sound.speed)}
        aria-labelledby="pop-speed"
        value={sound.speed}
        oninput={(e) => ((sound.holding = true), (sound.speed = Number(e.currentTarget.value)))}
        onchange={(e) => void sound.set({ speed: Number(e.currentTarget.value) })}
      />
      <!-- Only says something at another speed. -->
      {#if sound.speed !== 1}
        <Switch checked={sound.keepPitch} onchange={(on) => void sound.set({ keep_pitch: on })}>Preserve pitch</Switch>
      {/if}
    </section>

    <section>
      <div class="head">
        <Switch checked={sound.crossfade} onchange={(on) => void sound.set({ crossfade: on })}>
          <span class="name">Crossfade</span>
        </Switch>
        {#if sound.crossfade}
          <span class="value tabular">{sound.crossfadeSecs} {sound.crossfadeSecs === 1 ? "second" : "seconds"}</span>
        {/if}
      </div>
      {#if sound.crossfade}
        <Slider
          class="wide"
          min={1}
          max={12}
          text={`${sound.crossfadeSecs} s`}
          aria-label="Fade length"
          value={sound.crossfadeSecs}
          oninput={(e) => ((sound.holding = true), (sound.crossfadeSecs = Number(e.currentTarget.value)))}
          onchange={(e) => void sound.set({ crossfade_secs: Number(e.currentTarget.value) })}
        />
      {/if}
    </section>

    {#if sound.error}<p class="error" role="alert"><Said text={sound.error} /></p>{/if}
    <button class="all" onclick={onAll}>All sound settings</button>
  </div>
</div>

<style>
  .pop {
    position: fixed;
    z-index: 9;
    width: var(--sound-popup-width);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-float);
    outline: none;
    visibility: hidden;
  }
  /* The fill is a layer behind: a blur on the popup itself would pin the
     preset list to it. */
  .pop::before {
    content: "";
    position: absolute;
    inset: 0;
    z-index: -1;
    border-radius: inherit;
    background: var(--color-float);
    backdrop-filter: var(--float-filter);
  }
  .pop.placed {
    visibility: visible;
  }
  .body {
    display: flex;
    flex-direction: column;
    overflow-y: auto;
    padding: var(--space-3) var(--space-5);
  }
  section {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--space-3);
    padding: var(--space-4) 0;
    border-bottom: var(--border-width) solid var(--color-border);
  }
  .head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    width: 100%;
  }
  .name {
    color: var(--color-text);
    font-weight: var(--font-weight-medium);
  }
  .value {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .eq {
    width: 100%;
  }
  .speeds {
    display: flex;
    gap: var(--space-2);
    width: 100%;
  }
  /* The same pills as Settings (screens/settings.css). */
  .speeds button,
  .eq :global(.pick) {
    height: var(--button-height);
    padding: 0 var(--space-4);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: transparent;
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
  }
  .speeds button {
    flex: 1;
  }
  .speeds .ghost:hover,
  .eq :global(.pick:hover) {
    background: var(--color-surface-hover);
  }
  .speeds .primary {
    border-color: var(--color-primary-bg);
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .eq :global(.pick) {
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
  }
  .all {
    align-self: flex-start;
    margin: var(--space-3) 0;
    padding: 0;
    border: none;
    background: none;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .all:hover {
    color: var(--color-text);
  }
</style>
