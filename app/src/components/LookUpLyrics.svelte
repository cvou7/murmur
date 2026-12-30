<script lang="ts">
  // Look up lyrics…: what each site has under the song's title and artist, or
  // the ones the user types instead, to read and pick from. Nothing changes
  // until they press "Use these", and Undo takes it back.
  import { onMount, untrack } from "svelte";
  import { ApiError } from "../lib/api";
  import { formatTime } from "../lib/player.svelte";
  import { kindLabel, siteName, type LyricsHit, type LyricsSong, type LyricsStore } from "../lib/lyrics.svelte";
  import Icon from "./Icon.svelte";
  import Loading from "./Loading.svelte";
  import Said from "./Said.svelte";

  let { lyrics, song: asked }: { lyrics: LyricsStore; song: LyricsSong } = $props();

  // svelte-ignore state_referenced_locally
  const song = untrack(() => asked);

  let title = $state(song.title ?? "");
  let artist = $state(song.artist ?? "");
  let results = $state.raw<LyricsHit[] | null>(null);
  let failed = $state.raw<string[]>([]);
  let open = $state<string | null>(null);
  let error = $state<string | null>(null);
  let searching = $state(false);
  let picking = $state(false);
  let dialog: HTMLElement | undefined = $state();
  let latest = 0;

  const close = () => (lyrics.lookingUp = null);
  const fail = (e: unknown) => (error = e instanceof ApiError ? e.message : String(e));
  const key = (h: LyricsHit) => `${h.source}:${h.id}`;
  const timing = (h: LyricsHit) => (h.kind === "instrumental" ? "instrumental" : kindLabel[h.kind]);
  const words = (h: LyricsHit) => h.lyrics.synced?.map((l) => l.text).join("\n") ?? h.lyrics.plain;

  async function search(names?: { title: string; artist: string }) {
    const mine = ++latest;
    searching = true;
    error = null;
    results = null;
    open = null;
    try {
      const r = await lyrics.lookUp(song, names);
      if (mine !== latest) return;
      results = r.results;
      failed = r.failed;
    } catch (e) {
      if (mine === latest) fail(e);
    } finally {
      if (mine === latest) searching = false;
    }
  }

  async function use(h: LyricsHit) {
    if (picking) return;
    picking = true;
    error = null;
    try {
      await lyrics.pick(song, h);
      close();
    } catch (e) {
      fail(e);
    } finally {
      picking = false;
    }
  }

  onMount(() => {
    dialog?.focus();
    void search();
  });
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
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="lookup-lyrics-title" tabindex="-1" bind:this={dialog}>
    <header>
      <h2 id="lookup-lyrics-title">Look up lyrics</h2>
      <button class="icon" aria-label="Close" onclick={close}><Icon name="close" /></button>
    </header>
    <form
      onsubmit={(e) => {
        e.preventDefault();
        if (title.trim()) void search({ title, artist });
      }}
    >
      <label>Title <input bind:value={title} maxlength="200" /></label>
      <label>Artist <input bind:value={artist} maxlength="200" /></label>
      <button class="primary" disabled={!title.trim()}>Search</button>
    </form>
    {#if searching}
      <Loading label="Searching the lyrics sites" />
    {:else if results}
      {#if failed.length}<p role="status">{failed.map((s) => siteName(s)).join(" and ")} didn't answer.</p>{/if}
      {#if !results.length}
        <p role="status">Nothing found. Try a shorter title, or another spelling of the artist.</p>
      {/if}
      <ul>
        {#each results as h (key(h))}
          <li>
            <div class="row">
              <button class="what" aria-expanded={open === key(h)} onclick={() => (open = open === key(h) ? null : key(h))}>
                <span class="name">{h.title}{h.artist ? ` · ${h.artist}` : ""}</span>
                <span class="detail">
                  {[siteName(h.source), timing(h), h.duration ? formatTime(h.duration) : null, h.album].filter(Boolean).join(" · ")}
                </span>
              </button>
              <button class="use" disabled={picking} onclick={() => void use(h)}>Use these</button>
            </div>
            {#if open === key(h) && h.kind !== "instrumental"}<pre>{words(h)}</pre>{/if}
          </li>
        {/each}
      </ul>
      {#if results.length && song.duration}
        <p class="hint">This song is {formatTime(song.duration)} long. Click a result to read it.</p>
      {/if}
    {/if}
    {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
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
    display: flex;
    flex-direction: column;
    width: min(var(--lookup-width), calc(100% - var(--space-8)));
    max-height: calc(100% - var(--space-8));
    padding: var(--space-6);
    background: var(--color-float);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-float);
    outline: none;
  }
  header {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin-bottom: var(--space-4);
  }
  h2 {
    flex: 1;
    margin: 0;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  form {
    display: flex;
    align-items: flex-end;
    flex-wrap: wrap;
    gap: var(--space-3);
    margin-bottom: var(--space-4);
  }
  label {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-1);
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  input {
    min-width: 0;
    height: var(--button-height);
    padding: 0 var(--space-4);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    color: var(--color-text);
    font: inherit;
  }
  ul {
    min-height: 0;
    overflow-y: auto;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }
  .what {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    height: auto;
    padding: var(--space-2) var(--space-3);
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--color-text);
    font: inherit;
    text-align: left;
    overflow-wrap: anywhere;
  }
  .what:hover,
  .icon:hover {
    background: var(--color-surface-hover);
  }
  .detail,
  .hint {
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  pre {
    max-height: calc(var(--button-height) * 6);
    overflow-y: auto;
    margin: 0 0 var(--space-3);
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    font: inherit;
    white-space: pre-wrap;
  }
  p {
    margin: var(--space-3) 0 0;
    color: var(--color-text-secondary);
  }
  .error {
    color: var(--color-danger);
  }
  .icon {
    display: grid;
    place-items: center;
    width: var(--control-size);
    height: var(--control-size);
    border: none;
    border-radius: 50%;
    background: transparent;
    color: var(--color-text-secondary);
  }
  .primary,
  .use {
    height: var(--button-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    font-weight: var(--font-weight-bold);
  }
  .primary {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .primary:hover:not(:disabled) {
    background: var(--color-primary-bg-hover);
  }
  .use {
    flex: none;
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
</style>
