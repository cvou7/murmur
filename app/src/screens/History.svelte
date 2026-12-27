<script lang="ts">
  // History: every song that started playing, newest first,
  // grouped by day, from files, YouTube Music and SoundCloud alike. Made for
  // finding a song heard once and never saved, so it keeps even songs
  // skipped at once. Rows act like any song list: double-click plays, the
  // usual song menu, Ctrl/Shift to pick several. Plays imported from Last.fm
  // or ListenBrainz are listed too, marked with where they came from.
  import Said from "../components/Said.svelte";
  import { keep, kept } from "../lib/keep";
  import { onMount } from "svelte";
  import { get } from "../lib/api";
  import { PagedList, nearEnd } from "../lib/paged.svelte";
  import { asRow, byDay } from "../lib/history";
  import type { HistoryEntry, Track } from "../lib/types";
  import type { View } from "../lib/view.svelte";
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

  const days = $derived(byDay(list.items));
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
    <ListSearch bind:value={findText} label="Search in History" />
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
      {#each days as day (day.key)}
        <section>
          <h2>{day.label}</h2>
          <TrackList
            tracks={day.entries.map((e) => asRow(e, library))}
            label={`Played ${day.label}`}
            showPlays
            keepSite
            repeats
            onArtist={searchOn ? (a, n) => view.openArtist({ ...a, name: n }) : undefined}
            onRelease={searchOn ? (k, t) => view.openRelease({ ...k, name: t }) : undefined}
            onPlaylist={(p) => view.openPlaylist(p)}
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
