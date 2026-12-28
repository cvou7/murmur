<script lang="ts">
  // The one-time download a translation needs (one model, or two when it goes
  // through English), asked for in a
  // dialog of its own: it opens when translation is switched on without it,
  // and from "Get … translation" under the lyrics.
  import Said from "./Said.svelte";
  import { onMount } from "svelte";
  import { ApiError } from "../lib/api";
  import { downloadOf, megabytes, type LyricsStore, type TranslationAsk, type TranslationModel } from "../lib/lyrics.svelte";

  let { lyrics, ask }: { lyrics: LyricsStore; ask: TranslationAsk } = $props();

  let models = $state<TranslationModel[]>([]);
  let error = $state<string | null>(null);
  let dialog: HTMLDivElement | undefined = $state();
  let timer: ReturnType<typeof setTimeout> | undefined;
  let gone = false;
  const POLL_MS = 500;

  const fail = (e: unknown) => (error = e instanceof ApiError ? e.message : String(e));
  const close = () => (lyrics.asking = null);
  const download = $derived(downloadOf(models));
  const downloading = $derived(download.downloaded != null);
  const through = $derived(ask.from.code !== "en" && ask.into.code !== "en");

  async function look() {
    const all = await lyrics.models();
    if (gone) return;
    models = all.filter((m) => ask.models.includes(m.id));
    if (!models.length) return;
    // Done: the lyrics have their translation, nothing left to ask.
    if (download.installed) return close();
    if (download.error) error = download.error;
    clearTimeout(timer);
    if (downloading) timer = setTimeout(() => void look().catch(fail), POLL_MS);
  }

  async function start() {
    error = null;
    try {
      for (const m of models) if (!m.installed) await lyrics.downloadModel(m.id);
      await look();
    } catch (e) {
      fail(e);
    }
  }

  async function turnOff() {
    try {
      await lyrics.setTranslate(false);
      close();
    } catch (e) {
      fail(e);
    }
  }

  onMount(() => {
    dialog?.focus();
    void look().catch(fail);
    return () => {
      gone = true;
      clearTimeout(timer);
    };
  });
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === "Escape") close();
  }}
/>

<div class="backdrop">
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="translation-title" tabindex="-1" bind:this={dialog}>
    <h2 id="translation-title">Get {ask.from.name} to {ask.into.name} translation</h2>
    {#if models.length}
      <p>
        {ask.from.name} lyrics are translated into {ask.into.name} on this computer, by machine{through
          ? ", by way of English, so expect it to be rougher"
          : ""}. No lyrics are sent anywhere. It needs a one-time download of {megabytes(download.size)}.
      </p>
      {#if downloading}
        <progress max={download.size} value={download.downloaded ?? 0} aria-label="Downloading"></progress>
        <p>Downloading, {megabytes(download.downloaded ?? 0)} of {megabytes(download.size)}.</p>
      {/if}
    {/if}
    {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
    <div class="buttons">
      {#if downloading}
        <button class="primary" onclick={close}>Hide</button>
      {:else}
        <button class="ghost other" onclick={() => void turnOff()}>Turn translation off</button>
        <button class="ghost" onclick={close}>Not now</button>
        <button class="primary" disabled={!models.length} onclick={() => void start()}>{error ? "Try again" : "Download"}</button>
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
  progress {
    width: 100%;
    accent-color: var(--color-primary-bg);
  }
  .error {
    color: var(--color-danger);
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    flex-wrap: wrap;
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
  .other {
    margin-right: auto;
  }
  .primary {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .primary:hover:not(:disabled) {
    background: var(--color-primary-bg-hover);
  }
</style>
