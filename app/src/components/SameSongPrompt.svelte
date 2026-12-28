<script lang="ts">
  // "Already in your library?": a song being added that
  // search found a possible match for (same names and length).
  // Adding it as a new song would put the same song in the library twice
  // (one from YouTube, one from SoundCloud, one from a file...), so the
  // user says which it is first. Same look as the download question.
  import type { Library } from "../lib/library.svelte";
  import { formatTime } from "../lib/player.svelte";
  import { trackArt } from "../lib/track";
  import Cover from "./Cover.svelte";
  import Icon from "./Icon.svelte";

  let { library }: { library: Library } = $props();
  let dialog: HTMLDivElement | undefined = $state();
  const top = $derived(library.sameAsks[0]);
  const there = $derived.by(() => {
    const p = top?.possible;
    if (!p) return "";
    const facts = [p.duration != null ? formatTime(p.duration) : null, p.downloaded ? "downloaded" : "stream only"].filter(Boolean);
    return `“${p.title}”${p.artist ? ` by ${p.artist}` : ""} (${facts.join(", ")})`;
  });

  $effect(() => {
    if (top) dialog?.querySelector<HTMLButtonElement>("button.primary")?.focus();
  });
</script>

<svelte:window
  onkeydown={(e) => {
    if (top && e.key === "Escape") top.answer("cancel");
  }}
/>

{#if top}
  <div class="backdrop">
    <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="same-title" bind:this={dialog}>
      <div class="hero">
        <div class="art">
          <span class="sheet"><Cover src={top.song.cover ?? trackArt({ id: top.possible.track_id })} size="fill" /></span>
        </div>
      </div>

      <div class="words">
        <h2 id="same-title">Already in your library?</h2>
        <p class="song">
          <span class="title">{top.song.title}</span>{#if top.song.artist}<span class="artist">&nbsp;·&nbsp;{top.song.artist}</span>{/if}
        </p>
        <p class="note">Your library has {there}. If it's the same song, nothing new is added.</p>
      </div>

      <div class="foot">
        <button class="ghost" onclick={() => top.answer("cancel")}>Cancel</button>
        <div class="buttons">
          <button class="ghost" onclick={() => top.answer("different")}>Add as a new song</button>
          <button class="primary" onclick={() => top.answer("same")}>
            <Icon name="check" size="sm" /><span>Same song</span>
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
  .hero {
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
    border-radius: var(--radius-art);
    overflow: hidden;
    box-shadow: var(--shadow-art);
    background: var(--color-placeholder-art);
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
    margin: var(--space-2) auto 0;
    max-width: var(--prompt-text);
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
    text-wrap: balance;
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
