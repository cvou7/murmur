<script lang="ts">
  // The library panel's Albums or Artists: built from the songs
  // in the library. A click opens the page, a double-click plays, rows drag
  // onto playlists, and the filter and sort narrow only this list.
  import { countLine } from "../lib/albumcounts.svelte";
  import { get } from "../lib/api";
  import { useArtists } from "../lib/artists.svelte";
  import { endSongDrag, startSongDrag } from "../lib/drag.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { libraryLists } from "../lib/librarylists.svelte";
  import {
    ALBUM_SHOWS,
    ALBUM_SORTS,
    ARTIST_SORTS,
    SORT_LABELS,
    albumKey,
    albumPageId,
    showAlbums,
    showArtists,
    type GroupedAlbum,
    type LibraryAlbum,
    type LibraryArtist,
    type SongFacts,
  } from "../lib/librarylists";
  import { usePlayer } from "../lib/player.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import { useRatings } from "../lib/ratings.svelte";
  import type { Place, View } from "../lib/view.svelte";
  import Cover from "./Cover.svelte";
  import Icon from "./Icon.svelte";
  import RowMenu, { type MenuEntry } from "./RowMenu.svelte";
  import LibraryTools, { styleEntries } from "./LibraryTools.svelte";

  let {
    kind,
    view,
    compact = false,
    selected = null,
    onPick,
    autoPick = true,
  }: {
    kind: "albums" | "artists";
    view: View;
    compact?: boolean;
    /** With `onPick`, a click picks a row (the expanded view shows it beside
     * the list) instead of opening its page. */
    selected?: string | null;
    onPick?: (key: string) => void;
    /** Picks the first row while none is. */
    autoPick?: boolean;
  } = $props();

  const library = useLibrary();
  const artistPages = useArtists();
  // Null when their modules are off: no play, playlist or score items then.
  const player = usePlayer();
  const playlists = usePlaylists();
  const ratings = useRatings();

  let find = $state("");
  let menu = $state<{ x: number; y: number; items: MenuEntry[]; title?: string } | null>(null);

  // Read again when songs come and go, or the user changes who an artist is.
  $effect(() => {
    void library.version;
    void artistPages?.changed;
    void libraryLists.load();
    return () => libraryLists.stop();
  });

  const facts: SongFacts = {
    rating: (id) => ratings?.rating(id) ?? null,
    counts: (id) => ratings?.counts(id) ?? true,
    plays: (id) => player?.plays[id] ?? 0,
  };
  const data = $derived(libraryLists.data);
  // A sort whose module is off falls back to the first.
  const sortable = (s: string) => (s !== "rating" || ratings != null) && (s !== "plays" || player != null);
  const albumSort = $derived(sortable(view.albumSort) ? view.albumSort : "added");
  const artistSort = $derived(sortable(view.artistSort) ? view.artistSort : "name");
  const albums = $derived(
    data && kind === "albums" ? showAlbums(data, { show: view.albumShow, sort: albumSort, find: compact && !onPick ? "" : find }, facts) : [],
  );
  const artists = $derived(
    data && kind === "artists"
      ? showArtists(data, { featured: view.featuredArtists, sort: artistSort, find: compact && !onPick ? "" : find }, facts)
      : [],
  );

  interface Row {
    key: string;
    name: string;
    sub: string;
    cover: number;
    round: boolean;
    active: boolean;
    open: () => void;
    /** Its songs, in the order to play them. */
    ids: number[];
    /** Its page, where playing from this row says it's from. */
    from: Place;
  }

  const songs = (n: number) => `${n.toLocaleString()} ${n === 1 ? "song" : "songs"}`;
  const openPage = $derived(view.page?.site === "local" ? view.page.id : null);

  function albumRow(a: LibraryAlbum): Row {
    const id = albumPageId(a);
    return {
      key: albumKey(a),
      name: a.title,
      sub: `${a.artist} · ${a.loose ? "Single" : countLine(a.tracks)}`,
      cover: a.tracks[0],
      round: false,
      active: view.screen === "release" && openPage === id,
      open: () => view.openRelease({ site: "local", id, name: a.title }),
      ids: a.tracks,
      from: { screen: "release", page: { site: "local", id, name: a.title } },
    };
  }

  function artistRow(a: LibraryArtist): Row {
    return {
      key: a.name,
      name: a.name,
      sub: songs(a.tracks.length),
      cover: a.cover,
      round: true,
      active: view.screen === "artist" && openPage === a.name,
      open: () => view.openArtist({ site: "local", id: a.name, name: a.name }),
      ids: a.tracks,
      from: { screen: "artist", page: { site: "local", id: a.name, name: a.name } },
    };
  }

  const rows = $derived(kind === "albums" ? albums.map(albumRow) : artists.map(artistRow));

  // Something is always picked: the first row until another one is.
  $effect(() => {
    if (onPick && autoPick && rows.length && !rows.some((r) => r.key === selected)) onPick(rows[0].key);
  });
  const isActive = (row: Row) => (onPick ? row.key === selected : row.active);

  async function play(row: Row, shuffled = false) {
    if (!player) return;
    const wanted = player.picking();
    const start = shuffled || player.view?.shuffle ? Math.floor(Math.random() * row.ids.length) : 0;
    try {
      // An album whose files were only just read may be in a new order.
      const ids = row.round ? row.ids : await inOrder(row.ids);
      if (wanted()) await player.playTracks(ids, start, row.from);
    } catch (e) {
      library.say(e);
    }
  }

  async function inOrder(ids: number[]): Promise<number[]> {
    if (ids.length < 2) return ids;
    const found = await get<GroupedAlbum | null>(`/api/artists/library/album/${ids[0]}`);
    return found?.album?.tracks ?? ids;
  }

  function rowMenu(e: MouseEvent, row: Row) {
    e.preventDefault();
    const items: MenuEntry[] = [];
    if (player) {
      const specs = row.ids.map((track_id) => ({ track_id }));
      items.push({ label: "Play", run: () => void play(row) });
      items.push({ label: "Play next", run: () => void player.playNext(specs) });
      items.push({ label: "Add to queue", run: () => void player.addToQueue(specs) });
    }
    if (playlists) items.push(playlists.addMenu((p) => playlists.addTracks(p, row.ids), row.ids));
    if (items.length) menu = { x: e.clientX, y: e.clientY, items };
  }

  // How the list is drawn, in the panel and in the expanded view; the narrow
  // icon rail has only its pictures.
  const style = $derived(compact ? "list" : view.libraryStyle);
  const grid = $derived(style === "grid" || style === "compact-grid");
  /** Compact list: names with no picture. Compact grid: pictures with no name. */
  const art = $derived(style !== "compact-list");
  const named = $derived(!compact && style !== "compact-grid");

  /** Where the narrow list's filter box floats, while it's open. */
  let finding = $state<{ x: number; y: number } | null>(null);
  function toggleFind(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    finding = finding ? null : { x: r.left, y: r.bottom };
  }
  const focus = (el: HTMLInputElement) => el.focus();

  function sortMenu(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    // The sorts are what the menu is for; what to show and how sit one level in,
    // each saying what it's set to.
    const items: MenuEntry[] =
      kind === "albums"
        ? ALBUM_SORTS.filter(sortable).map((s) => ({
            label: SORT_LABELS[s],
            checked: albumSort === s,
            run: () => view.setLibraryList({ albumSort: s }),
          }))
        : ARTIST_SORTS.filter(sortable).map((s) => ({
            label: SORT_LABELS[s],
            checked: artistSort === s,
            run: () => view.setLibraryList({ artistSort: s }),
          }));
    items.push({ divider: true });
    if (kind === "albums") {
      items.push({
        label: `Show: ${ALBUM_SHOWS.find((s) => s.id === view.albumShow)?.label}`,
        items: ALBUM_SHOWS.map((s) => ({
          label: s.label,
          checked: view.albumShow === s.id,
          run: () => view.setLibraryList({ albumShow: s.id }),
        })),
      });
    } else {
      items.push({
        label: "Featured artists",
        icon: "artist",
        hint: "Also list artists who are only in your library as a guest on someone else's song.",
        on: view.featuredArtists,
        run: () => view.setLibraryList({ featuredArtists: !view.featuredArtists }),
      });
    }
    items.push(...styleEntries(view));
    menu = { x: r.left, y: r.bottom, items, title: "Sort by" };
  }

  const sortName = $derived(SORT_LABELS[kind === "albums" ? albumSort : artistSort]);
  const empty = $derived(
    find
      ? "Nothing matches."
      : kind === "albums"
        ? view.albumShow === "singles"
          ? "No singles or EPs yet."
          : "Albums show here once your songs name one."
        : "Artists show here once you have songs.",
  );
