<script lang="ts">
  // The Library pill on the Search screen: songs already in the library that
  // match the search, by title, artist, album or producer. Nothing is asked of YouTube Music or SoundCloud, so it
  // works offline and when a site refuses to answer (a VPN's bot check).
  import Said from "./Said.svelte";
  import { hasFile } from "../lib/track";
  import { onMount } from "svelte";
  import Skeleton from "./Skeleton.svelte";
  import Cover from "./Cover.svelte";
  import Icon from "./Icon.svelte";
  import SongStatus from "./SongStatus.svelte";
  import SourceMark from "./SourceMark.svelte";
  import LibraryArtists from "./LibraryArtists.svelte";
  import LibraryAlbum from "./LibraryAlbum.svelte";
  import LibraryTitle from "./LibraryTitle.svelte";
  import FoundBy from "./FoundBy.svelte";
  import CreditsLeft from "./CreditsLeft.svelte";
  import RowMenu, { type MenuEntry } from "./RowMenu.svelte";
  import { ApiError, get } from "../lib/api";
  import { usePlayer, formatTime } from "../lib/player.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { useArtists } from "../lib/artists.svelte";
  import { useSongCredits } from "../lib/songcredits.svelte";
  import { useRatings } from "../lib/ratings.svelte";
  import { usePrivacy } from "../lib/privacy.svelte";
  import { useBattles } from "../lib/battle.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import { useLater } from "../lib/later.svelte";
  import { endSongDrag, startSongDrag } from "../lib/drag.svelte";
  import { findInLibrary, LIBRARY_LIMIT } from "../lib/libraryfind";
  import { resultStatus, siteOf, sourceMark } from "../lib/search";
  import { Selection, onRowItself, selectionKeys, selectionTitle } from "../lib/selection.svelte";
  import { libraryGo } from "../lib/goto";
  import { songMenu, trackSong } from "../lib/songmenu";
  import type { Track } from "../lib/types";
  import type { View } from "../lib/view.svelte";

  let {
    query,
    view,
    inLyrics = false,
    producers = false,
    onCount,
  }: { query: string; view: View; inLyrics?: boolean; /** Producers match the search. */ producers?: boolean; onCount?: (n: number | null) => void } = $props();

  const player = usePlayer();
  const library = useLibrary();
  const artists = useArtists();
  // Null when the song credits module is off: nothing is found by producer then.
  const credits = useSongCredits();
  const ratings = useRatings();
  const privacy = usePrivacy();
  const battles = useBattles();
  const playlists = usePlaylists();
  const later = useLater();

  const PAGE = 5000;
  let tracks = $state<Track[]>([]);
  let loaded = $state(false);
  let error = $state<string | null>(null);

  async function load() {
    try {
      const all: Track[] = [];
      for (;;) {
        const r = await get<{ tracks: Track[]; total: number }>(`/api/tracks?limit=${PAGE}&offset=${all.length}`);
        all.push(...r.tracks);
        if (r.tracks.length < PAGE || all.length >= r.total) break;
      }
      tracks = all;
      error = null;
    } catch (e) {
      error = e instanceof ApiError ? e.message : String(e);
    } finally {
      loaded = true;
    }
  }
  onMount(load);

  // Reload when a song is added, removed or finishes downloading.
  let seenVersion = library.version;
  $effect(() => {
    const v = library.version;
    if (v !== seenVersion) {
      seenVersion = v;
      void load();
    }
  });

  const result = $derived(findInLibrary(tracks, query, credits?.names));
  const shown = $derived(result.found);
  $effect(() => onCount?.(loaded && !error ? result.total : null));

  const playable = (t: Track) => hasFile(t) || t.source_url != null;
  const order = $derived(shown.map((t) => t.id));
  const selection = new Selection<number>();
  $effect(() => selection.keep(order));

  function picked(id: number): Track[] {
    const byId = new Map(shown.map((t) => [t.id, t]));
    return selection
      .target(id, order)
      .map((k) => byId.get(k))
      .filter((t) => t != null);
  }

  /** Plays the song, then the other matches after it. */
  function play(id: number) {
    if (!player) return;
    const list = shown.filter(playable);
    const start = list.findIndex((t) => t.id === id);
    if (start >= 0)
      player.playTracks(
        list.map((t) => t.id),
        start,
        undefined,
        true,
      );
  }

  function rowDragStart(e: DragEvent, id: number) {
    const ts = picked(id);
    if (!ts.length) return;
    startSongDrag(e, { kind: "tracks", ids: ts.map((t) => t.id), label: ts.length === 1 ? ts[0].title : `${ts.length} songs` });
  }

  let menu = $state<{ x: number; y: number; items: MenuEntry[]; title?: string | null } | null>(null);
  async function openMenu(e: MouseEvent, t: Track) {
    e.preventDefault();
    const { clientX: x, clientY: y } = e;
    const ts = picked(t.id);
    if (!ts.length) return;
    const one = ts.length === 1 ? ts[0] : null;
    const items = songMenu(
      ts.map((s) => trackSong(s, library)),
      {
        player,
        library,
        ratings,
        privacy,
        battles,
        playlists,
        later,
        play: one ? () => play(one.id) : () => player?.playTracks(ts.filter(playable).map((s) => s.id)),
        ...libraryGo(one, view, artists),
        inPlaylists: one && playlists ? await playlists.inMenu(one.id, (p, at) => view.openPlaylist(p, at)) : null,
      },
    );
    menu = { x, y, items, title: selectionTitle(ts.length) };
  }
