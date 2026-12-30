<script lang="ts">
  // Every song in the library, in a list that only draws the rows in view.
  // Search and sort by a column; the sort is remembered. Rows
  // can be picked with Ctrl and Shift for the menu and dragging.
  import Said from "../components/Said.svelte";
  import { keep, kept } from "../lib/keep";
  import { formatRelease } from "../lib/dates";
  import ColumnHead from "../components/ColumnHead.svelte";
  import SortLabel from "../components/SortLabel.svelte";
  import { hasFile } from "../lib/track";
  import { onMount } from "svelte";
  import { rowHeight as measureRow, rows as sizes } from "../lib/reorder.svelte";
  import { get } from "../lib/api";
  import { resultStatus, siteOf, sourceMark } from "../lib/search";
  import { songFits } from "../lib/libraryfind";
  import { useSongCredits } from "../lib/songcredits.svelte";
  import { query, sortBy, sourceName, type Sort } from "../lib/find";
  import type { View } from "../lib/view.svelte";
  import type { Track } from "../lib/types";
  import { NARROW_LIST, visibleRange } from "../lib/virtual";
  import { formatDate } from "../lib/dates";
  import { formatTime, usePlayer } from "../lib/player.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { useRatings } from "../lib/ratings.svelte";
  import { usePrivacy } from "../lib/privacy.svelte";
  import { useBattles } from "../lib/battle.svelte";
  import { useLater } from "../lib/later.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import { endSongDrag, startSongDrag } from "../lib/drag.svelte";
  import type { PlaylistRef } from "../lib/types";
  import CreditsLeft from "../components/CreditsLeft.svelte";
  import FoundBy from "../components/FoundBy.svelte";
  import LibraryArtists from "../components/LibraryArtists.svelte";
  import LibraryAlbum from "../components/LibraryAlbum.svelte";
  import LibraryTitle from "../components/LibraryTitle.svelte";
  import Cover from "../components/Cover.svelte";
  import Icon from "../components/Icon.svelte";
  import RowPlay from "../components/RowPlay.svelte";
  import RemoveSongsDialog from "../components/RemoveSongsDialog.svelte";
  import RowMenu, { type MenuEntry } from "../components/RowMenu.svelte";
  import { Selection, onRowItself, selectionKeys, selectionTitle } from "../lib/selection.svelte";
  import { songMenu, trackSong } from "../lib/songmenu";
  import { libraryGo } from "../lib/goto";
  import { useArtists } from "../lib/artists.svelte";
  import { artistPlaces } from "../lib/librarylists.svelte";
  import ListSearch from "../components/ListSearch.svelte";
  import ListTools from "../components/ListTools.svelte";
  import { columnChoices, gridColumns, fitColumns, showing, sortedColumn, type ColumnId } from "../lib/columns";
  import SongStatus from "../components/SongStatus.svelte";
  import SourceMark from "../components/SourceMark.svelte";
  import { trackYears } from "../lib/trackyears.svelte";
  import RatingBox from "../components/RatingBox.svelte";
  import { useCredits } from "../lib/credits.svelte";

  const PAGE = 5000;

  const before = kept<Track[]>("songs");
  let tracks = $state<Track[]>(before ?? []);
  let loaded = $state(before != null);
  let error = $state<string | null>(null);

  let scroller: HTMLDivElement | undefined = $state();
  let scrollTop = $state(0);
  let viewport = $state(0);
  let rowHeight = $state(0);

  // Null when the playback module is off: no play actions at all then.
  const player = usePlayer();
  /** Songs waiting for "Remove from your library?" (they have files, which stay). */
  let removeAsk = $state<{ ids: number[]; withFiles: number } | null>(null);
  let menu = $state<{ x: number; y: number; items: MenuEntry[]; title?: string | null } | null>(null);

  const library = useLibrary();
  // Each song's year, for the Year column.
  $effect(() => trackYears.want(library.version));
  // Null when the ratings module is off: no rating column or menu items then.
  const ratings = useRatings();
  // Null when neither Last.fm nor ListenBrainz is on: no \"Don't scrobble\" then.
  const privacy = usePrivacy();
  // Null when the credits module is off: no "Check artists" marks then.
  const credits = useCredits();
  const artistPages = useArtists();
  // Null when the battle module is off: no "Battle" in the song menu.
  const battles = useBattles();
  // Null when the listen-later module is off: no "Save for later" then.
  const later = useLater();
  // Null when the playlists module is off.
  const playlists = usePlaylists();
  let { view, onPlaylist }: { view: View; onPlaylist?: (p: PlaylistRef, at?: number) => void } = $props();

  let findText = $state("");
  const sort = $derived(view.sortOf("songs"));
  // Null when the song credits module is off: no search by producer then.
  const songCredits = useSongCredits();
  const q = $derived(query(findText));
  const placeOf = artistPlaces(artistPages, () => sort?.key === "artist", () => tracks);
  const ordered = $derived(
    sortBy(tracks, sort, (t) => ({
      ...t,
      added: t.added_at,
      plays: player?.plays[t.id] ?? 0,
      rating: ratings?.rating(t.id),
      released: trackYears.of(t.id),
      source: sourceName(t.source),
      downloaded: hasFile(t),
      place: placeOf(t),
    })),
  );
  /** The list as shown: sorted, then narrowed by the search. */
  const shown = $derived(q ? ordered.filter((t) => songFits(q, t, songCredits?.names)) : ordered);
  const countText = $derived(
    `${q ? `${shown.length.toLocaleString()} of ` : ""}${tracks.length.toLocaleString()} ${tracks.length === 1 ? "song" : "songs"}`,
  );
  function setSort(s: Sort | null) {
    view.setSort("songs", s);
    if (scroller) scroller.scrollTop = 0;
  }
  $effect(() => {
    // A new search starts at the top.
    void findText;
    if (scroller) scroller.scrollTop = 0;
  });
  // "Locate playing song": only the rows in view are drawn, so
  // the list scrolls to the playing song itself (a search that hides it is
  // cleared); the shell then lights the row up.
  // svelte-ignore state_referenced_locally
  let locateSeen = view.locating;
  $effect(() => {
    const n = view.locating;
    if (n === locateSeen || !loaded || !scroller || !player) return;
    const i = shown.findIndex((t) => player.isCurrentSong(t));
    if (i < 0 && findText && ordered.some((t) => player.isCurrentSong(t))) {
      findText = "";
      return;
    }
    locateSeen = n;
    if (i < 0) return;
    scroller.scrollTop = Math.max(0, i * rowHeight - (viewport - rowHeight) / 2);
    scrollTop = scroller.scrollTop;
  });

  /** A downloaded song plays its file; a streaming-only one its link. */
  // A removed song is passed over, unless it's the very one asked for: its
  // source may be back since it was last looked at.
  const playable = (t: Track) => (hasFile(t) || t.source_url != null) && !library.isGone(t);

  function status(t: Track) {
    return resultStatus(
      { library: { track_id: t.id, downloaded: hasFile(t) } },
      t.source_url ? library.downloads[t.source_url] : undefined,
    );
  }

  const order = $derived(shown.map((t) => t.id));
  const selection = new Selection<number>();
  $effect(() => selection.keep(tracks.map((t) => t.id)));

  function picked(id: number): Track[] {
    const byId = new Map(tracks.map((t) => [t.id, t]));
    return selection
      .target(id, order)
      .map((k) => byId.get(k))
      .filter((t) => t != null);
  }

  function rowDragStart(e: DragEvent, id: number) {
    const ts = picked(id);
    if (!ts.length) return;
    startSongDrag(e, { kind: "tracks", ids: ts.map((t) => t.id), label: ts.length === 1 ? ts[0].title : `${ts.length} songs` });
  }

  /** Plays the song and queues the rest of the list after it, in the order shown. */
  function play(trackId: number) {
    if (!player) return;
    const playableTracks = ordered.filter((t) => playable(t) || (t.id === trackId && t.source_url != null));
    const start = playableTracks.findIndex((t) => t.id === trackId);
    if (start < 0) return;
    player.playTracks(
      playableTracks.map((t) => t.id),
      start,
      undefined,
      true,
    );
  }

  /** Play and Shuffle, as on every other list page: what's shown (a search
   * narrows it), from the top or from a random song. */
  function playAll(shuffle: boolean) {
    if (!player) return;
    const list = shown.filter(playable);
    if (!list.length) return;
    player.setShuffle(shuffle);
    player.playTracks(
      list.map((t) => t.id),
      shuffle ? Math.floor(Math.random() * list.length) : 0,
    );
  }

  async function openMenu(e: MouseEvent, t: Track) {
    e.preventDefault();
    const { clientX: x, clientY: y } = e;
    const ts = picked(t.id);
    if (!ts.length) return;
    const one = ts.length === 1 ? ts[0] : null;
    // Songs with a file leave the library too, after asking; the file always stays.
    const withFiles = ts.some((s) => hasFile(s));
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
        ...libraryGo(one, view, artistPages),
        inPlaylists: one && playlists && onPlaylist ? await playlists.inMenu(one.id, onPlaylist) : null,
        end: [
          {
            label: "Remove from library",
            run: () => {
              if (withFiles) {
                removeAsk = { ids: ts.map((s) => s.id), withFiles: ts.filter((s) => hasFile(s)).length };
                return;
              }
              selection.clear();
              void library.removeMany(ts.map((s) => s.id));
            },
          },
        ],
      },
    );
    if (!items.some((i) => !("divider" in i))) return;
    menu = { x, y, items, title: selectionTitle(ts.length) };
  }

  // Reload when a song is added, removed or finishes downloading.
  let seenVersion = library.version;
  $effect(() => {
    const v = library.version;
    if (v !== seenVersion) {
      seenVersion = v;
      load();
    }
  });

  /** The menu column exists when playback is on or downloads/streaming entries can need it. */
  const hasMenu = $derived(player != null || playlists != null || tracks.some((t) => !hasFile(t)));

  /** Plays and Rating are columns only when their modules are on. */
  // In a narrow main panel the Plays and Added columns step aside, so titles
  // keep their room (they're still sortable from a wide window).
  let listWidth = $state(0);
  const narrow = $derived(listWidth > 0 && listWidth < NARROW_LIST);
  const have = $derived({ plays: player != null, ratings: ratings != null });
  const hidden = $derived(view.hiddenOf("songs"));
  const wanted = (c: ColumnId) => showing(c, "songs", hidden, have, narrow);
  const fit = $derived(
    fitColumns(listWidth, columnChoices("songs", have).filter(wanted), view.widthsOf("songs"), sortedColumn(sort)),
  );
  const col = (c: ColumnId) => wanted(c) && !fit.dropped.has(c) && !(c === "artist" && fit.artistUnder);
  const cols = $derived(
    gridColumns(
      "var(--space-7) var(--art-xs) minmax(var(--title-min), 3fr)",
      {
        artist: "minmax(0, 2fr)",
        album: "minmax(0, 2fr)",
        plays: "var(--plays-width)",
        rating: "var(--rating-width)",
        status: "var(--status-icons-width)",
        source: "var(--space-8)",
        year: "calc(var(--space-8) * 2)",
        // The date keeps room for "Dec 5, 2026" when the other columns crowd it.
        added: "calc(var(--space-8) * 2)",
        length: "calc(var(--space-8) + var(--icon-sm))",
      },
      view.orderOf("songs").filter((c) => columnChoices("songs", have).includes(c)),
      col,
      hasMenu ? "var(--control-size)" : "",
      view.widthsOf("songs"),
      sortedColumn(sort),
    ),
  );

  const range = $derived(visibleRange(scrollTop, viewport, rowHeight, shown.length));
  const rows = $derived(shown.slice(range.start, range.end));

  async function load() {
    try {
      const all: Track[] = [];
      for (;;) {
        const r = await get<{ tracks: Track[]; total: number }>(
          `/api/tracks?limit=${PAGE}&offset=${all.length}`,
        );
        all.push(...r.tracks);
        if (r.tracks.length < PAGE || all.length >= r.total) break;
      }
      tracks = all;
      keep("songs", all);
      error = null;
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      loaded = true;
    }
  }

  $effect(() => {
    void sizes.sized;
    rowHeight = measureRow();
  });

  onMount(() => {
    load();
  });
