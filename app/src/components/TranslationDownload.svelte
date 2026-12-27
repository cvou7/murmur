<script lang="ts">
  // The one-time download of a language's translation model, asked for in a
  // dialog of its own: it opens when translation is switched on without it,
  // and from "Get … translation" under the lyrics.
  import Said from "./Said.svelte";
  import { onMount } from "svelte";
  import { ApiError } from "../lib/api";
  import { megabytes, type LyricsStore, type TranslationModel } from "../lib/lyrics.svelte";

  let { lyrics, lang }: { lyrics: LyricsStore; lang: string } = $props();

  let model = $state<TranslationModel | null>(null);
  let error = $state<string | null>(null);
  let dialog: HTMLDivElement | undefined = $state();
  let timer: ReturnType<typeof setTimeout> | undefined;
  let gone = false;
  const POLL_MS = 500;

  const fail = (e: unknown) => (error = e instanceof ApiError ? e.message : String(e));
  const close = () => (lyrics.asking = null);
  const downloading = $derived(model?.downloaded != null);

  async function look() {
    const m = (await lyrics.models()).find((m) => m.lang === lang) ?? null;
    if (gone) return;
    model = m;
    // Done: the lyrics have their English, nothing left to ask.
    if (m?.installed) return close();
    if (m?.error) error = m.error;
    clearTimeout(timer);
    if (m?.downloaded != null) timer = setTimeout(() => void look().catch(fail), POLL_MS);
  }

  async function download() {
    error = null;
    try {
      model = await lyrics.downloadModel(lang);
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
    <h2 id="translation-title">{model ? `Get ${model.name} translation` : "Get the translation"}</h2>
    {#if model}
      <p>
        {model.name} lyrics are translated into English on this PC, by machine. No lyrics are sent anywhere. It needs a
        one-time download of {megabytes(model.size)}.
      </p>
      {#if downloading}
        <progress max={model.size} value={model.downloaded ?? 0} aria-label="Downloading"></progress>
        <p>Downloading, {megabytes(model.downloaded ?? 0)} of {megabytes(model.size)}.</p>
      {/if}
    {/if}
    {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
    <div class="buttons">
      {#if downloading}
        <button class="primary" onclick={close}>Hide</button>
      {:else}
        <button class="ghost other" onclick={() => void turnOff()}>Turn translation off</button>
        <button class="ghost" onclick={close}>Not now</button>
        <button class="primary" disabled={!model} onclick={() => void download()}>{error ? "Try again" : "Download"}</button>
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
  }
  .dialog {
    width: var(--dialog-width);
    max-width: calc(100% - var(--space-8));
    padding: var(--space-6);
    background: var(--color-surface-raised);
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