</script>

{#if !loaded}
  <Skeleton label="Searching your library" />
{:else if error}
  <p class="error" role="alert"><Said text={error} /></p>
{:else if result.total === 0}
  <p class="quiet">
    {inLyrics ? `No titles, artists or albums of yours match “${query}”.` : `Nothing in your library for “${query}”.`}
  </p>
  <CreditsLeft {view} />
{:else}
  <div class="head row" aria-hidden="true">
    <span></span>
    <span>Title</span>
    <span>Artist</span>
    <span>Album</span>
    <span class="right">Length</span>
    <span>Status</span>
    <span>Source</span>
    <span></span>
  </div>
  <ul class="list" aria-label="Library results">
    {#each shown as t, n (t.id)}
      {@const current = player?.isCurrentSong(t) ?? false}
      {@const st = resultStatus(
        { library: { track_id: t.id, downloaded: hasFile(t) } },
        t.source_url ? library.downloads[t.source_url] : undefined,
      )}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
      <li
        class="row"
        class:current
        class:selected={selection.has(t.id)}
        aria-current={current ? "true" : undefined}
        draggable={playlists ? "true" : undefined}
        ondragstart={(ev) => rowDragStart(ev, t.id)}
        ondragend={endSongDrag}
        data-row={n}
        onmousedown={(ev) => selection.sweep(ev, n, order)}
        onclick={(ev) => onRowItself(ev) && selection.click(ev, t.id, order)}
        ondblclick={(ev) => onRowItself(ev) && play(t.id)}
        oncontextmenu={(e) => openMenu(e, t)}
      >
        {#if player}
          <button class="cover-play" title="Play" aria-label={`Play ${t.title}`} onclick={() => play(t.id)}>
            <Cover trackId={t.id} size="xs" />
            <span class="overlay"><Icon name="play" size="sm" filled /></span>
          </button>
        {:else}
          <Cover trackId={t.id} size="xs" />
        {/if}
        <span class="title" title={t.title}><LibraryTitle track={t} {view} /><FoundBy track={t} text={query} below /></span>
        <span class="dim" title={t.artist ?? ""}><LibraryArtists track={t} {view} /></span>
        <span class="dim" title={t.album ?? ""}><LibraryAlbum track={t} {view} /></span>
        <span class="dim tabular right">{t.duration != null ? formatTime(t.duration) : ""}</span>
        <span class="status">
          <SongStatus
            status={st}
            site={siteOf(t.source)}
            format={t.format}
            title={t.title}
            onDownload={library.downloadsOn && t.source_url ? () => library.download(t.source_url!, t.title, t.cover_url) : undefined}
          />
        </span>
        <span class="src"><SourceMark site={sourceMark(t.source)} /></span>
        <button class="more" title="More" aria-label={`More for ${t.title}`} onclick={(e) => openMenu(e, t)}>
          <Icon name="more" size="sm" />
        </button>
      </li>
    {/each}
  </ul>
  {#if result.total > LIBRARY_LIMIT}
    <p class="quiet more-note">Showing the first {LIBRARY_LIMIT} of {result.total.toLocaleString()}. Type more to narrow it down.</p>
  {/if}
  {#if producers}<CreditsLeft {view} />{/if}
{/if}

<svelte:window onkeydown={(e) => selectionKeys(e, selection, order)} />

{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} title={menu.title} onClose={() => (menu = null)} />
{/if}

<style>
  .quiet {
    color: var(--color-text-tertiary);
  }
  .more-note {
    margin: 0 0 var(--space-5) var(--space-4);
  }
  .error {
    color: var(--color-danger);
    user-select: text;
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    list-style: none;
    margin: 0;
    padding: 0 0 var(--space-6);
  }
  .row {
    display: grid;
    grid-template-columns: var(--art-xs) minmax(0, 3fr) minmax(0, 2fr) minmax(0, 2fr) var(--space-8) var(--status-width-sm) var(--space-8) var(--control-size);
    align-items: center;
    gap: var(--space-4);
    height: var(--row-height);
    padding: 0 var(--space-4);
    border-radius: var(--radius-md);
  }
  .list .row:hover {
    background: var(--color-surface-hover);
  }
  .list .row.selected {
    background: var(--color-surface-active);
  }
  .row.current .title {
    color: var(--color-text);
    font-weight: var(--font-weight-bold);
  }
  .head {
    height: var(--button-height);
    border-bottom: var(--border-width) solid var(--color-border);
    border-radius: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  .row > span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title {
    font-weight: var(--font-weight-medium);
  }
  .dim,
  .status {
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .right {
    text-align: right;
  }
  .status {
    display: flex;
    align-items: center;
  }
  .cover-play {
    position: relative;
    padding: 0;
    border: none;
    background: none;
    border-radius: var(--radius-art);
    overflow: hidden;
  }
  .overlay {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background: var(--color-art-overlay);
    color: var(--color-on-overlay);
    opacity: 0;
    transition: opacity var(--duration-fast) var(--ease);
  }
  .row:hover .overlay,
  .cover-play:focus-visible .overlay {
    opacity: 1;
  }
  .more {
    width: var(--control-size);
    height: var(--control-size);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-tertiary);
    opacity: 0;
    transition: opacity var(--duration-fast) var(--ease);
  }
  .row:hover .more,
  .more:focus-visible {
    opacity: 1;
  }
  .more:hover {
    color: var(--color-text);
    background: var(--color-surface-active);
  }
</style>
