<script lang="ts">
  // Settings, Appearance: the choices that are easier shown than named, each as
  // a row of pictures. The rows share one width, so they line up.
  import { useAppearance } from "../lib/appearance.svelte";
  import { COVER_LOOKS } from "../lib/coverlooks";
  import { itemCover, usePlayer } from "../lib/player.svelte";
  import { SAMPLE_COVERS, SAMPLE_WAVES } from "../lib/samples";
  import { CUSTOM_ACCENT, SLIDERS, SURFACES, THEMES, tuned, type Choice, type Surface, type Theme } from "../lib/theme";
  import type { Corners, View } from "../lib/view.svelte";
  import { MEASURES } from "../lib/waveform";
  import ColorPicker from "./ColorPicker.svelte";
  import CoverSample from "./CoverSample.svelte";
  import LookSample from "./LookSample.svelte";
  import Slider from "./Slider.svelte";

  let {
    view,
    playbackOn,
    soundOn,
  }: {
    view: View;
    playbackOn: boolean;
    /** Covers only change slowly during a crossfade, which is part of Sound. */
    soundOn: boolean;
  } = $props();

  const player = usePlayer();
  const appearance = useAppearance();
  const art = $derived(itemCover(player?.current));

  const choice = (theme: Theme, surface: Surface): Choice => ({
    theme,
    surface,
    tuning: view.tuning,
    main: view.customMain,
    accent: view.customAccent,
    cover: appearance?.cover ?? null,
  });

  const CORNERS: { value: Corners; label: string; radius: number }[] = [
    { value: "sharp", label: "Sharp", radius: 0 },
    { value: "rounded", label: "Rounded", radius: 8 },
    { value: "rounder", label: "Rounder", radius: 16 },
  ];

  // The playing cover and the one after it, as they were when the page opened.
  const covers = (() => {
    const queue = player?.queue ?? [];
    const next = itemCover(queue[queue.findIndex((i) => i.uid === player?.current?.uid) + 1]);
    const now = itemCover(player?.current);
    return now && next && now !== next ? [now, next] : SAMPLE_COVERS;
  })();
  let over = $state<string | null>(null);

  let picking = $state<{ what: "main" | "accent"; x: number; y: number } | null>(null);
  function open(what: "main" | "accent", e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    picking = { what, x: r.left, y: r.bottom };
  }
  const look = $derived(appearance?.look);
  /** The accent to start from when the cover's color was used until now. */
  const accent = $derived(view.customAccent ?? CUSTOM_ACCENT);

  const sliders = $derived(SLIDERS[view.surface]);
  const moved = $derived(sliders.some((s) => tuned(view.tuning, view.surface, s.id) !== s.at));

  // The page is as wide as the panels beside it leave: cards go six to a row,
  // or three, or two, and every card in a row is as wide as the next.
  let width = $state(0);
  const across = $derived(!width || width >= 780 ? 6 : width >= 380 ? 3 : 2);
  /** Four sliders make two rows of two where they don't fit in one. */
  const sliderColumns = $derived(across === 6 ? sliders.length : across === 3 && sliders.length === 3 ? 3 : Math.min(sliders.length, 2));

  const WAVE = { width: 128, height: 80, step: 4, bar: 2.4, tallest: 56 };
</script>

