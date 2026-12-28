<script lang="ts">
  // History: every song that started playing, newest first,
  // grouped by day, from files, YouTube Music and SoundCloud alike. Made for
  // finding a song heard once and never saved, so it keeps even songs
  // skipped at once. Rows act like any song list: double-click plays, the
  // usual song menu, Ctrl/Shift to pick several. Entries can be deleted from
  // that menu, with the Delete key, or a whole stretch of time at once. Plays imported from Last.fm
  // or ListenBrainz are listed too, marked with where they came from.
  import Said from "../components/Said.svelte";
  import { keep, kept } from "../lib/keep";
  import { onMount } from "svelte";
  import { get, post } from "../lib/api";
  import { useLibrary } from "../lib/library.svelte";
  import { usePlayer } from "../lib/player.svelte";
  import { PagedList, nearEnd } from "../lib/paged.svelte";
  import { asRow, byDay, restored } from "../lib/history";
  import type { HistoryEntry, SearchResult, Track, WhichHistory } from "../lib/types";
  import type { View } from "../lib/view.svelte";
  import DeleteHistoryDialog from "../components/DeleteHistoryDialog.svelte";
  import { Selection } from "../lib/selection.svelte";
  import ListSearch from "../components/ListSearch.svelte";
  import Loading from "../components/Loading.svelte";
  import Skeleton from "../components/Skeleton.svelte";
  import TrackList from "../components/TrackList.svelte";

  let { view, searchOn = false }: { view: View; searchOn?: boolean } = $props();

  const PAGE = 100;
  let findText = $state("");
  /** What the list was last asked for, so a slow answer to old words is dropped. */
  let asked = $state("");

  const list = new PagedList<HistoryEntry>(async (offset) => {
    const q = encodeURIComponent(asked);
    const r = await get<{ plays: HistoryEntry[]; more: boolean }>(`/api/playback/plays/history?q=${q}&limit=${PAGE}&offset=${offset}`);
    return { results: r.plays, more: r.more };
  }, (e) => e.key);

  // Library songs, so a played song that's in the library acts like one.
  let library = $state(kept<Map<number, Track>>("history:library") ?? new Map<number, Track>());
  async function loadLibrary() {
    try {
      const all: Track[] = [];
      for (;;) {
        const r = await get<{ tracks: Track[]; total: number }>(`/api/tracks?limit=500&offset=${all.length}`);
        all.push(...r.tracks);
        if (r.tracks.length < 500 || all.length >= r.total) break;
      }
      library = new Map(all.map((t) => [t.id, t]));
      keep("history:library", library);
    } catch {
      // Without it, songs show by the names History kept.
    }
  }

  onMount(() => {
    asked = "";
    // Back on History: every page that had been read, then asked again quietly.
    const had = kept<{ items: HistoryEntry[]; more: boolean }>("history:plays");
    if (had) {
      list.items = had.items;
      list.more = had.more;
      list.state = "done";
      void list.refresh();
    } else void list.start();
    void loadLibrary();
  });

  // Searching asks the backend, a moment after typing stops.
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const q = findText.trim();
    if (q === asked) return;
    clearTimeout(timer);
    timer = setTimeout(() => {
      asked = q;
      void list.start(true);
    }, 250);
    return () => clearTimeout(timer);
  });

  $effect(() => {
    if (list.state === "done" && asked === "") keep("history:plays", { items: list.items, more: list.more });
  });

  const store = useLibrary();
  const player = usePlayer();
  let choosing = $state(false);

  async function remove(which: WhichHistory) {
    choosing = false;
    try {
      const r = await post<{ removed: number; undo: number }>("/api/playback/plays/history/delete", { which });
      if (!r.removed) return store.say("Nothing in History from then.");
      const what = r.removed === 1 ? "1 play" : `${r.removed} plays`;
      store.undo?.push(`Deleted ${what} from History, play counts and Stats`, async () => {
        await post("/api/playback/plays/history/restore", { undo: r.undo });
        for (const tell of restored) tell();
      });
      // Entries gone from the middle shift the later pages: ask again.
      if (typeof which !== "string" && "keys" in which) {
        list.items = list.items.filter((e) => !which.keys.includes(e.key));
      }
      if (list.items.length) await list.refresh();
      else await list.start(true);
      void player?.loadPlays();
    } catch (e) {
      store.say(e);
    }
  }

  onMount(() => {
    const again = () => void list.start(true).then(() => player?.loadPlays());
    restored.add(again);
    return () => restored.delete(again);
  });

  const days = $derived(byDay(list.items));
  // One selection over all the days: every row, each known by its entry's key.
  const sections = $derived.by(() => {
    let start = 0;
    return days.map((day) => {
      const rows = day.entries.map((e) => asRow(e, library));
      start += rows.length;
      return { ...day, rows, start: start - rows.length };
    });
  });
  const allRows = $derived(sections.flatMap((s) => s.rows));
  const allKeys = $derived(list.items.map((e) => e.key));
  const selection = new Selection<string>();

  function removeRows(rs: SearchResult[]) {
    const keyOf = new Map(allRows.map((r, i) => [r, allKeys[i]]));
    void remove({ keys: rs.map((r) => keyOf.get(r)).filter((k) => k != null) });
  }
  const noun = $derived(list.items.length === 1 ? "song" : "songs");
