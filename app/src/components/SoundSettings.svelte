<script lang="ts">
  // Settings > Sound: equalizer, speed and loudness, all off until
  // turned on. Sliders send when let go, so the sound doesn't stutter.
  import Said from "./Said.svelte";
  import { onMount } from "svelte";
  import EqControls from "./EqControls.svelte";
  import Slider from "./Slider.svelte";
  import Switch from "./Switch.svelte";
  import { SPEEDS, USUAL_TARGET, speedLabel, useSound } from "../lib/sound.svelte";
  import type { View } from "../lib/view.svelte";

  let { view }: { view?: View } = $props();
  const sound = useSound();

  let section: HTMLElement | undefined = $state();
  const targetNote = $derived(
    !sound || sound.target === USUAL_TARGET ? "the usual" : sound.target > USUAL_TARGET ? "louder than usual" : "quieter than usual",
  );

  onMount(() => {
    void sound?.load().then(() => {
      // Opened from the player's Sound popup: show this part.
      if (!view?.showSound) return;
      view.showSound = false;
      section?.scrollIntoView?.({ block: "start" });
    });
  });
</script>

{#if sound}
  <section aria-labelledby="sound-heading" bind:this={section}>
    <h3 id="sound-heading">Sound</h3>
    <p class="hint">Your files stay as they are.</p>

    <div class="toggle-row">
      <Switch checked={sound.crossfade} onchange={(on) => void sound.set({ crossfade: on })}>
        <span class="label">Crossfade</span>
        <span class="detail">The next song fades in as this one fades out. Gapless albums stay gapless.</span>
      </Switch>
    </div>
    {#if sound.crossfade}
      <div class="setting">
        <label class="label" for="sound-crossfade">Fade length</label>
        <span class="detail tabular">{sound.crossfadeSecs} {sound.crossfadeSecs === 1 ? "second" : "seconds"}.</span>
        <Slider
          id="sound-crossfade"
          class="wide"
          min={1}
          max={12}
          text={`${sound.crossfadeSecs} s`}
          value={sound.crossfadeSecs}
          oninput={(e) => ((sound.holding = true), (sound.crossfadeSecs = Number(e.currentTarget.value)))}
          onchange={(e) => void sound.set({ crossfade_secs: Number(e.currentTarget.value) })}
        />
      </div>
    {/if}
    <div class="toggle-row">
      <Switch checked={sound.normalizing} onchange={(on) => void sound.set({ normalize: on })}>
        <span class="label" data-words="loudness">Normalize volume</span>
        <span class="detail">Quiet and loud songs play at about the same level.</span>
      </Switch>
    </div>
    {#if sound.normalizing}
      <div class="setting">
        <label class="label" for="sound-target">Your loudness target</label>
        <span class="detail tabular">{sound.target} LUFS, {targetNote}.</span>
        <Slider
          id="sound-target"
          class="wide"
          min={-23}
          max={-9}
          text={`${sound.target} LUFS`}
          value={sound.target}
          oninput={(e) => ((sound.holding = true), (sound.target = Number(e.currentTarget.value)))}
          onchange={(e) => void sound.set({ target_lufs: Number(e.currentTarget.value) })}
        />
        {#if sound.target !== USUAL_TARGET}
          <div class="actions">
            <button class="ghost" onclick={() => void sound.set({ target_lufs: USUAL_TARGET })}>Use the usual</button>
          </div>
        {/if}
      </div>
    {/if}
    <div class="toggle-row">
      <Switch checked={sound.eqOn} onchange={(on) => void sound.set({ eq_on: on })}>
        <span class="label" data-words="eq bass treble">Equalizer</span>
        <span class="detail">Turn parts of the sound up or down.</span>
      </Switch>
    </div>
    {#if sound.eqOn}
      <div class="setting">
        <EqControls {sound} />
      </div>
    {/if}

    <details class="advanced">
      <summary>Advanced</summary>
    <div class="setting">
      <label class="label" for="sound-speed">Playback speed</label>
      <span class="detail">{sound.speed === 1 ? "Normal speed." : `Playing at ${speedLabel(sound.speed)}.`}</span>
      <div class="actions">
        {#each SPEEDS as s (s)}
          <button class={sound.speed === s ? "primary" : "ghost"} aria-pressed={sound.speed === s} onclick={() => void sound.set({ speed: s })}>
            {s === 1 ? "Normal" : speedLabel(s)}
          </button>
        {/each}
      </div>
      <Slider
        id="sound-speed"
        class="wide"
        min={0.5}
        max={2}
        step={0.05}
        text={speedLabel(sound.speed)}
        value={sound.speed}
        oninput={(e) => ((sound.holding = true), (sound.speed = Number(e.currentTarget.value)))}
        onchange={(e) => void sound.set({ speed: Number(e.currentTarget.value) })}
      />
    </div>
    <div class="toggle-row">
      <Switch checked={sound.keepPitch} onchange={(on) => void sound.set({ keep_pitch: on })}>
        <span class="label">Preserve pitch</span>
        <span class="detail">Off, a faster song sounds higher and a slower one deeper.</span>
      </Switch>
    </div>

    </details>
    {#if sound.error}<p class="error" role="alert"><Said text={sound.error} /></p>{/if}
  </section>
{/if}

<style>
  .setting :global(.wide) {
    max-width: var(--sound-width);
    margin-top: var(--space-3);
  }
</style>