</script>

<!-- The narrow list beside the expanded view's songs has no room for the
     filter and sort, so they are two buttons there. -->
{#if compact && onPick}
  <div class="tools">
    <button
      class="sort"
      class:on={find !== ""}
      title="Filter"
      aria-label={`Filter your ${kind}`}
      aria-expanded={finding != null}
      onclick={toggleFind}
    >
      <Icon name="search" size="sm" />
    </button>
    <button class="sort" aria-label={`Sort: ${sortName}`} title="Sort and show" onclick={sortMenu}>
      <Icon name="sort" size="sm" />
    </button>
  </div>
  {#if finding}
    <label class="find float" style:left="{finding.x}px" style:top="{finding.y}px">
      <Icon name="search" size="sm" />
      <input
        type="text"
        spellcheck="false"
        autocomplete="off"
        placeholder="Filter"
        aria-label={`Filter your ${kind}`}
        bind:value={find}
        use:focus
        onblur={() => (finding = null)}
        onkeydown={(e) => {
          if (e.key === "Escape") {
            e.stopPropagation();
            find = "";
            finding = null;
          } else if (e.key === "Enter") {
            finding = null;
          }
        }}
      />
    </label>
  {/if}
{:else if !compact}
  <LibraryTools what={kind} bind:find {sortName} onSort={sortMenu} />
{/if}

<!-- The filter and sort above stay put; only this scrolls. -->
<div class="scroll" class:bare-rail={compact}>
{#if !data}
  {#if libraryLists.failed && !compact}<p class="empty">Couldn't read your {kind}.</p>{/if}
{:else if rows.length === 0}
  {#if !compact}<p class="empty">{empty}</p>{/if}
{:else}
  <ul class:grid class:tight={style === "compact-grid"} class:bare={!art} aria-label={kind === "albums" ? "Albums" : "Artists"}>
    {#each rows as row (row.key)}
      <li>
        <button
          class="row"
          class:centered={compact}
          class:active={isActive(row)}
          aria-current={isActive(row) ? (onPick ? "true" : "page") : undefined}
          title={named ? undefined : row.name}
          draggable="true"
          onclick={() => (onPick ? onPick(row.key) : row.open())}
          ondblclick={() => void play(row)}
          oncontextmenu={(e) => rowMenu(e, row)}
          ondragstart={(e) => startSongDrag(e, { kind: "tracks", ids: row.ids, label: row.name })}
          ondragend={endSongDrag}
        >
          {#if art}<span class="art" class:round={row.round}><Cover trackId={row.cover} size={grid ? "fill" : "sm"} /></span>{/if}
          {#if named}
            <span class="text">
              <span class="name" title={row.name}>{row.name}</span>
              {#if art}<span class="sub tabular">{row.sub}</span>{/if}
            </span>
          {/if}
        </button>
      </li>
    {/each}
  </ul>
{/if}
</div>

{#if menu}
  <RowMenu x={menu.x} y={menu.y} title={menu.title} items={menu.items} onClose={() => (menu = null)} />
{/if}

<style>
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    /* Out to the sides of what holds it, so the scrollbar sits at the edge. */
    margin-inline: calc(var(--list-inset) * -1);
    padding: 0 var(--list-inset) var(--space-5);
  }
  /* The narrow list shows no bar, so its pictures stay centred under the buttons. */
  .bare-rail {
    scrollbar-width: none;
  }
  .tools {
    flex: none;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-3);
    margin: 0 0 var(--space-3);
  }
  .find {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    height: var(--control-size);
    padding: 0 var(--space-3);
    border-radius: var(--radius-md);
    background: var(--color-surface-raised);
    color: var(--color-text-tertiary);
  }
  input {
    flex: 1;
    min-width: 0;
    border: none;
    background: none;
    color: var(--color-text);
    font: inherit;
    font-size: var(--font-size-sm);
  }
  .sort {
    flex: none;
    width: var(--control-size);
    height: var(--control-size);
    display: grid;
    place-items: center;
    padding: 0;
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--color-text-secondary);
  }
  .sort:hover {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  .sort.on {
    background: var(--color-surface-active);
    color: var(--color-text);
  }
  .find.float {
    position: fixed;
    z-index: 30;
    width: var(--library-panel-min);
    background: var(--color-float);
    backdrop-filter: var(--float-filter);
    box-shadow: var(--shadow-float);
  }
  ul.grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(var(--library-tile), 1fr));
    align-content: start;
  }
  ul.tight {
    grid-template-columns: repeat(auto-fill, minmax(calc(var(--library-tile) - var(--space-6)), 1fr));
  }
  .bare li {
    contain-intrinsic-size: auto var(--control-size);
  }
  .grid li {
    min-width: 0;
    contain-intrinsic-size: auto calc(var(--library-tile) * 1.5);
  }
  .grid .row {
    flex-direction: column;
    align-items: stretch;
    gap: var(--space-2);
  }
  .grid .art {
    display: block;
    width: 100%;
    aspect-ratio: 1;
  }
  .empty {
    margin: 0;
    padding: 0 var(--space-3);
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  /* Rows off screen aren't laid out, so a long list stays quick. */
  li {
    content-visibility: auto;
    contain-intrinsic-size: auto var(--row-height);
  }
  .row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-2) var(--space-3);
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--color-text-secondary);
    font-weight: var(--font-weight-medium);
    text-align: left;
    transition: background var(--duration-fast) var(--ease), color var(--duration-fast) var(--ease);
  }
  .row.centered {
    justify-content: center;
    padding: var(--space-2);
  }
  .row:hover {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  .row.active {
    background: var(--color-surface-active);
    color: var(--color-text);
  }
  .art {
    flex: none;
    display: flex;
    border-radius: var(--radius-art);
    overflow: hidden;
  }
  .art.round,
  .art.round :global(.cover) {
    border-radius: var(--radius-pill);
  }
  .text {
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .name,
  .sub {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sub {
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-regular);
    color: var(--color-text-tertiary);
  }
</style>