{#snippet card(name: string, on: boolean, pick: () => void, picture: import("svelte").Snippet)}
  <button class="card" class:on aria-pressed={on} onclick={pick} onpointerenter={() => (over = name)} onpointerleave={() => (over = null)} onfocus={() => (over = name)} onblur={() => (over = null)}>
    <span class="frame">{@render picture()}</span>
    <span class="name">{name}</span>
  </button>
{/snippet}

<section class="looks" aria-label="Looks" bind:clientWidth={width} style:--across={across}>
  <div class="setting look">
    <h3 class="label" id="theme-heading" data-words="color colour light dark cocoa slate custom accent">Theme</h3>
    <div class="cards" role="group" aria-labelledby="theme-heading">
      {#each THEMES.filter((t) => t.value !== "cover" || playbackOn) as t (t.value)}
        {#snippet picture()}<LookSample choice={choice(t.value, "solid")} {art} cover={t.value === "cover"} />{/snippet}
        {@render card(t.label, view.theme === t.value, () => view.setTheme(t.value), picture)}
      {/each}
    </div>
    {#if view.theme === "custom"}
      <div class="extra">
        <span class="one">
          <span class="what">Main color</span>
          <button class="pick" class:open={picking?.what === "main"} aria-haspopup="dialog" aria-label={`Main color: ${view.customMain}`} onclick={(e) => open("main", e)}>
            <span class="dot" style:background={view.customMain}></span>{view.customMain.toUpperCase()}
          </button>
        </span>
        <span class="one">
          <span class="what">Accent</span>
          <button class="pick" class:open={picking?.what === "accent"} aria-haspopup="dialog" aria-label={`Accent: ${view.customAccent ?? "the cover's color"}`} onclick={(e) => open("accent", e)}>
            <span class="dot" style:background={view.customAccent ?? appearance?.accent}></span>{view.customAccent?.toUpperCase() ?? "Cover's color"}
          </button>
          {#if playbackOn && view.customAccent != null}
            <button class="text-button" onclick={() => view.setCustomAccent(null)}>Use the cover's color</button>
          {/if}
        </span>
      </div>
    {/if}
  </div>

  <div class="setting look">
    <h3 class="label" id="surface-heading" data-words="glass blur transparency see-through frosted liquid seamless outline spacing">Surface</h3>
    <div class="cards" role="group" aria-labelledby="surface-heading">
      {#each SURFACES as s (s.value)}
        {#snippet picture()}<LookSample choice={choice(view.theme, s.value)} {art} />{/snippet}
        {@render card(s.label, view.surface === s.value, () => view.setSurface(s.value), picture)}
      {/each}
    </div>
    {#if sliders.length}
      <div class="extra">
        <div class="sliders" style:--columns={sliderColumns}>
          {#each sliders as s (`${view.surface} ${s.id}`)}
            {@const value = tuned(view.tuning, view.surface, s.id)}
            <label>
              <span class="what">{s.label}</span>
              <span class="now tabular" aria-hidden="true">{value}{s.unit}</span>
              <Slider quiet min={s.min} max={s.max} step={s.step} aria-label={s.label} text={`${value}${s.unit}`} {value} oninput={(e) => view.tune(view.surface, s.id, Number(e.currentTarget.value))} />
            </label>
          {/each}
        </div>
        <!-- Keeps its room when there's nothing to reset, so the sliders don't move under a drag. -->
        <button class="text-button" style:visibility={moved ? null : "hidden"} onclick={() => view.tune(view.surface, null)}>Reset</button>
      </div>
    {/if}
  </div>

  <div class="pair" class:beside={across === 6}>
    <div class="setting look">
      <h3 class="label" id="corners-heading" data-words="rounded sharp">Corners</h3>
      <div class="cards three" role="group" aria-labelledby="corners-heading">
        {#each CORNERS as c (c.value)}
          {#snippet picture()}
            <span class="corner" aria-hidden="true" style:border-radius={`${c.radius}px 0 0 0`}>
              <img src={covers[0]} alt="" referrerpolicy="no-referrer" style:border-radius={`${c.radius * 0.8}px`} />
            </span>
          {/snippet}
          {@render card(c.label, view.corners === c.value, () => view.setCorners(c.value), picture)}
        {/each}
      </div>
    </div>
    {#if playbackOn}
      <div class="setting look">
        <h3 class="label" id="measure-heading" data-words="average level peaks heard loudness">Waveform</h3>
        <div class="cards three" role="group" aria-labelledby="measure-heading">
          {#each MEASURES as m (m.value)}
            {#snippet picture()}
              <svg viewBox={`0 0 ${WAVE.width} ${WAVE.height}`} aria-hidden="true">
                {#each SAMPLE_WAVES[m.value] as v, i (i)}
                  <rect class:played={i < 13} x={6 + i * WAVE.step} y={(WAVE.height - v * WAVE.tallest) / 2} width={WAVE.bar} height={v * WAVE.tallest} rx={WAVE.bar / 2} />
                {/each}
              </svg>
            {/snippet}
            {@render card(m.label, view.waveMeasure === m.value, () => view.setWaveMeasure(m.value), picture)}
          {/each}
        </div>
      </div>
    {/if}
  </div>

  {#if playbackOn && soundOn}
    <div class="setting look">
      <h3 class="label" id="look-heading" data-words="crossfade fade onion skin pixels mosaic transition">Cover change <small>during a crossfade</small></h3>
      <div class="cards square" role="group" aria-labelledby="look-heading">
        {#each COVER_LOOKS as l (l.value)}
          {#snippet picture()}<CoverSample look={l.value} from={covers[0]} to={covers[1]} playing={over === l.label} />{/snippet}
          {@render card(l.label, view.coverLook === l.value, () => view.setCoverLook(l.value), picture)}
        {/each}
      </div>
    </div>
  {/if}
</section>

{#if picking}
  {#key picking.what}
    <ColorPicker
      label={picking.what === "main" ? "Main color" : "Accent"}
      color={picking.what === "main" ? view.customMain : accent}
      x={picking.x}
      y={picking.y}
      shown={picking.what === "main" && look?.moved ? look.shown : null}
      note={`Shown ${look?.moved}, so text stays easy to read.`}
      onPick={(c) => (picking?.what === "main" ? view.setCustomMain(c) : view.setCustomAccent(c))}
      onClose={() => (picking = null)}
    />
  {/key}
{/if}

<style>
  .looks {
    max-width: var(--look-width);
  }
  .setting.look {
    display: block;
    margin: 0;
    padding: 0;
    border: none;
  }
  .setting.look + .setting.look {
    margin-top: var(--space-6);
  }
  h3.label {
    margin: 0 0 var(--space-3);
    font-size: var(--font-size-md);
    font-weight: var(--font-weight-bold);
  }
  small {
    margin-left: var(--space-3);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-regular);
    color: var(--color-text-secondary);
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(var(--across), minmax(0, 1fr));
    gap: var(--space-5) var(--space-4);
  }
  .setting.look > .cards,
  .setting.look > .extra {
    justify-self: stretch;
  }
  .cards.three {
    grid-template-columns: repeat(3, minmax(0, 1fr));
  }
  /* Side by side where six cards fit in a row, and lined up with them. */
  .pair {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-6) var(--space-4);
    margin-top: var(--space-6);
  }
  .pair.beside {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .pair + .setting.look {
    margin-top: var(--space-6);
  }
  .pair .setting.look + .setting.look {
    margin-top: 0;
  }
  .card {
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
    text-align: center;
  }
  /* Covers are square, so what happens to one is shown on a square. */
  .square .frame {
    aspect-ratio: 1;
  }
  .card:hover,
  .card.on {
    color: var(--color-text);
  }
  .frame {
    position: relative;
    display: block;
    aspect-ratio: 8 / 5;
    margin-bottom: var(--space-3);
    overflow: hidden;
    border-radius: var(--radius-md);
    background: var(--color-surface-raised);
    /* On top of the picture, whose edge can be any color. */
    outline: var(--border-width) solid var(--color-border-strong);
  }
  .card:hover .frame {
    outline-color: var(--color-text-tertiary);
  }
  .card.on .frame {
    outline: var(--space-1) solid var(--color-focus);
    outline-offset: var(--space-1);
  }
  .extra {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-4) var(--space-6);
    margin-top: var(--space-4);
    padding: var(--space-4) var(--space-5);
    border-radius: var(--radius-md);
    background: var(--color-surface-raised);
    font-size: var(--font-size-sm);
  }
  .sliders {
    flex: 1;
    display: grid;
    grid-template-columns: repeat(var(--columns), minmax(0, var(--look-slider)));
    gap: var(--space-4) var(--space-6);
  }
  .sliders label {
    display: grid;
    grid-template-columns: 1fr auto;
    row-gap: var(--space-3);
  }
  .sliders :global(.slider) {
    grid-column: 1 / -1;
  }
  .one {
    display: inline-flex;
    align-items: center;
    gap: var(--space-4);
  }
  .what {
    color: var(--color-text-secondary);
  }
  .pick.open {
    border-color: var(--color-text);
  }
  .dot {
    width: var(--icon-sm);
    height: var(--icon-sm);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: 50%;
  }
  .corner {
    position: absolute;
    inset: var(--space-5) 0 0 var(--space-6);
    background: var(--color-surface-active);
    border: var(--border-width) solid var(--color-text-tertiary);
    border-right: none;
    border-bottom: none;
  }
  .corner img {
    display: block;
    width: var(--art-sm);
    height: var(--art-sm);
    margin: var(--space-4);
    object-fit: cover;
  }
  svg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    fill: var(--color-wave-unplayed);
  }
  .played {
    fill: var(--accent, var(--color-accent-fallback));
  }
</style>
