<script lang="ts">
  // Takes the song's video from the user, when Murmur found none or the wrong
  // one: one of the uploads it couldn't vouch for, or a pasted YouTube link.
  // The pick is remembered for the song.
  import { onMount } from "svelte";
  import Said from "./Said.svelte";
  import type { Suggestion } from "../lib/videos.svelte";

  let {
    title,
    suggest,
    onPick,
    onClose,
  }: { title: string; suggest: () => Promise<Suggestion[]>; onPick: (link: string) => Promise<void>; onClose: () => void } = $props();

  let suggestions = $state<Suggestion[]>([]);
  const clock = (s: number) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, "0")}`;

  let link = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);
  let field: HTMLInputElement | undefined = $state();

  onMount(() => {
    field?.focus();
    // Suggestions are a help: without them the link still works.
    suggest().then(
      (found) => (suggestions = found),
      () => {},
    );
  });

  function save(e: SubmitEvent) {
    e.preventDefault();
    if (link.trim()) void use(link.trim());
  }

  async function use(chosen: string) {
    if (busy) return;
    busy = true;
    error = null;
    try {
      await onPick(chosen);
      onClose();
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
      busy = false;
    }
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === "Escape") {
      e.preventDefault();
      onClose();
    }
  }}
/>

<div class="backdrop">
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="pick-video-title">
    <h2 id="pick-video-title">Pick a video for “{title}”</h2>
    {#if suggestions.length}
      <p class="note">On YouTube, but not from an official channel:</p>
      <ul>
        {#each suggestions as s (s.video_id)}
          <li>
            <button type="button" class="found" disabled={busy} onclick={() => use(`https://www.youtube.com/watch?v=${s.video_id}`)}>
              <span>{s.title}</span>
              <span class="by">{s.channel}{s.duration == null ? "" : ` · ${clock(s.duration)}`}</span>
            </button>
          </li>
        {/each}
      </ul>
    {/if}
    <form onsubmit={save}>
      <input type="text" aria-label="YouTube link" placeholder="Paste a YouTube link" bind:value={link} bind:this={field} />
      {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
      <div class="buttons">
        <button type="button" class="ghost" onclick={onClose}>Cancel</button>
        <button type="submit" class="primary" disabled={busy || !link.trim()}>{busy ? "Checking…" : "Use this video"}</button>
      </div>
    </form>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 20;
    display: grid;
    place-items: center;
    background: var(--color-overlay);
  }
  .dialog {
    width: var(--dialog-width);
    max-width: calc(100% - var(--space-8));
    padding: var(--space-6);
    background: var(--color-surface-raised);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-float);
  }
  h2 {
    margin: 0 0 var(--space-4);
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
    line-height: var(--line-height-tight);
    overflow-wrap: anywhere;
  }
  input {
    box-sizing: border-box;
    width: 100%;
    height: var(--button-height);
    padding: 0 var(--space-4);
    background: var(--color-surface-hover);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    color: var(--color-text);
  }
  .error {
    margin: var(--space-3) 0 0;
    font-size: var(--font-size-sm);
    color: var(--color-danger);
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-3);
    margin-top: var(--space-6);
  }
  .note {
    margin: 0 0 var(--space-2);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  ul {
    margin: 0 0 var(--space-4);
    padding: 0;
    list-style: none;
  }
  button.found {
    display: grid;
    width: 100%;
    height: auto;
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-lg);
    background: transparent;
    color: var(--color-text);
    font-weight: inherit;
    text-align: left;
    overflow-wrap: anywhere;
  }
  button.found:hover {
    background: var(--color-surface-hover);
  }
  .by {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  button {
    height: var(--button-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    font-weight: var(--font-weight-bold);
  }
  button:disabled {
    opacity: 0.5;
  }
  .ghost {
    background: transparent;
    color: var(--color-text);
  }
  .ghost:hover {
    background: var(--color-surface-hover);
  }
  .primary {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .primary:not(:disabled):hover {
    background: var(--color-primary-bg-hover);
  }
</style>
