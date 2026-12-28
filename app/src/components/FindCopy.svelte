<script lang="ts">
  // Another copy of a removed song, picked by hand: Murmur searches YouTube
  // Music, YouTube and SoundCloud, or looks up a pasted link, and the song
  // only moves when one is picked. It keeps its plays, rating and playlists.
  import { onMount } from "svelte";
  import { formatTime } from "../lib/player.svelte";
  import { openLink } from "../lib/open";
  import { lengthNote, type CopySearch, type Missing, type Resolve } from "../lib/resolve.svelte";
  import type { Candidate } from "../lib/metadata.svelte";
  import Cover from "./Cover.svelte";
  import Icon from "./Icon.svelte";
  import Loading from "./Loading.svelte";

  let { resolve, song }: { resolve: Resolve; song: Missing } = $props();

  let query = $state("");
  let found = $state<CopySearch | null>(null);
  let searching = $state(false);
  let error = $state<string | null>(null);
  let input: HTMLInputElement | undefined = $state();
  let asked = 0;

  async function search(words?: string) {
    const n = ++asked;
    searching = true;
    error = null;
    found = null;
    try {
      const got = await resolve.searchCopies(song.track_id, words);
      if (n !== asked) return;
      found = got;
      query = got.query;
    } catch (e) {
      if (n === asked) error = e instanceof Error ? e.message : String(e);
    } finally {
      if (n === asked) searching = false;
    }
  }

  function close() {
    asked++;
    resolve.finding = null;
  }

  async function pick(c: Candidate) {
    const lookup = found?.lookup_id;
    if (lookup == null) return;
    close();
    await resolve.pickCopy(song, lookup, c);
  }

  onMount(() => {
    input?.focus();
    void search();
  });

  const facts = (c: Candidate) =>
    [c.artists.join(", "), c.duration != null ? formatTime(c.duration) : null, c.source_label].filter(Boolean).join(" · ");
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && close()} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" onclick={(e) => e.target === e.currentTarget && close()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="copy-title">
    <header>
      <div class="words">
        <h2 id="copy-title">Find another copy</h2>
        <p>
          {[song.title, song.artist, song.duration != null ? formatTime(song.duration) : null].filter(Boolean).join(" · ")}
        </p>
      </div>
      <button class="close" title="Close" aria-label="Close" onclick={close}><Icon name="close" size="sm" /></button>
    </header>
    <form
      onsubmit={(e) => {
        e.preventDefault();
        if (query.trim()) void search(query);
      }}
    >
      <input bind:this={input} bind:value={query} aria-label="Search words or a link" placeholder="Search, or paste a YouTube or SoundCloud link" />
      <button class="go" disabled={!query.trim() || searching}>Search</button>
    </form>

    <div class="results">
      {#if searching}
        <div class="state"><Loading label="Searching" /></div>
      {:else if error}
        <p class="state" role="alert">{error}</p>
      {:else if found}
        {#if found.results.length === 0}
          <p class="state">Nothing found. Try other words, or paste a link.</p>
        {:else}
          <ul>
            {#each found.results as c (c.id)}
              <li>
                <Cover src={c.cover_url} size="xs" />
                <div class="copy">
                  <span class="name" title={c.title}>{c.title}</span>
                  <span class="facts" title={facts(c)}>{facts(c)}</span>
                </div>
                <span class="length">{lengthNote(song.duration, c.duration) ?? ""}</span>
                {#if c.link}
                  <button class="open" title="Listen on its site first" aria-label={`Open ${c.title}`} onclick={() => c.link && openLink(c.link)}>
                    <Icon name="external" size="sm" />
                  </button>
                {/if}
                <button class="use" onclick={() => pick(c)}>Use this</button>
              </li>
            {/each}
          </ul>
        {/if}
      {/if}
    </div>

    <footer>
      {#if found?.missed.length}<span>{found.missed.join(" and ")} didn't answer.</span>{/if}
      <span>The song keeps its plays, rating and playlists. Undo puts the old link back.</span>
    </footer>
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
    display: flex;
    flex-direction: column;
    width: var(--copy-width);
    max-width: calc(100% - var(--space-8));
    height: var(--copy-height);
    background: var(--color-surface-raised);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-float);
  }
  header,
  form,
  footer {
    display: flex;
    gap: var(--space-3);
    padding: 0 var(--space-5);
  }
  header {
    align-items: flex-start;
    padding-top: var(--space-5);
  }
  .words {
    flex: 1;
    min-width: 0;
  }
  h2 {
    margin: 0;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  p {
    margin: var(--space-2) 0 0;
    color: var(--color-text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  form {
    margin: var(--space-4) 0;
  }
  input {
    flex: 1;
    min-width: 0;
    height: var(--button-height);
    padding: 0 var(--space-4);
    border: var(--border-width) solid var(--color-border);
    border-radius: var(--radius-pill);
    background: var(--color-surface);
    user-select: text;
  }
  input:focus {
    outline: none;
    border-color: var(--color-border-strong);
  }
  button {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    height: var(--button-height);
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-secondary);
  }
  button:hover:not(:disabled) {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  button:disabled {
    opacity: var(--gone-opacity);
  }
  .close,
  .open {
    width: var(--button-height);
  }
  .go,
  .use {
    padding: 0 var(--space-4);
    border: var(--border-width) solid var(--color-border-strong);
    color: var(--color-text);
    font-weight: var(--font-weight-medium);
  }
  .results {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    border-top: var(--border-width) solid var(--color-border);
    border-bottom: var(--border-width) solid var(--color-border);
  }
  ul {
    margin: 0;
    padding: var(--space-2) 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-5);
  }
  li:hover {
    background: var(--color-surface-hover);
  }
  .copy {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }
  .name,
  .facts {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .facts,
  .length,
  footer {
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  .length {
    flex: none;
  }
  .state {
    display: grid;
    place-items: center;
    height: 100%;
    margin: 0;
    padding: 0 var(--space-5);
    text-align: center;
    white-space: normal;
  }
  footer {
    flex-wrap: wrap;
    padding-top: var(--space-4);
    padding-bottom: var(--space-4);
  }
</style>
