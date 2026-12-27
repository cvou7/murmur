<script lang="ts">
  // On a playlist that came from an import: how many songs weren't found,
  // and, opened, the same rows as the import's review to find them with.
  // A song found goes into the playlist where it was in the source.
  import ImportRow from "./ImportRow.svelte";
  import Said from "./Said.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import * as pi from "../lib/playlistimport";
  import type { Playlist } from "../lib/types";

  let { playlist, searchOn }: { playlist: Playlist; searchOn: boolean } = $props();
  const library = useLibrary();
  const playlists = usePlaylists()!;

  let imp = $state<pi.Import | null>(null);
  let rows = $state<{ row: pi.Row; kept: pi.LeftOut }[]>([]);
  let open = $state(false);
  let error = $state<string | null>(null);

  const id = $derived(playlist.id);

  $effect(() => {
    const want = id;
    imp = null;
    rows = [];
    open = false;
    error = null;
    pi.importFor(want).then(
      (found) => {
        // A deleted playlist's number can be used again: an import older
        // than the playlist belongs to the one before it.
        if (want !== id || !found?.record?.left_out || found.imported_at < playlist.created_at) return;
        imp = found;
        rows = pi.notFound(found.record).map((kept) => ({ row: pi.rowOf(kept), kept }));
      },
      () => undefined, // The import module is off.
    );
  });

  const fail = (e: unknown) => (error = e instanceof Error ? e.message : String(e));

  function drop(kept: pi.LeftOut) {
    rows = rows.filter((r) => r.kept !== kept);
  }

  async function forget(kept: pi.LeftOut) {
    if (!imp) return;
    try {
      imp = await pi.settle(imp.id, kept);
      drop(kept);
    } catch (e) {
      fail(e);
    }
  }

  /** Adds the song the row now has to the playlist. */
  async function picked(row: pi.Row, kept: pi.LeftOut) {
    const c = row.choice;
    if (!imp || !c || c.kind === "skip") return;
    error = null;
    try {
      let trackId: number;
      let added = false;
      if (c.kind === "library") trackId = c.song.track_id;
      else {
        const [t] = await library.addMany([c.song]);
        if (!t) throw new Error("The song couldn't be added.");
        trackId = t.id;
        added = !c.song.library;
      }
      const at = pi.placeFor(imp.record, kept.index, playlist.entries.map((e) => e.track.id));
      if (!(await playlists.addTracks(playlist, [trackId], at))) throw new Error("The song couldn't be added.");
      imp = await pi.settle(imp.id, kept, trackId, added);
      drop(kept);
    } catch (e) {
      row.choice = null;
      fail(e);
    }
  }
</script>

{#if rows.length}
  <section class="missing" aria-label="Songs that weren't found">
    <div class="bar">
      <span>
        <strong>{rows.length.toLocaleString()} {rows.length === 1 ? "song wasn't" : "songs weren't"} found</strong>
        <span class="detail">when this was imported from {imp?.record.site}</span>
      </span>
      <button class="ghost" aria-expanded={open} onclick={() => (open = !open)}>{open ? "Hide" : "Show"}</button>
    </div>
    {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
    {#if open}
      <ol>
        {#each rows as { row, kept } (kept)}
          <ImportRow
            {row}
            {searchOn}
            last={{ label: "Remove from this list", run: () => void forget(kept) }}
            onPicked={(r) => void picked(r, kept)}
            onError={fail}
          />
        {/each}
      </ol>
    {/if}
  </section>
{/if}

<style>
  .missing {
    margin-bottom: var(--space-4);
    padding: 0 var(--space-4);
    border: var(--border-width) solid var(--color-border);
    border-radius: var(--radius-md);
  }
  .bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-3) 0;
  }
  strong {
    color: var(--color-warning);
    font-weight: var(--font-weight-medium);
  }
  .detail {
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  ol {
    max-height: var(--missing-list-height);
    overflow-y: auto;
    margin: 0;
    padding: 0;
    border-top: var(--border-width) solid var(--color-border);
    list-style: none;
  }
  .ghost {
    flex: none;
    height: var(--button-height);
    padding: 0 var(--space-5);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: transparent;
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
  }
  .ghost:hover {
    background: var(--color-surface-hover);
  }
  .error {
    color: var(--color-danger);
    font-size: var(--font-size-sm);
  }
</style>