</script>

<div class="screen">
  <header>
    <div>
      <h1>History</h1>
      {#if list.state === "done" && list.items.length}
        <p class="count tabular">{list.items.length}{list.more ? "+" : ""} {noun}{asked ? " found" : ""}</p>
      {/if}
    </div>
    <div class="tools">
      <!-- Also with nothing listed: removed songs keep their history aside. -->
      {#if list.state === "done"}
        <button class="delete" onclick={() => (choosing = true)}>Delete history…</button>
      {/if}
      <ListSearch bind:value={findText} label="Search in History" />
    </div>
  </header>

  <div class="scroll" data-scroll>
    {#if list.state === "loading"}
      <Skeleton count={8} label="Loading history" />
    {:else if list.state === "error"}
      <p class="error" role="alert"><Said text={list.error} /></p>
    {:else if !list.items.length}
      <p class="empty">
        {asked ? `Nothing in your history matches “${asked}”.` : "Nothing played yet. Every song you play shows up here, newest first."}
      </p>
    {:else}
      {#each sections as day (day.key)}
        <section>
          <h2>{day.label}</h2>
          <TrackList
            tracks={day.rows}
            label={`Played ${day.label}`}
            showPlays
            keepSite
            onArtist={searchOn ? (a, n) => view.openArtist({ ...a, name: n }) : undefined}
            onRelease={searchOn ? (k, t) => view.openRelease({ ...k, name: t }) : undefined}
            onPlaylist={(p, at) => view.openPlaylist(p, at)}
            extra={(rs) => [{ label: rs.length > 1 ? "Delete plays" : "Delete play", run: () => removeRows(rs) }]}
            onDelete={removeRows}
            group={{ selection, rows: allRows, keys: allKeys, start: day.start }}
          />
        </section>
      {/each}
      {#if list.moreError}
        <p class="error" role="alert"><Said text={list.moreError} /></p>
      {:else if list.loadingMore}
        <Loading label="Loading more" />
      {:else if list.more}
        <span class="marker" use:nearEnd={() => void list.loadMore()}></span>
      {/if}
    {/if}
  </div>
</div>

{#if choosing}
  <DeleteHistoryDialog onDelete={(which) => void remove(which)} onClose={() => (choosing = false)} />
{/if}

<style>
  .screen {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    padding: var(--space-6) var(--space-6) 0;
  }
  header {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: var(--space-4);
    margin-bottom: var(--space-5);
  }
  .tools {
    display: flex;
    align-items: center;
    gap: var(--space-4);
  }
  .delete {
    height: var(--button-height);
    padding: 0 var(--space-4);
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-bold);
  }
  .delete:hover {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  h1 {
    margin: 0;
    font-size: var(--font-size-xxl);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
  }
  h2 {
    margin: var(--space-5) 0 var(--space-2);
    padding: 0 var(--space-4);
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  section:first-child h2 {
    margin-top: 0;
  }
  .count,
  .empty {
    margin: 0;
    color: var(--color-text-tertiary);
  }
  .empty {
    max-width: var(--description-width);
  }
  .error {
    color: var(--color-danger, var(--color-text-secondary));
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding-bottom: var(--space-6);
  }
  .marker {
    display: block;
    height: var(--border-width);
  }
</style>
