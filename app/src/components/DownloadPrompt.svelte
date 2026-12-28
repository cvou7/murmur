<script lang="ts">
  // "Download this song locally so it can never be lost?",
  // shown after a song is added while the setting is "ask every time".
  // Shows the song's cover (a small fan of covers for
  // several) on the plain dark surface, the question, and the answer row
  // with "Remember my choice" as a switch. Same behavior as before.
  import { onMount } from "svelte";
  import type { Library } from "../lib/library.svelte";
  import Cover from "./Cover.svelte";
  import Icon from "./Icon.svelte";
  import Switch from "./Switch.svelte";

  let { library }: { library: Library } = $props();
  let remember = $state(false);
  let dialog: HTMLDivElement | undefined = $state();
  const top = $derived(library.prompts[0]);
  const waiting = $derived(library.prompts.length - 1);
  const many = $derived((top?.urls.length ?? 0) > 1);

  function answer(download: boolean) {
    library.answer(download, remember);
    remember = false;
  }

  onMount(() => {
    dialog?.querySelector<HTMLButtonElement>("button.primary")?.focus();
  });
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === "Escape") answer(false);
  }}
/>

{#if top}
  <div class="backdrop">
    <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="prompt-title" bind:this={dialog}>
      <div class="hero">
        <div class="art" class:fan={top.covers.length > 1} data-count={Math.min(top.covers.length, 3)}>
          {#if top.covers.length}
            {#each top.covers.slice(0, 3).reverse() as c, i (i)}
              <span class="sheet"><Cover src={c} size="fill" /></span>
            {/each}
          {:else}
            <span class="sheet blank"><Icon name="songs" /></span>
          {/if}
        </div>
      </div>

      <div class="words">
        {#if many}
          <h2 id="prompt-title">Download these {top.urls.length} songs locally so they can never be lost?</h2>
          <p class="song">
            <span class="title">{top.song.title}</span><span class="artist">&nbsp;and {top.urls.length - 1} more</span>
          </p>
          <p class="note">They're in your library already and play as streams until then.</p>
        {:else}
          <h2 id="prompt-title">Download this song locally so it can never be lost?</h2>
          <p class="song">
            <span class="title">{top.song.title}</span>{#if top.song.artist}<span class="artist">&nbsp;·&nbsp;{top.song.artist}</span>{/if}
          </p>
          <p class="note">It's in your library already and plays as a stream until then.</p>
        {/if}
      </div>

      <div class="foot">
        <span class="remember">
          <Switch bind:checked={remember}>
            Remember my choice{#if waiting > 0}<span class="also">&nbsp;(also for the {waiting} other {waiting === 1 ? "song" : "songs"} waiting)</span>{/if}
          </Switch>
        </span>
        <div class="buttons">
          <button class="ghost" onclick={() => answer(false)}>Not now</button>
          <button class="primary" onclick={() => answer(true)}>
            <Icon name="download" size="sm" /><span>Download</span>
          </button>
        </div>
      </div>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 20;
    display: grid;
    place-items: center;
    background: var(--color-overlay);
    backdrop-filter: var(--overlay-filter);
    animation: appear var(--duration-normal) var(--ease);
  }
  .dialog {
    width: var(--prompt-width);
    max-width: calc(100% - var(--space-8));
    overflow: hidden;
    background: var(--color-float);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-float);
    animation: lift var(--duration-normal) var(--ease);
  }

  /* The art: just the cover, on the dialog's own surface. */
  .hero {
    position: relative;
    display: grid;
    place-items: center;
    padding-top: var(--space-7);
  }
  .art {
    position: relative;
    width: var(--prompt-art);
    height: var(--prompt-art);
    margin-bottom: var(--space-2);
  }
  .sheet {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    border-radius: var(--radius-art);
    overflow: hidden;
    box-shadow: var(--shadow-art);
    background: var(--color-placeholder-art);
  }
  .blank {
    color: var(--color-text-tertiary);
  }
  /* Several songs: the covers fan out a little behind the first. */
  .fan[data-count="2"] .sheet:nth-child(1) {
    transform: translateX(var(--space-5)) rotate(8deg) scale(0.92);
    opacity: 0.8;
  }
  .fan[data-count="3"] .sheet:nth-child(1) {
    transform: translateX(var(--space-6)) rotate(12deg) scale(0.86);
    opacity: 0.6;
  }
  .fan[data-count="3"] .sheet:nth-child(2) {
    transform: translateX(calc(var(--space-6) * -1)) rotate(-12deg) scale(0.86);
    opacity: 0.6;
  }

  .words {
    padding: var(--space-5) var(--space-6) 0;
    text-align: center;
  }
  h2 {
    margin: 0 auto var(--space-3);
    max-width: var(--prompt-text);
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
    line-height: var(--line-height-tight);
    text-wrap: balance;
  }
  .song {
    margin: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title {
    font-weight: var(--font-weight-medium);
  }
  .artist {
    color: var(--color-text-secondary);
  }
  .note {
    margin: var(--space-2) 0 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }

  .foot {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    margin-top: var(--space-6);
    padding: var(--space-4) var(--space-5);
    border-top: var(--border-width) solid var(--color-border);
  }
  .remember {
    min-width: 0;
    font-size: var(--font-size-sm);
  }
  .also {
    color: var(--color-text-tertiary);
  }
  .buttons {
    flex: none;
    display: flex;
    gap: var(--space-2);
  }
  button {
    height: var(--button-height);
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    font-weight: var(--font-weight-bold);
    transition: background var(--duration-fast) var(--ease);
  }
  .primary {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .primary:hover {
    background: var(--color-primary-bg-hover);
  }
  .ghost {
    background: transparent;
    color: var(--color-text-secondary);
  }
  .ghost:hover {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  @keyframes appear {
    from {
      opacity: 0;
    }
  }
  @keyframes lift {
    from {
      opacity: 0;
      transform: translateY(var(--space-3)) scale(0.98);
    }
  }
</style>
