<script lang="ts">
  // Import > Murmur playlist: pick a .murmur-playlist file, see
  // what comes back and how, then Import. The file is only read; nothing is
  // saved until Import, and it all goes in at once or not at all.
  import Said from "./Said.svelte";
  import { formatDate } from "../lib/dates";
  import Loading from "./Loading.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import * as y from "../lib/murmurplaylist";
  import type { View } from "../lib/view.svelte";

  let { view }: { view: View } = $props();
  const library = useLibrary();
  const playlists = usePlaylists();

  let path = $state<string | null>(null);
  let preview = $state<y.Preview | null>(null);
  let reading = $state(false);
  let working = $state(false);
  let error = $state<string | null>(null);
  let showGone = $state(false);

  const gone = $derived(
    preview?.playlists.flatMap((p) => p.songs.filter((s) => s.outcome === "unavailable").map((s) => ({ ...s, list: p.name }))) ?? [],
  );

  async function choose() {
    const chosen = await y.pickFile();
    if (!chosen) return;
    path = chosen;
    preview = null;
    error = null;
    reading = true;
    try {
      preview = await y.preview(chosen);
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      reading = false;
    }
  }

  async function doImport() {
    if (!path || !preview) return;
    working = true;
    error = null;
    try {
      const r = await y.runImport(path);
      await playlists?.load();
      if (playlists) playlists.version++;
      const name = preview.name;
      const kind = preview.kind;
      preview = null;
      path = null;
      library.notice = `Imported ${name}. ${y.summary(r.totals)}`;
      await library.offerDownloads(r.new_tracks);
      if (kind === "folder" && r.folder_ids[0] != null) view.openFolder({ id: r.folder_ids[0], name });
      else if (r.playlist_ids[0] != null) view.openPlaylist({ id: r.playlist_ids[0], name });
    } catch (e) {
      error = `Nothing was imported: ${e instanceof Error ? e.message : String(e)}`;
    } finally {
      working = false;
    }
  }

</script>

<div class="murmur">
  <p class="detail">
    A Murmur playlist file keeps each song's link, its place in the list and whether it was downloaded. Songs with a link come
    back (streaming, until you download them); local-only files from another computer can't, and are kept by name so you can see
    what was there.
  </p>
  <div class="row">
    <button class="primary" disabled={reading || working} onclick={choose}>Choose a file…</button>
    {#if path}<span class="path" title={path}>{path}</span>{/if}
  </div>
  {#if reading}<Loading label="Reading the file" />{/if}

  {#if preview}
    {@const t = preview.totals}
    <div class="summary">
      <h2>{preview.name}</h2>
      <span class="detail">
        {preview.kind === "folder" ? `Folder · ${t.playlists} ${t.playlists === 1 ? "playlist" : "playlists"}` : "Playlist"} ·
        {t.songs.toLocaleString()} {t.songs === 1 ? "song" : "songs"}{#if formatDate(preview.exported_at)} · saved {formatDate(preview.exported_at)}{/if}
      </span>
      <ul class="counts">
        <li><strong>{t.library.toLocaleString()}</strong> already in your library</li>
        <li>
          <strong>{t.stream.toLocaleString()}</strong> come back streaming{#if t.were_downloaded}
            <span class="detail">({t.were_downloaded.toLocaleString()} were downloaded there; you're asked whether to download them here)</span>{/if}
        </li>
        {#if t.unavailable}
          <li class="warn">
            <strong>{t.unavailable.toLocaleString()}</strong> local-only {t.unavailable === 1 ? "file" : "files"} can't come back
            <button class="text-button" onclick={() => (showGone = !showGone)}>{showGone ? "Hide" : "Show"}</button>
          </li>
        {/if}
      </ul>
      {#if showGone}
        <ul class="gone">
          {#each gone as s, i (i)}
            <li>
              <span>{s.title}{#if s.artist} · {s.artist}{/if}</span>
              <span class="detail">{s.file_name ?? ""}{#if preview.kind === "folder"} · {s.list}{/if}</span>
            </li>
          {/each}
        </ul>
      {/if}
      <div class="row">
        <button class="primary" disabled={working} onclick={doImport}>Import</button>
        <button class="ghost" disabled={working} onclick={() => ((preview = null), (path = null))}>Cancel</button>
      </div>
      {#if working}<Loading label="Importing" />{/if}
    </div>
  {/if}
  {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
</div>

<style>
  .murmur {
    max-width: var(--content-max);
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }
  .detail {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-width: 0;
  }
  .path {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .summary {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-5);
    border-radius: var(--radius-lg);
    background: var(--color-surface);
  }
  h2 {
    margin: 0;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .counts,
  .gone {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
  .gone li {
    display: flex;
    flex-direction: column;
    padding-left: var(--space-4);
  }
  .warn strong,
  .error {
    color: var(--color-warning);
  }
  .text-button {
    margin-left: var(--space-2);
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-secondary);
    font: inherit;
    font-size: var(--font-size-sm);
    text-decoration: underline;
  }
  .primary,
  .ghost {
    flex: none;
    height: var(--button-height);
    padding: 0 var(--space-5);
    border-radius: var(--radius-pill);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
  }
  .primary {
    border: none;
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .primary:hover:not(:disabled) {
    background: var(--color-primary-bg-hover);
  }
  .ghost {
    border: var(--border-width) solid var(--color-border-strong);
    background: transparent;
  }
  .ghost:hover:not(:disabled) {
    background: var(--color-surface-hover);
  }
</style>
