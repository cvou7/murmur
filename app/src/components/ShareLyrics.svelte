<script lang="ts">
  // Share to LRCLIB: the user's own lyrics, published so others get them
  // without timing them again. Shows exactly what goes up and under which
  // names, and sends nothing until "Share" is pressed.
  import Said from "./Said.svelte";
  import Loading from "./Loading.svelte";
  import { onMount, untrack } from "svelte";
  import { ApiError } from "../lib/api";
  import type { LyricsSong, LyricsStore, SharePreview } from "../lib/lyrics.svelte";

  let { lyrics, song: asked }: { lyrics: LyricsStore; song: LyricsSong } = $props();

  // svelte-ignore state_referenced_locally
  const song = untrack(() => asked);

  let preview = $state.raw<SharePreview | null>(null);
  let names = $state({ title: "", artist: "", album: "" });
  let error = $state<string | null>(null);
  let busy = $state(false);
  let shared = $state(false);
  let dialog: HTMLElement | undefined = $state();

  const fail = (e: unknown) => (error = e instanceof ApiError ? e.message : String(e));
  const close = () => (lyrics.sharing = null);
  const ready = $derived(preview != null && !preview.blocked && Object.values(names).every((n) => n.trim()));

  onMount(() => {
    dialog?.focus();
    void lyrics.sharePreview(song).then((p) => {
      preview = p;
      names = { title: p.title, artist: p.artist, album: p.album };
    }, fail);
  });

  async function share() {
    if (busy || !ready) return;
    busy = true;
    error = null;
    try {
      await lyrics.share(song, names);
      shared = true;
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }
</script>

<svelte:window
  onkeydowncapture={(e) => {
    if (e.key !== "Escape") return;
    e.preventDefault();
    e.stopImmediatePropagation();
    close();
  }}
/>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" onclick={(e) => e.target === e.currentTarget && close()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="share-title" tabindex="-1" bind:this={dialog}>
    <h2 id="share-title">Share to LRCLIB</h2>
    {#if shared}
      <p role="status">Shared. Anyone whose player uses LRCLIB can get your lyrics for this song now.</p>
    {:else if !preview}
      {#if !error}<Loading label="Checking LRCLIB" />{/if}
    {:else if preview.blocked}
      <p>{preview.blocked}</p>
    {:else}
      <p>
        LRCLIB is a free, public lyrics database. This uploads your {preview.synced ? "words and their timings" : "words, without timings,"}
        under the names below. It's public, and you probably can't take it back.
      </p>
      {#if preview.replaces}<p>It already has lyrics for this song. Yours would take their place.</p>{/if}
      {#if preview.auto}<p>These times were found automatically, so play them through before sharing.</p>{/if}
      <label>Title <input bind:value={names.title} maxlength="200" /></label>
      <label>Artist <input bind:value={names.artist} maxlength="200" /></label>
      <label>Album <input bind:value={names.album} maxlength="200" /></label>
      {#if busy}<p role="status">Sharing. LRCLIB's upload check can take a little while. <Loading label="Sharing" /></p>{/if}
    {/if}
    {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
    <div class="buttons">
      {#if shared || preview?.blocked || (!preview && error)}
        <button class="primary" onclick={close}>Close</button>
      {:else}
        <button class="ghost" onclick={close}>{busy ? "Hide" : "Cancel"}</button>
        <button class="primary" disabled={busy || !ready} onclick={() => void share()}>Share</button>
      {/if}
    </div>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 30;
    display: grid;
    place-items: center;
    background: var(--color-overlay);
    backdrop-filter: var(--overlay-filter);
  }
  .dialog {
    width: var(--dialog-width);
    max-width: calc(100% - var(--space-8));
    padding: var(--space-6);
    background: var(--color-float);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-float);
    outline: none;
  }
  h2 {
    margin: 0 0 var(--space-4);
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
    line-height: var(--line-height-tight);
  }
  p {
    margin: 0 0 var(--space-3);
    color: var(--color-text-secondary);
  }
  label {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    margin-top: var(--space-3);
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  input {
    height: var(--button-height);
    padding: 0 var(--space-4);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    color: var(--color-text);
    font: inherit;
  }
  .error {
    margin-top: var(--space-3);
    color: var(--color-danger);
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-3);
    margin-top: var(--space-6);
  }
  button {
    height: var(--button-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    font-weight: var(--font-weight-bold);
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
  .primary:hover:not(:disabled) {
    background: var(--color-primary-bg-hover);
  }
</style>
