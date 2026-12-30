<script lang="ts">
  // Leftover files, in Clean up: music files in the library folders with
  // no song in the library, and why. Each can go to the Recycle Bin, be added
  // to the library again, or be left where it is, which sets it aside in a
  // fold below. Deleting always asks first, and Undo brings the files back.
  import { onMount } from "svelte";
  import { Leftovers, fileName, filesText, folderOf, totalText, whyText, type Leftover } from "../lib/leftovers.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { formatSize } from "../lib/songinfo";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import Loading from "./Loading.svelte";
  import Said from "./Said.svelte";

  const left = new Leftovers(useLibrary());
  onMount(() => void left.load());

  /** Files drawn at once; the rest come with "Show more". */
  const PAGE = 100;
  let shown = $state(PAGE);
  let showKept = $state(false);
  let deleting = $state<string[] | null>(null);

  const open = $derived(left.open);
  const picked = $derived(new Set(left.picked));
  const all = $derived(open.length > 0 && open.every((l) => picked.has(l.path)));
  const chosen = $derived((left.files ?? []).filter((l) => picked.has(l.path)));

  function answer(yes: boolean) {
    const paths = deleting;
    deleting = null;
    if (yes && paths) void left.delete(paths);
  }
</script>

{#snippet row(l: Leftover)}
  <li>
    <label>
      <input type="checkbox" checked={picked.has(l.path)} disabled={left.busy} onchange={(e) => left.pick([l.path], e.currentTarget.checked)} aria-label={`Select ${fileName(l.path)}`} />
      <span class="names">
        <span class="title">{fileName(l.path)}</span>
        <span class="line">{whyText(l)}</span>
        <span class="path tabular">{formatSize(l.size)} · {folderOf(l.path)}</span>
      </span>
    </label>
    <div class="actions">
      <button class="text-button" onclick={() => left.reveal(l.path)}>Show in folder</button>
      <button class="text-button" disabled={left.busy} onclick={() => left.leave([l.path], !l.kept)}>{l.kept ? "List it again" : "Leave it"}</button>
      <button class="text-button" disabled={left.busy} onclick={() => left.add([l.path])}>Add back</button>
      <button class="text-button" disabled={left.busy} onclick={() => (deleting = [l.path])}>Delete…</button>
    </div>
  </li>
{/snippet}

<section class="leftovers" aria-labelledby="leftover-files">
  <h2 id="leftover-files">Leftover files <span class="count tabular">{left.files ? open.length.toLocaleString() : ""}</span></h2>
  {#if left.error}
    <p class="error" role="alert"><Said text={left.error} /></p>
  {:else if !left.files}
    <Loading />
  {:else}
    <p class="lede">
      {open.length
        ? "Music files on your computer that aren't in your library. They do no harm, and only take up space."
        : left.kept.length
          ? "No other music file is left over."
          : "Every music file in your folders is in your library."}
    </p>
    {#if open.length || chosen.length}
      <div class="bar">
        <label class="all">
          <input type="checkbox" checked={all} disabled={left.busy} onchange={(e) => left.pick(open.map((l) => l.path), e.currentTarget.checked)} />
          <span class="tabular">{chosen.length ? `${totalText(chosen)} selected` : `Select all (${totalText(open)})`}</span>
        </label>
        {#if chosen.length}
          <div class="bar-actions">
            {#if chosen.some((l) => !l.kept)}
              <button class="button" disabled={left.busy} onclick={() => left.leave(chosen.filter((l) => !l.kept).map((l) => l.path))}>Leave</button>
            {/if}
            <button class="button" disabled={left.busy} onclick={() => left.add([...left.picked])}>Add back</button>
            <button class="button" disabled={left.busy} onclick={() => (deleting = [...left.picked])}>Delete…</button>
          </div>
        {/if}
      </div>
    {/if}
    <ul aria-label="Leftover files">
      {#each open.slice(0, shown) as l (l.path)}{@render row(l)}{/each}
    </ul>
    {#if open.length > shown}
      <button class="text-button more" onclick={() => (shown += PAGE)}>Show more</button>
    {/if}
    {#if left.kept.length}
      <button class="text-button more tabular" aria-expanded={showKept} onclick={() => (showKept = !showKept)}>
        {showKept ? "Hide" : "Show"} {filesText(left.kept.length)} you left where {left.kept.length === 1 ? "it is" : "they are"}
      </button>
      {#if showKept}
        <ul aria-label="Files you left">
          {#each left.kept as l (l.path)}{@render row(l)}{/each}
        </ul>
      {/if}
    {/if}
  {/if}
</section>

{#if deleting}
  <ConfirmDialog
    title={deleting.length === 1 ? `Delete ${fileName(deleting[0])}?` : `Delete ${filesText(deleting.length)}?`}
    note={`${deleting.length === 1 ? "It goes" : "They go"} to the Recycle Bin. You can get ${deleting.length === 1 ? "it" : "them"} back with Undo (Ctrl+Z) or from there. No song in your library uses ${deleting.length === 1 ? "it" : "them"}.`}
    confirm={deleting.length === 1 ? "Delete file" : "Delete files"}
    onAnswer={answer}
  />
{/if}

<style>
  h2 {
    margin: 0;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .count {
    margin-left: var(--space-2);
    color: var(--color-text-tertiary);
    font-weight: var(--font-weight-regular);
  }
  .lede {
    margin: var(--space-1) 0 0;
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-4);
    min-height: var(--button-height);
    margin-top: var(--space-4);
  }
  .bar-actions,
  .actions {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-4);
    margin-left: auto;
  }
  .bar-actions {
    gap: var(--space-3);
  }
  ul {
    margin: var(--space-3) 0 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2) var(--space-5);
    padding: var(--space-3) 0;
  }
  label {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    min-width: 0;
    cursor: pointer;
  }
  li label {
    flex: 1 1 var(--list-search-width);
  }
  .all {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  input {
    flex: none;
    margin: 0;
    accent-color: var(--color-primary-bg);
  }
  .names {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .title {
    font-weight: var(--font-weight-medium);
  }
  .line {
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .path {
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  .button {
    flex: none;
    padding: var(--space-2) var(--space-5);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: none;
    color: var(--color-text);
    font: inherit;
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    cursor: pointer;
  }
  .button:hover:not(:disabled) {
    background: var(--color-surface-hover);
  }
  .text-button {
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-secondary);
    font: inherit;
    font-size: var(--font-size-sm);
    cursor: pointer;
  }
  .text-button:hover:not(:disabled) {
    color: var(--color-text);
    text-decoration: underline;
  }
  .more {
    display: block;
    margin-top: var(--space-4);
  }
  button:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .error {
    margin: var(--space-2) 0 0;
    color: var(--color-danger);
    font-size: var(--font-size-sm);
  }
</style>