</script>

{#snippet artist(t: Track, where: "column" | "under")}
  <span style:order={where === "column" ? view.rank("songs", "artist") : null} class="dim artist" title={t.artist ?? ""}>
    <span class="artist-text"><LibraryArtists track={t} {view} />{#if where === "under"}<FoundBy track={t} text={findText} />{/if}</span>
    {#if credits?.marked.has(t.id)}
      <button class="credit-mark" title="Murmur found other artists for this song" onclick={(e) => { e.stopPropagation(); view.go("resolve"); }}>Check artists</button>
    {/if}
  </span>
{/snippet}

<div class="screen" bind:clientWidth={listWidth}>
  <header>
    <div class="about">
      <h1>Songs</h1>
      {#if loaded && !error}
        <p class="count tabular">{countText}</p>
      {/if}
    </div>
    {#if loaded && tracks.length > 0}
      {#if player}
        <span class="start">
          <button class="play" title="Play" aria-label="Play Songs" disabled={!shown.length} onclick={() => playAll(false)}>
            <Icon name="play" filled />
          </button>
          <button class="round" title="Shuffle" aria-label="Shuffle Songs" disabled={!shown.length} onclick={() => playAll(true)}>
            <Icon name="shuffle" />
          </button>
        </span>
      {/if}
      <span class="tools">
        <ListSearch bind:value={findText} label="Search in Songs" />
        <ListTools
          kind="songs"
          {sort}
          onSort={setSort}
          ownLabel="Library order"
          {have}
          {hidden}
          noRoom={columnChoices("songs", have).filter((c) => !hidden.includes(c) && !col(c) && !(c === "artist" && fit.artistUnder))}
          onColumn={(c, on) => view.setColumn("songs", c, on)}
        />
      </span>
    {/if}
  </header>

  {#if error}
    <p class="error" role="alert"><Said text={error} /></p>
  {:else if loaded && tracks.length === 0}
    <p class="empty">No songs yet.</p>
  {:else if loaded}
    <div class="head row" class:with-menu={hasMenu} style:grid-template-columns={cols}>
      <span class="num"><SortLabel {sort} key="own" onSort={setSort}>#</SortLabel></span>
      <span></span>
      {#if fit.artistUnder}
        <span class="pair">
          <SortLabel {sort} key="title" onSort={setSort}>Title</SortLabel>
          <span aria-hidden="true">·</span>
          <SortLabel {sort} key="artist" onSort={setSort}>Artist</SortLabel>
        </span>
      {:else}
        <span><SortLabel {sort} key="title" onSort={setSort}>Title</SortLabel></span>
      {/if}
      {#if col("artist")}<ColumnHead {view} {sort} onSort={setSort} kind="songs" id="artist">Artist</ColumnHead>{/if}
      {#if col("album")}<ColumnHead {view} {sort} onSort={setSort} kind="songs" id="album">Album</ColumnHead>{/if}
          {#if col("year")}<ColumnHead {view} {sort} onSort={setSort} kind="songs" id="year">Released</ColumnHead>{/if}
      {#if col("plays")}<ColumnHead {view} {sort} onSort={setSort} kind="songs" id="plays" align="right">Plays</ColumnHead>{/if}
      {#if col("rating")}<ColumnHead {view} {sort} onSort={setSort} kind="songs" id="rating" align="center">Rating</ColumnHead>{/if}
      {#if col("status")}<ColumnHead {view} {sort} onSort={setSort} kind="songs" id="status" align="center">Status</ColumnHead>{/if}
          {#if col("source")}<ColumnHead {view} {sort} onSort={setSort} kind="songs" id="source">Source</ColumnHead>{/if}
      {#if col("added")}<ColumnHead {view} {sort} onSort={setSort} kind="songs" id="added">Added</ColumnHead>{/if}
      {#if col("length")}<ColumnHead {view} {sort} onSort={setSort} kind="songs" id="length" align="right">Length</ColumnHead>{/if}
      {#if hasMenu}<span style:order={100}></span>{/if}
    </div>
    {#if shown.length === 0}
      <p class="empty nothing">No songs match “{findText.trim()}”.</p>
    {/if}
    <div
      class="scroller"
      data-scroll
      role="list"
      aria-label="Songs"
      bind:this={scroller}
      bind:clientHeight={viewport}
      onscroll={() => (scrollTop = scroller?.scrollTop ?? 0)}
    >
      <div class="spacer" style:height={`${shown.length * rowHeight}px`}>
        <div class="window" style:transform={`translateY(${range.start * rowHeight}px)`}>
          {#each rows as t, i (t.id)}
            {@const current = player?.isCurrentSong(t) ?? false}
            {@const st = status(t)}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
            <div
              class="row"
              class:with-menu={hasMenu}
              style:grid-template-columns={cols}
              class:current
              class:gone={library.isGone(t)}
              title={library.isGone(t) ? library.goneNote(t) : undefined}
              class:selected={selection.has(t.id)}
              role="listitem"
              aria-current={current ? "true" : undefined}
              draggable={playlists ? "true" : undefined}
              ondragstart={(ev) => rowDragStart(ev, t.id)}
              ondragend={endSongDrag}
              data-row={range.start + i}
              onmousedown={(ev) => selection.sweep(ev, range.start + i, order)}
              onclick={(ev) => onRowItself(ev) && selection.click(ev, t.id, order)}
              ondblclick={(ev) => onRowItself(ev) && play(t.id)}
              oncontextmenu={(e) => openMenu(e, t)}
            >
              <span class="num tabular">
                <RowPlay number={range.start + i + 1} {current} title={t.title} onPlay={playable(t) ? () => play(t.id) : undefined} />
              </span>
              <Cover trackId={t.id} size="xs" />
              {#if fit.artistUnder}
                <span class="stack">
                  <span class="title" title={t.title}><LibraryTitle track={t} {view} /></span>
                  {@render artist(t, "under")}
                </span>
              {:else}
                <span class="title" title={t.title}><LibraryTitle track={t} {view} /><FoundBy track={t} text={findText} below /></span>
              {/if}
              {#if col("artist")}{@render artist(t, "column")}{/if}
              {#if col("album")}<span style:order={view.rank("songs", "album")} class="dim" title={t.album ?? ""}><LibraryAlbum track={t} {view} /></span>{/if}
              {#if col("year")}<span style:order={view.rank("songs", "year")} class="dim tabular">{formatRelease(trackYears.of(t.id))}</span>{/if}
              {#if col("plays")}<span style:order={view.rank("songs", "plays")} class="dim tabular right">{player?.plays[t.id] || ""}</span>{/if}
              {#if col("rating") && ratings}
                <span style:order={view.rank("songs", "rating")} class="rate">
                  <RatingBox value={ratings.rating(t.id)} label={t.title} onSave={(v) => void ratings.set([t.id], v)} />
                </span>
              {/if}
              {#if col("status")}
                <span style:order={view.rank("songs", "status")} class="status">
                  <SongStatus
                    status={st}
                    site={siteOf(t.source)}
                    format={t.format}
                    title={t.title}
                    onDownload={library.downloadsOn && t.source_url ? () => library.download(t.source_url!, t.title, t.cover_url) : undefined}
                  />
                </span>
              {/if}
              {#if col("source")}<span style:order={view.rank("songs", "source")} class="src"><SourceMark site={sourceMark(t.source)} /></span>{/if}
              {#if col("added")}<span style:order={view.rank("songs", "added")} class="dim tabular">{formatDate(t.added_at)}</span>{/if}
              {#if col("length")}<span style:order={view.rank("songs", "length")} class="dim tabular right">{t.duration != null ? formatTime(t.duration) : ""}</span>{/if}
              {#if hasMenu}
                <button class="more" style:order={100} title="More" aria-label={`More for ${t.title}`} onclick={(e) => openMenu(e, t)}>
                  <Icon name="more" size="sm" />
                </button>
              {/if}
            </div>
          {/each}
        </div>
      </div>
      {#if q}<CreditsLeft {view} text={findText} none={!shown.length} />{/if}
    </div>
  {/if}
</div>

<svelte:window onkeydown={(e) => selectionKeys(e, selection, order)} />

{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} title={menu.title} onClose={() => (menu = null)} />
{/if}

{#if removeAsk}
  <RemoveSongsDialog
    count={removeAsk.ids.length}
    withFiles={removeAsk.withFiles}
    onAnswer={(yes, deleteFiles) => {
      const ids = removeAsk?.ids ?? [];
      removeAsk = null;
      if (!yes) return;
      selection.clear();
      void library.removeMany(ids, !deleteFiles, deleteFiles);
    }}
  />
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
    gap: var(--space-5);
    margin-bottom: var(--space-5);
  }
  .about {
    margin-right: auto;
  }
  .start {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
  }
  .play,
  .round {
    width: var(--control-main);
    height: var(--control-main);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
  }
  .play {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .play:hover {
    background: var(--color-primary-bg-hover);
  }
  .round {
    background: transparent;
    color: var(--color-text-secondary);
  }
  .round:hover {
    color: var(--color-text);
    background: var(--color-surface-hover);
  }
  .tools {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
  }
  .status {
    display: flex;
    align-items: center;
    /* Centered, so it doesn't sit against a right-aligned column before it. */
    justify-content: center;
  }
  .right {
    text-align: right;
  }
  .rate {
    display: flex;
    justify-content: center;
  }
  .nothing {
    margin: var(--space-5) var(--space-4);
  }
  h1 {
    margin: 0;
    font-size: var(--font-size-xxl);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
  }
  .count {
    margin: var(--space-2) 0 0;
    color: var(--color-text-secondary);
  }
  .empty {
    color: var(--color-text-tertiary);
  }
  .error {
    color: var(--color-danger);
    user-select: text;
  }
  .row {
    display: grid;
    grid-template-columns: var(--space-7) var(--art-xs) minmax(0, 3fr) minmax(0, 2fr) minmax(0, 2fr) var(--status-icons-width) minmax(0, 1fr);
    align-items: center;
    gap: var(--space-4);
    height: var(--row-height);
    padding: 0 var(--space-4);
    border-radius: var(--radius-md);
  }
  .row.with-menu {
    grid-template-columns: var(--space-7) var(--art-xs) minmax(0, 3fr) minmax(0, 2fr) minmax(0, 2fr) var(--status-icons-width) minmax(0, 1fr) var(--control-size);
  }
  .row.current .title,
  .row.current .num {
    color: var(--accent, var(--color-accent-fallback));
  }
  .num :global(svg) {
    vertical-align: middle;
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
  .more:hover:not(:disabled) {
    color: var(--color-text);
    background: var(--color-surface-active);
  }
  .more:disabled {
    cursor: default;
  }
  .row span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .head {
    /* Lines up with the rows, which keep room for the scrollbar. */
    margin-right: var(--scrollbar-width);
    height: var(--button-height);
    border-bottom: var(--border-width) solid var(--color-border);
    border-radius: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  .scroller {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    scrollbar-gutter: stable;
    padding-bottom: var(--space-6);
  }
  .spacer {
    position: relative;
  }
  .window .row:hover {
    background: var(--color-surface-hover);
  }
  .window .row.selected {
    background: var(--color-surface-active);
  }
  .num {
    text-align: right;
    color: var(--color-text-tertiary);
  }
  .title {
    font-weight: var(--font-weight-medium);
  }
  .dim {
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .stack {
    display: flex;
    flex-direction: column;
  }
  .pair {
    display: flex;
    gap: var(--space-2);
  }
  .artist {
    display: flex;
    align-items: baseline;
    gap: var(--space-2);
    min-width: 0;
  }
  .artist-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  /* Quiet text, like the cleanup lines in Downloads: no badges. */
  .credit-mark {
    flex: none;
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-tertiary);
    font: inherit;
    font-size: var(--font-size-xs);
    cursor: pointer;
  }
  .credit-mark:hover {
    color: var(--color-text);
    text-decoration: underline;
  }
  /* Its source removed it: still in its place, only quieter. */
  .row.gone > :not(.more) {
    opacity: var(--gone-opacity);
  }
</style>
