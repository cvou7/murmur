<script lang="ts">
  // Edit tags…. One song: every tag in a box, starting from the
  // song as Murmur shows it, with what the file says where that differs.
  // Several: the tags songs share, and only the boxes that are changed are
  // written. A song with no file offers a download first, or typing its
  // details in for Murmur only. Songs from a site open locked.
  import Said from "./Said.svelte";
  import { onMount, untrack } from "svelte";
  import { ApiError } from "../lib/api";
  import type { Library } from "../lib/library.svelte";
  import type { Metadata } from "../lib/metadata.svelte";
  import {
    TAG_LABEL,
    changesOf,
    formOf,
    isLocked,
    sharedForm,
    type TagEditor,
    type TagField,
    type TagForm,
    type TagSong,
  } from "../lib/tageditor.svelte";
  import Icon from "./Icon.svelte";
  import Loading from "./Loading.svelte";

  let {
    editor,
    library,
    metadata,
    review,
  }: {
    editor: TagEditor;
    library: Library;
    /** Null while Look up metadata is off. */
    metadata: Metadata | null;
    /** Songs whose artists wait for the user: those open unlocked. */
    review: ReadonlySet<number>;
  } = $props();

  // svelte-ignore state_referenced_locally
  const ids = untrack(() => editor.asking ?? []);
  const several = ids.length > 1;

  let all = $state<TagSong[] | null>(null);
  let start = $state<TagForm | null>(null);
  let form = $state<TagForm | null>(null);
  let mixed = $state<Set<TagField>>(new Set());
  let unlocked = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let dialog: HTMLElement | undefined = $state();

  const songs = $derived((all ?? []).filter((s) => s.state === "file"));
  const others = $derived((all ?? []).filter((s) => s.state !== "file"));
  const one = $derived(!several ? (all?.[0] ?? null) : null);
  const locked = $derived(!unlocked && songs.some((s) => isLocked(s, review.has(s.track_id))));
  const changes = $derived(start && form ? changesOf(songs, start, form) : {});
  const changed = $derived(Object.keys(changes) as TagField[]);
  const touched = $derived(!!start && !!form && Object.keys(form).some((f) => form![f as TagField] !== start![f as TagField]));

  // Downloads of the songs that have no file yet.
  const waiting = $derived(others.filter((s) => s.url && library.downloads[s.url]));
  const downloading = $derived(waiting.some((s) => ["queued", "downloading"].includes(library.downloads[s.url!].status)));
  const failedDownload = $derived(waiting.find((s) => library.downloads[s.url!].status === "failed"));
  const canDownload = $derived(library.downloadsOn && others.some((s) => s.url));

  const fail = (e: unknown) => (error = e instanceof ApiError ? e.message : String(e));

  async function load() {
    error = null;
    try {
      const got = await editor.load(ids);
      const files = got.filter((s) => s.state === "file");
      if (files.length) {
        const shared = several ? sharedForm(files) : { form: formOf(files[0]), mixed: new Set<TagField>() };
        start = shared.form;
        form = { ...shared.form };
        mixed = shared.mixed;
      }
      all = got;
    } catch (e) {
      fail(e);
    }
  }
  onMount(() => {
    dialog?.focus();
    void load();
  });

  // A finished download has a file now: the boxes open.
  let asked = $state(false);
  $effect(() => {
    if (!asked || downloading) return;
    asked = false;
    if (!untrack(() => failedDownload)) void load();
  });
  async function download() {
    await Promise.all(others.filter((s) => s.url).map((s) => library.download(s.url!, s.title)));
    // They asked to edit it: it opens ready to.
    unlocked = true;
    asked = true;
  }

  function typeIn() {
    if (!one || !metadata) return;
    editor.close();
    metadata.open([one.track_id], false, true);
  }
  function lookUp() {
    if (!metadata) return;
    editor.close();
    metadata.open(ids);
  }

  async function save() {
    if (!songs.length || !changed.length || locked || busy) return;
    busy = true;
    error = null;
    try {
      await editor.save($state.snapshot(songs) as TagSong[], $state.snapshot(changes));
      editor.close();
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }

  async function takeBack() {
    const last = one?.last_edit;
    if (!last || busy) return;
    busy = true;
    error = null;
    try {
      await editor.takeBack(last.batch);
      await load();
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }

  /** What the file says, where the box starts with something else. */
  const fileSays = (f: TagField) => {
    if (!one || !start || one.state !== "file") return null;
    const file = one.tags?.[f] ?? "";
    return file === start[f] || file === form?.[f].trim() ? null : file ? `The file says: ${file}` : "The file doesn't say.";
  };
  const siteName = (s: TagSong) => (s.source === "soundcloud" ? "SoundCloud" : s.source === "youtube" ? "YouTube" : "its site");
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && editor.close()} />

{#snippet box(f: TagField, placeholder = "")}
  <input
    bind:value={form![f]}
    aria-label={TAG_LABEL[f]}
    disabled={locked}
    maxlength="500"
    spellcheck="false"
    autocomplete="off"
    placeholder={mixed.has(f) ? "Different on each song" : placeholder}
  />
{/snippet}

{#snippet row(f: TagField, placeholder = "")}
  <label class="row">
    <span>{TAG_LABEL[f]}</span>
    <span class="value">
      {@render box(f, placeholder)}
      {#if fileSays(f)}<span class="hint">{fileSays(f)}</span>{/if}
    </span>
  </label>
{/snippet}

<!-- A click outside closes it only while nothing was typed. -->
<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" onclick={(e) => e.target === e.currentTarget && !touched && editor.close()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="tags-title" tabindex="-1" bind:this={dialog}>
    <header>
      <h2 id="tags-title">Edit tags</h2>
      {#if several}<span class="count tabular">{ids.length} songs</span>{/if}
    </header>

    {#if !all}
      {#if !error}<Loading label="Reading the tags" />{/if}
    {:else if !songs.length}
      <div class="nofile">
        {#if one}<strong>{one.title}</strong>{/if}
        {#if one?.state === "unreadable"}
          <p>The song's file can't be read ({one.problem}), so its tags can't be changed.</p>
        {:else if downloading}
          <p>Downloading. The tags open here when it's done.</p>
          <Loading label="Downloading" />
        {:else if one?.state === "missing"}
          <p>The song's file isn't where it was, so there are no tags to change.</p>
        {:else}
          <p>
            {several ? "These songs stream, so they have" : "This song streams, so it has"} no file with tags to change.{canDownload
              ? " Download first, then edit."
              : ""}
          </p>
        {/if}
        {#if failedDownload && !downloading}
          <p class="error" role="alert"><Said text={library.downloads[failedDownload.url!].error ?? "The download failed."} /></p>
        {/if}
        {#if one && metadata && !downloading && one.state !== "unreadable"}
          <p class="quiet">You can also type details in for Murmur only. The site's own are kept underneath.</p>
        {/if}
      </div>
    {:else if form}
      {#if locked}
        <div class="notice" role="status">
          <span>
            {one ? `This song's details come from ${siteName(one)}` : "Some of these songs' details come from their site"}, and are meant to match it.
          </span>
          {#if metadata}<button class="text-button" onclick={lookUp}>Look up metadata…</button>{/if}
          <button class="text-button" onclick={() => (unlocked = true)}>Edit anyway</button>
        </div>
      {/if}
      {#if others.length}
        <div class="notice" role="status">
          <span>
            {#if downloading}
              Downloading {others.length === 1 ? "one of these songs" : `${others.length} of these songs`}…
            {:else}
              {others.length} of these songs {others.length === 1 ? "has" : "have"} no file here and will stay as {others.length === 1 ? "it is" : "they are"}.
            {/if}
          </span>
          {#if canDownload && !downloading && !touched}
            <button class="text-button" onclick={download}>Download first</button>
          {/if}
        </div>
      {/if}
      <form
        id="tags-form"
        onsubmit={(e) => {
          e.preventDefault();
          void save();
        }}
      >
        {#if one}{@render row("title")}{/if}
        {@render row("artist", "Semicolon between names")}
        {@render row("album")}
        {@render row("album_artist")}
        <div class="row">
          <span>{one ? "Track" : TAG_LABEL.track_total}</span>
          <span class="value numbers">
            {#if one}
              {@render box("track")}
              <span class="of">of</span>
            {/if}
            {@render box("track_total")}
            <span class="of disc">Disc</span>
            {@render box("disc")}
            <span class="of">of</span>
            {@render box("disc_total")}
          </span>
        </div>
        {@render row("date", "2024, 2024-05 or 2024-05-16")}
        {@render row("genre", "Semicolon between genres")}
        <!-- Enter in any box saves. -->
        <button type="submit" hidden aria-hidden="true" tabindex="-1">Save</button>
      </form>
      <p class="quiet" aria-live="polite">
        {#if changed.length && !locked}
          Save changes the {changed.map((f) => TAG_LABEL[f].toLowerCase()).join(", ")} in {songs.length === 1
            ? "the song's file"
            : `${songs.length} files`}. A copy from before is kept for 30 days.
        {:else}
          Nothing to save yet.
        {/if}
      </p>
    {/if}

    {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}

    <div class="buttons">
      {#if one?.state === "file" && one.last_edit?.can_undo && !touched}
        <button class="ghost" disabled={busy} title="Put the file back as it was before the last edit" onclick={takeBack}>Undo last edit</button>
      {/if}
      <span class="grow"></span>
      <button class="ghost" onclick={() => editor.close()}>{songs.length ? "Cancel" : "Close"}</button>
      {#if songs.length}
        <button class="primary" disabled={busy || locked || !changed.length} onclick={save}>Save</button>
      {:else if all && !downloading}
        {#if one && metadata && one.state !== "unreadable"}
          <button class="ghost" onclick={typeIn}>Type it in…</button>
        {/if}
        {#if canDownload}<button class="primary" onclick={download}>Download first</button>{/if}
      {/if}
    </div>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 20;
    display: grid;
    grid-template-rows: minmax(0, 1fr);
    place-items: center;
    background: var(--color-overlay);
    backdrop-filter: var(--overlay-filter);
  }
  .dialog {
    width: calc(var(--dialog-width) * 1.4);
    max-width: calc(100% - var(--space-8));
    max-height: calc(100% - var(--space-8));
    overflow-y: auto;
    padding: var(--space-6);
    background: var(--color-float);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-float);
    outline: none;
  }
  header {
    display: flex;
    align-items: baseline;
    gap: var(--space-3);
    margin-bottom: var(--space-5);
  }
  h2 {
    margin: 0;
    flex: 1;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .count,
  .quiet {
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  .quiet {
    margin: var(--space-4) 0 0;
  }
  .nofile p {
    margin: var(--space-2) 0 0;
    color: var(--color-text-secondary);
  }
  .notice {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    margin-bottom: var(--space-4);
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .notice span {
    flex: 1;
  }
  .text-button {
    flex: none;
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text);
    font: inherit;
    font-weight: var(--font-weight-medium);
  }
  .text-button:hover {
    text-decoration: underline;
  }
  form {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
  .row {
    display: grid;
    grid-template-columns: calc(var(--art-sm) * 2.5) 1fr;
    align-items: baseline;
    gap: var(--space-3);
  }
  .row > span:first-child,
  .of {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .value {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
  }
  .numbers {
    flex-direction: row;
    align-items: baseline;
    gap: var(--space-2);
  }
  .disc {
    margin-left: var(--space-5);
  }
  .hint {
    font-size: var(--font-size-xs);
    color: var(--color-text-tertiary);
    overflow-wrap: anywhere;
  }
  input {
    width: 100%;
    min-width: 0;
    padding: var(--space-2) var(--space-3);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    color: var(--color-text);
    font: inherit;
  }
  input:disabled {
    border-color: transparent;
    color: var(--color-text-secondary);
  }
  .error {
    margin: var(--space-3) 0 0;
    color: var(--color-danger);
    font-size: var(--font-size-sm);
  }
  .buttons {
    display: flex;
    gap: var(--space-3);
    margin-top: var(--space-5);
  }
  .grow {
    flex: 1;
  }
  .buttons button {
    height: var(--button-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    font-weight: var(--font-weight-bold);
  }
  .buttons button:disabled {
    opacity: 0.5;
  }
  .ghost {
    background: transparent;
    color: var(--color-text);
  }
  .ghost:hover:not(:disabled) {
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
