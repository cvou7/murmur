<script lang="ts">
  // Settings > Sound: equalizer, speed and loudness, all off until
  // turned on. Sliders send when let go, so the sound doesn't stutter.
  import Said from "./Said.svelte";
  import { onMount } from "svelte";
  import RowMenu, { type MenuEntry } from "./RowMenu.svelte";
  import Switch from "./Switch.svelte";
  import { BANDS, MAX_GAIN, PRESETS, SPEEDS, USUAL_TARGET, presetName, speedLabel, useSound } from "../lib/sound.svelte";
  import type { View } from "../lib/view.svelte";

  let { view }: { view?: View } = $props();
  const sound = useSound();

  let section: HTMLElement | undefined = $state();
  let menu = $state<{ x: number; y: number } | null>(null);
  const preset = $derived(sound ? presetName(sound.eq) : "Flat");
  const items = $derived<MenuEntry[]>(
    PRESETS.map((p) => ({ label: p.label, checked: preset === p.label, run: () => void sound?.set({ eq: p.gains.slice() }) })),
  );
  function open(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.bottom };
  }

  const db = (g: number) => `${g > 0 ? "+" : ""}${g}`;
  const targetNote = $derived(
    !sound || sound.target === USUAL_TARGET ? "the usual" : sound.target > USUAL_TARGET ? "louder than usual" : "quieter than usual",
  );

  onMount(() => {
    void sound?.load().then(() => {
      // Opened from the player's "Sound…": show this part.
      if (!view?.showSound) return;
      view.showSound = false;
      section?.scrollIntoView?.({ block: "start" });
    });
  });
</script>

{#if sound}
  <section aria-labelledby="sound-heading" bind:this={section}>
    <h3 id="sound-heading">Sound</h3>
    <p class="hint">Changes how songs sound while they play. Your files stay as they are.</p>

    <div class="toggle-row">
      <Switch checked={sound.eqOn} onchange={(on) => void sound.set({ eq_on: on })}>
        <span class="label">Equalizer</span>
        <span class="detail">Turn parts of the sound up or down.</span>
      </Switch>
    </div>
    {#if sound.eqOn}
      <div class="setting">
        <button class="pick" aria-haspopup="menu" aria-label={`Preset: ${preset}`} onclick={open}>
          <span>{preset}</span>
          <span class="chev" aria-hidden="true">⌄</span>
        </button>
        <div class="bands">
          {#each BANDS as band, i (band)}
            <label class="band">
              <span class="gain tabular">{db(sound.eq[i])}</span>
              <input
                type="range"
                min={-MAX_GAIN}
                max={MAX_GAIN}
                step="1"
                aria-label={`${band} Hz`}
                value={sound.eq[i]}
                oninput={(e) => ((sound.holding = true), (sound.eq[i] = Number(e.currentTarget.value)))}
                onchange={() => void sound.set({ eq: [...sound.eq] })}
              />
              <span class="hz">{band}</span>
            </label>
          {/each}
        </div>
      </div>
    {/if}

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
      <input
        id="sound-speed"
        class="wide"
        type="range"
        min="0.5"
        max="2"
        step="0.05"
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

    <div class="toggle-row">
      <Switch checked={sound.normalizing} onchange={(on) => void sound.set({ normalize: on })}>
        <span class="label">Normalize volume</span>
        <span class="detail">Quiet and loud songs play at about the same level.</span>
      </Switch>
    </div>
    {#if sound.normalizing}
      <div class="setting">
        <label class="label" for="sound-target">Your loudness target</label>
        <span class="detail tabular">{sound.target} LUFS, {targetNote}.</span>
        <input
          id="sound-target"
          class="wide"
          type="range"
          min="-23"
          max="-9"
          step="1"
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
      <Switch checked={sound.crossfade} onchange={(on) => void sound.set({ crossfade: on })}>
        <span class="label">Crossfade</span>
        <span class="detail">The next song fades in as this one fades out. Album songs that run into each other are left as they are.</span>
      </Switch>
    </div>
    {#if sound.crossfade}
      <div class="setting">
        <label class="label" for="sound-crossfade">Fade length</label>
        <span class="detail tabular">{sound.crossfadeSecs} {sound.crossfadeSecs === 1 ? "second" : "seconds"}.</span>
        <input
          id="sound-crossfade"
          class="wide"
          type="range"
          min="1"
          max="12"
          step="1"
          value={sound.crossfadeSecs}
          oninput={(e) => ((sound.holding = true), (sound.crossfadeSecs = Number(e.currentTarget.value)))}
          onchange={(e) => void sound.set({ crossfade_secs: Number(e.currentTarget.value) })}
        />
      </div>
    {/if}
    {#if sound.error}<p class="error" role="alert"><Said text={sound.error} /></p>{/if}
  </section>
{/if}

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
  .band input {
    writing-mode: vertical-lr;
    direction: rtl;
    width: var(--band-width);
    height: var(--band-height);
    margin: 0;
    accent-color: var(--color-text-secondary);
  }
  .wide {
    width: 100%;
    max-width: var(--sound-width);
    margin-top: var(--space-3);
    accent-color: var(--color-text-secondary);
  }
</style>
