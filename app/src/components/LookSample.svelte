<script lang="ts">
  // The app in miniature, in a theme and surface: what the cards in Settings,
  // Appearance show. It's drawn with the same design tokens as the app, laid on
  // this one element, so a card can't promise something else than you get.
  import { look, tuned, type Choice } from "../lib/theme";

  let {
    choice,
    art = null,
    cover = false,
  }: {
    choice: Choice;
    /** The playing song's cover, for glass to show. */
    art?: string | null;
    /** Show that cover as well: this look takes its colors from it. */
    cover?: boolean;
  } = $props();

  /** The backdrop is painted 320 wide (lib/backdrop); this card is about half. */
  const SMALLER = 0.5;

  const l = $derived(look(choice));
  const glass = $derived(choice.surface === "frosted" || choice.surface === "liquid");
  const vars = $derived(
    Object.entries(l.tokens)
      .map(([name, value]) => `--${name}:${value}`)
      .join(";"),
  );
  const accent = $derived(l.accentFor(choice.cover));
  const filter = $derived(l.tokens["glass-cover"]?.replace(/blur\(([\d.]+)px\)/, (_, px) => `blur(${Number(px) * SMALLER}px)`));
  const gap = $derived(choice.surface === "seamless" ? tuned(choice.tuning, "seamless", "gap") / 2 : 4);
</script>

<span class="sample night {choice.surface}" style={vars} style:--accent={accent} style:--sample-gap={`${gap}px`} aria-hidden="true">
  {#if glass}
    {#if art}<img class="under" src={art} alt="" referrerpolicy="no-referrer" style:filter />{:else}<span class="under plain" style:filter></span>{/if}
    <span class="shade"></span>
  {/if}
  <span class="body">
    <span class="pane side"><i></i><i></i><i></i></span>
    <span class="pane page"><i class="name"></i><i></i><i class="short"></i><i class="playing"></i><i></i></span>
  </span>
  <span class="foot"><i class="knob"></i><i class="bar"></i></span>
  {#if cover && art}<img class="art" src={art} alt="" referrerpolicy="no-referrer" />{/if}
</span>

<style>
  .sample {
    position: absolute;
    inset: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    isolation: isolate;
    background: var(--color-bg);
  }
  .under,
  .shade {
    position: absolute;
    z-index: -1;
  }
  .under {
    inset: calc(-1 * var(--sample-glow));
    width: calc(100% + 2 * var(--sample-glow));
    height: calc(100% + 2 * var(--sample-glow));
    object-fit: cover;
  }
  .under.plain {
    background: var(--glass-sample);
  }
  .shade {
    inset: 0;
    background: var(--glass-shade);
  }
  .body {
    flex: 1;
    min-height: 0;
    display: flex;
    gap: var(--sample-gap);
    padding: var(--sample-side) var(--sample-side) 0;
  }
  .pane {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-3) var(--sample-side);
    background: var(--color-surface);
    border: var(--panel-border-width) solid var(--color-border);
    border-radius: var(--radius-sm);
  }
  .liquid .pane {
    border-color: transparent;
    border-radius: var(--radius-md);
    box-shadow: var(--panel-rim);
  }
  .side {
    flex: none;
    width: var(--sample-panel);
  }
  .page {
    flex: 1;
  }
  i {
    display: block;
    width: 80%;
    height: var(--sample-line);
    border-radius: var(--radius-pill);
    background: var(--color-text-tertiary);
    opacity: 0.6;
  }
  .short {
    width: 68%;
  }
  .name {
    width: 40%;
    height: var(--sample-side);
    background: var(--color-text);
    opacity: 1;
  }
  .playing {
    width: 60%;
    background: var(--accent, var(--color-accent-fallback));
    opacity: 1;
  }
  .foot {
    flex: none;
    height: var(--sample-foot);
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: 0 var(--space-3);
  }
  .knob {
    flex: none;
    width: var(--space-3);
    height: var(--space-3);
    background: var(--color-text);
    opacity: 1;
  }
  .bar {
    flex: 1;
    background: linear-gradient(to right, var(--accent, var(--color-accent-fallback)) 40%, var(--color-progress-track) 40%);
    opacity: 1;
  }
  .art {
    position: absolute;
    top: var(--space-4);
    right: var(--space-4);
    width: var(--sample-cover);
    height: var(--sample-cover);
    object-fit: cover;
    border-radius: var(--radius-sm);
  }
</style>
