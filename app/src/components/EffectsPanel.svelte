<script lang="ts">
  // Full screen's React to music panel: the same settings as in
  // Settings, to hand while watching them. It keeps one size whatever is on;
  // what can't be used is dimmed, not taken away. Each strength is a small
  // cover that moves with the song, and resting on one tries it for real.
  import { onMount } from "svelte";
  import Switch from "./Switch.svelte";
  import { itemCover, type Player } from "../lib/player.svelte";
  import { punches, STRENGTHS, type Reactor } from "../lib/react.svelte";

  let {
    react,
    player,
    lyricsOn,
    idleFade,
    onIdleFade,
    onClose,
  }: {
    /** Null with the React module off: only the panel's own switch is left. */
    react: Reactor | null;
    player: Player;
    lyricsOn: boolean;
    idleFade: boolean;
    onIdleFade?: (on: boolean) => void;
    onClose: () => void;
  } = $props();

  let panel: HTMLDivElement | undefined = $state();
  const art = $derived(player.current ? itemCover(player.current) : null);

  // A change that fails leaves the switch where it was.
  const save = (change: Parameters<Reactor["set"]>[0]) => void react?.set(change).catch(() => {});

  onMount(() => {
    panel?.querySelector("input")?.focus({ preventScroll: true });
    return () => react?.preview(null);
  });
</script>

<svelte:window
  onpointerdown={(e) => {
    if (!panel?.contains(e.target as Node)) onClose();
  }}
  onkeydown={(e) => {
    if (e.key === "Escape") {
      e.preventDefault();
      onClose();
    }
  }}
/>

{#snippet toggle(label: string, on: boolean, key: keyof Parameters<Reactor["set"]>[0])}
  <div class="row">
    <Switch checked={on} onchange={(v) => save({ [key]: v })}>
      <span>{label}</span>
    </Switch>
  </div>
{/snippet}

<div class="panel" role="dialog" aria-label="Effects" bind:this={panel}>
  {#if react}
    {@render toggle("React to music", react.enabled, "enabled")}
    <fieldset disabled={!react.enabled}>
      <div class="tiles" class:still={!(player.screen?.playing ?? player.playing) || !react.enabled} role="radiogroup" tabindex="-1" aria-label="How strong" onpointerleave={() => react.preview(null)}>
        {#each STRENGTHS as s (s.value)}
          <button
            class="tile {s.value}"
            role="radio"
            aria-checked={react.chosen === s.value}
            title={s.detail}
            onpointerenter={() => react.preview(s.value)}
            onfocus={() => react.preview(s.value)}
            onblur={() => react.preview(null)}
            onclick={() => save({ strength: s.value })}
          >
            <span class="stage" aria-hidden="true">
              <span class="halo"></span>
              <span class="art" style:background-image={art ? `url("${art}")` : null}></span>
            </span>
            <span class="name">{s.label}</span>
          </button>
        {/each}
      </div>
      <div class="group">
        {@render toggle("Cover", react.moveCover, "move_cover")}
        {@render toggle("Glow", react.glow, "glow")}
        {@render toggle("Backdrop", react.backdrop, "backdrop")}
        {#if lyricsOn}{@render toggle("Lyrics", react.lyrics, "lyrics")}{/if}
        {@render toggle("Edge light", react.edge, "edge")}
        <fieldset disabled={!punches(react.chosen)}>
          {@render toggle("Shake and blur", react.punch, "punch")}
        </fieldset>
      </div>
      <div class="group">
        {@render toggle("Follow the volume", react.volume, "volume")}
        {@render toggle("Rumble a gamepad", react.rumble, "rumble")}
      </div>
    </fieldset>
  {/if}
  {#if onIdleFade}
    <!-- Full screen's own, not an effect: it works with React to music off. -->
    <div class="row" class:group={react != null}>
      <Switch checked={idleFade} onchange={onIdleFade}>
        <span>Fade controls when idle</span>
      </Switch>
    </div>
  {/if}
</div>

<style>
  .panel {
    position: absolute;
    z-index: 2;
    top: calc(var(--space-5) + var(--control-size) + var(--space-2));
    right: var(--space-5);
    width: var(--effects-width);
    max-height: calc(100% - var(--space-5) - var(--control-size) - var(--space-4));
    overflow-y: auto;
    padding: var(--space-3);
    background: var(--color-float);
    backdrop-filter: var(--float-filter);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-float);
  }
  fieldset {
    min-width: 0;
    margin: 0;
    padding: 0;
    border: none;
  }
  fieldset:disabled {
    opacity: 0.4;
  }
  /* Not dimmed twice. */
  fieldset:disabled fieldset:disabled {
    opacity: 1;
  }
  .row {
    display: flex;
  }
  /* The label on the left, its switch at the right edge. */
  .row :global(.toggle) {
    flex: 1;
    flex-direction: row-reverse;
    justify-content: space-between;
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-sm);
    color: var(--color-text);
  }
  .row :global(.toggle:hover) {
    background: var(--color-surface-hover);
  }
  .group {
    border-top: var(--border-width) solid var(--color-border);
    margin-top: var(--space-2);
    padding-top: var(--space-2);
  }
  /* The song's level and kicks (0 to 1), whatever the chosen strength. */
  .tiles {
    --beat: var(--react-level, 0);
    --kick: var(--react-kick, 0);
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    padding: var(--space-3) 0 var(--space-2);
  }
  /* Nothing playing: each holds its biggest beat, so they can still be told apart. */
  .tiles.still {
    --beat: 0.8;
  }
  @media (prefers-reduced-motion: reduce) {
    .tiles {
      --beat: 0.8;
      --kick: 0;
    }
  }
  .tile {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3) 0 var(--space-2);
    border: var(--border-width) solid transparent;
    border-radius: var(--radius-md);
    background: transparent;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .tile:hover:enabled {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  .tile[aria-checked="true"] {
    border-color: var(--color-text-secondary);
    color: var(--color-text);
  }
  /* The swell is drawn bigger than on the real cover, where a few percent show
     and here they wouldn't. */
  .stage {
    position: relative;
    width: var(--art-xs);
    height: var(--art-xs);
    transform: translateX(calc(var(--kick) * var(--jolt, 0) * var(--space-2)));
  }
  .halo,
  .art {
    position: absolute;
    inset: 0;
    border-radius: var(--radius-art);
    transform: scale(calc(1 + var(--beat) * var(--swell)));
  }
  .art {
    background: var(--color-border-strong) center / cover;
  }
  .halo {
    background: var(--accent, var(--color-accent-fallback));
    filter: blur(var(--space-3));
    opacity: calc(var(--beat) * var(--light));
  }
  .subtle {
    --swell: 0.04;
    --light: 0.2;
  }
  .normal {
    --swell: 0.09;
    --light: 0.4;
  }
  .strong {
    --swell: 0.16;
    --light: 0.65;
  }
  .intense {
    --swell: 0.2;
    --light: 0.85;
    --jolt: 0.6;
  }
  .max {
    --swell: 0.26;
    --light: 1;
    --jolt: 1.2;
  }
</style>
