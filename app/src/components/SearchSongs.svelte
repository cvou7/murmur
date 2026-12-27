<script lang="ts">
  import { TIGHT_RESULTS } from "../lib/virtual";
  // One site's songs on the Search screen (YouTube Music songs or videos,
  // SoundCloud), more as you scroll. Results can be picked with
  // Ctrl and Shift for the menu and dragging. On the Top pill it
  // shows only the first few, without paging.
  import { formatRelease } from "../lib/dates";
  import { hasFile } from "../lib/track";
  import Loading from "./Loading.svelte";
  import Skeleton from "./Skeleton.svelte";
  import { songArt } from "../lib/api";
  import { usePlayer, formatTime } from "../lib/player.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { useArtists } from "../lib/artists.svelte";
  import { useRatings } from "../lib/ratings.svelte";
  import { usePrivacy } from "../lib/privacy.svelte";
  import { useBattles } from "../lib/battle.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import { useLater } from "../lib/later.svelte";
  import { endSongDrag, startSongDrag } from "../lib/drag.svelte";
  import { plainSearchError, resultStatus, siteOf } from "../lib/search";
  import type { ArtistKey, PlaylistRef, SearchResult } from "../lib/types";
  import type { View } from "../lib/view.svelte";
  import { nearEnd, type SongList } from "../lib/paged.svelte";
  import Cover from "./Cover.svelte";
  import SongNames from "./SongNames.svelte";
  import { songSpec } from "../lib/pages";
  import Icon from "./Icon.svelte";
  import SongStatus from "./SongStatus.svelte";
  import SourceMark from "./SourceMark.svelte";
  import { sourceFromUrl } from "../lib/jobs";
  import PossibleMatch from "./PossibleMatch.svelte";
  import RowMenu, { type MenuEntry } from "./RowMenu.svelte";
  import { Selection, onRowItself, selectionKeys, selectionTitle } from "../lib/selection.svelte";
  import { resultSong, songMenu } from "../lib/songmenu";
  import { years } from "../lib/years.svelte";

  let {
    list,
    view,
    label,
    site,
    showAlbum = false,
    limit = null,
    onLibrary,
  }: {
    list: SongList<SearchResult>;
    view: View;
    /** What's searched ("YouTube Music songs"), for messages. */
    label: string;
    /** The site asked, for an error that says it couldn't be reached. */
    site: string;
    showAlbum?: boolean;
    /** Show only this many, without paging (the Top pill). */
    limit?: number | null;
    /** Opens the Library pill, offered when the site can't be reached. */
    onLibrary?: () => void;
  } = $props();

  const player = usePlayer();
  const library = useLibrary();
  const ratings = useRatings();
  const privacy = usePrivacy();
  const battles = useBattles();
  const playlists = usePlaylists();
  const later = useLater();

  const results = $derived(limit != null ? list.items.slice(0, limit) : list.items);
  // Songs already in the library: keep which artist pages the site links.
  const artistPages = useArtists();
  $effect(() => artistPages?.noteRows(results));
  // When each song came out: YouTube Music songs take their album's year.
  $effect(() => void years.want(results));
  let menu = $state<{ x: number; y: number; items: MenuEntry[]; title?: string | null } | null>(null);

  const hints = (r: SearchResult) => {
    const { url: _, ...h } = songSpec(r);
    return h;
  };

  function play(r: SearchResult) {
    player?.playUrl(r.url, hints(r));
  }

  async function add(r: SearchResult) {
    if (r.library) return;
    const t = await library.add(r);
    if (t) r.library = { track_id: t.id, downloaded: hasFile(t) };
  }

  function openRelease(k: ArtistKey, title: string | null) {
    view.openRelease({ site: k.site, id: k.id, name: title });
  }

  const openPlaylist = (p: PlaylistRef) => view.openPlaylist(p);

  // Which playlists hold each shown song, for the tooltip of its saved mark
  // . Songs not in the library can't be in a playlist.
  let held = $state<Record<number, PlaylistRef[]>>({});
  $effect(() => {
    if (!playlists) return;
    void playlists.version;
    const ids = results.map((r) => r.library?.track_id).filter((id): id is number => id != null);
    playlists.membership(ids).then(
      (m) => (held = m),
      () => (held = {}),
    );
  });

  // Picking results: the selection is by link, in the order shown, and lets
  // go when the results change (another pill or query).
  const order = $derived(results.map((r) => r.url));
  const selection = new Selection<string>();
  $effect(() => selection.keep(order));

  function picked(r: SearchResult): SearchResult[] {
    const byUrl = new Map(results.map((x) => [x.url, x]));
    return selection
      .target(r.url, order)
      .map((u) => byUrl.get(u))
      .filter((x) => x != null);
  }

  function rowDragStart(e: DragEvent, r: SearchResult) {
    const rs = picked(r);
    startSongDrag(e, { kind: "songs", songs: rs, label: rs.length === 1 ? rs[0].title : `${rs.length} songs` });
  }

  async function openMenu(e: MouseEvent, r: SearchResult) {
    e.preventDefault();
    const { clientX: x, clientY: y } = e;
    const rs = picked(r);
    const one = rs.length === 1 ? rs[0] : null;
    const items = songMenu(
      rs.map((x) => resultSong(x, library)),
      {
        player,
        library,
        ratings,
        privacy,
        battles,
        playlists,
        later,
        play: one ? () => play(one) : () => player?.playItems(rs.map((x) => songSpec(x))),
        onAdded: (i, t) => (rs[i].library = { track_id: t.id, downloaded: hasFile(t) }),
        artist: one?.artist_page ? () => view.openArtist({ ...one.artist_page!, name: one.artist }) : null,
        album: one?.release_page ? () => openRelease(one.release_page!, one.album) : null,
        inPlaylists: one && playlists ? await playlists.inMenu(one.library?.track_id, openPlaylist) : null,
      },
    );
    menu = { x, y, items, title: selectionTitle(rs.length) };
  }

  let listWidth = $state(0);
  /** A possible-match question needs the wide status column. */
  const tight = $derived(listWidth > 0 && listWidth < TIGHT_RESULTS && !results.some((r) => !r.library && r.possible));
</script>

{#snippet header()}
  <div class="head row" class:album={showAlbum} class:tight aria-hidden="true">
    <span></span>
    <span>Title</span>
    {#if showAlbum}<span>Album</span>{/if}
    <span class="year">Released</span>
    <span class="right">Length</span>
    <span>Status</span>
    <span>Source</span>
    <span></span>
  </div>
{/snippet}

{#if list.state === "loading"}
  <!-- The column header shows while searching, so the results fill in under it without a jump. -->
  {#if limit == null}{@render header()}{/if}
  <Skeleton count={limit ?? 6} label={`Searching ${label}`} />
{:else if list.state === "error"}
  <p class="error" role="alert" title={list.error ?? ""}>{plainSearchError(list.error ?? "", site)}</p>
  {#if onLibrary}
    <p class="quiet">
      Your own songs can still be searched:
      <button class="link-button" onclick={onLibrary}>Search your library</button>
    </p>
  {/if}
{:else}
  {#if list.notice && limit == null}
    <p class="warning" role="status"><Icon name="warning" size="sm" />{list.notice}</p>
  {/if}
  {#if results.length === 0}
    <p class="quiet">Nothing on {label} for “{list.query}”.</p>
  {:else}
    {#if limit == null}{@render header()}{/if}
    <ul
      class="list"
      class:tight
      aria-label={`${label} results`}
      bind:clientWidth={listWidth}
    >
      {#each results as r, n (r.source_id || r.url)}
        {@const current = player?.isCurrentSong({ id: r.library?.track_id, source_url: r.url }) ?? false}
        {@const st = resultStatus(r, library.downloads[r.url])}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
        <li
          class="row"
          class:album={showAlbum}
          class:current
          class:selected={selection.has(r.url)}
          aria-current={current ? "true" : undefined}
          draggable={playlists ? "true" : undefined}
          ondragstart={(ev) => rowDragStart(ev, r)}
          ondragend={endSongDrag}
          data-row={n}
          onmousedown={(ev) => selection.sweep(ev, n, order)}
          onclick={(ev) => onRowItself(ev) && selection.click(ev, r.url, order)}
          ondblclick={(ev) => onRowItself(ev) && play(r)}
          oncontextmenu={(e) => openMenu(e, r)}
        >
          {#if player}
            <button class="cover-play" title="Play" aria-label={`Play ${r.title}`} onclick={() => play(r)}>
              <Cover src={songArt(r)} size="xs" />
              <span class="overlay"><Icon name="play" size="sm" filled /></span>
            </button>
          {:else}
            <Cover src={songArt(r)} size="xs" />
          {/if}
          <SongNames {r} onArtist={(a, name) => view.openArtist({ ...a, name })} onRelease={openRelease} />
          {#if showAlbum}
            {#if r.album && r.release_page}
              {@const k = r.release_page}
              <span class="dim"><button class="link" title={r.album} onclick={() => openRelease(k, r.album)}>{r.album}</button></span>
            {:else}<span class="dim" title={r.album ?? ""}>{r.album ?? ""}</span>{/if}
          {/if}
          <span class="dim tabular year">{formatRelease(years.released(r))}</span>
          <span class="dim tabular right">{r.duration != null ? formatTime(r.duration) : ""}</span>
          <span class="status">
            {#if st.kind !== "none" || !r.possible}
              <SongStatus
                status={st}
                site={siteOf(sourceFromUrl(r.url))}
                title={r.title}
                playlists={r.library ? (held[r.library.track_id] ?? []).map((p) => p.name) : []}
                onDownload={library.downloadsOn ? () => library.download(r.url, r.title, songArt(r)) : undefined}
              />
            {:else if r.possible}<PossibleMatch {r} />{/if}
          </span>
          <span class="src"><SourceMark site={r.local ? "local" : siteOf(sourceFromUrl(r.url))} /></span>
          <span class="actions">
            <!-- In the library is shown by the status marks, not a second mark here. -->
            {#if !r.library}
              <button class="icon-button" title="Add to library" aria-label={`Add ${r.title} to library`} onclick={() => add(r)}>
                <Icon name="plus" size="sm" />
              </button>
            {/if}
            <button class="icon-button more" title="More" aria-label={`More for ${r.title}`} onclick={(e) => openMenu(e, r)}>
              <Icon name="more" size="sm" />
            </button>
          </span>
        </li>
      {/each}
    </ul>
    {#if limit == null}
      <div class="end">
        {#if list.loadingMore}
          <Loading label={`Loading more from ${label}`} />
        {:else if list.moreError}
          <p class="error" title={list.moreError}>
            {plainSearchError(list.moreError, site)}
            <button class="link-button" onclick={() => list.loadMore()}>Try again</button>
          </p>
        {:else if list.more}
          <!-- Comes into view near the bottom: the next page loads. -->
          <span class="marker" use:nearEnd={() => list.loadMore()}></span>
        {:else if results.length > 20}
          <p class="quiet small">That's everything {label} has for “{list.query}”.</p>
        {/if}
      </div>
    {/if}
  {/if}
{/if}

<svelte:window onkeydown={(e) => selectionKeys(e, selection, order)} />

{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} title={menu.title} onClose={() => (menu = null)} />
{/if}

<style>
  .quiet {
    color: var(--color-text-tertiary);
  }
  .small {
    font-size: var(--font-size-sm);
  }
  .link-button {
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-secondary);
    font: inherit;
    text-decoration: underline;
  }
  .link-button:hover {
    color: var(--color-text);
  }
  .error {
    color: var(--color-danger);
    user-select: text;
  }
  .warning {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin: 0 0 var(--space-4);
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-md);
    background: var(--color-warning-bg);
    color: var(--color-warning);
    font-size: var(--font-size-sm);
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .end {
    display: flex;
    justify-content: center;
    min-height: var(--row-height);
    align-items: center;
  }
  .marker {
    display: block;
    width: 100%;
    height: var(--border-width);
  }
  .row {
    display: grid;
    grid-template-columns: var(--art-xs) minmax(0, 1fr) calc(var(--space-8) * 2) var(--space-8) var(--status-width-sm) var(--space-8) calc(var(--control-size) * 2);
    align-items: center;
    gap: var(--space-4);
    height: var(--row-height);
    padding: 0 var(--space-4);
    border-radius: var(--radius-md);
  }
  .row.album {
    grid-template-columns: var(--art-xs) minmax(0, 3fr) minmax(0, 2fr) calc(var(--space-8) * 2) var(--space-8) var(--status-width-sm) var(--space-8) calc(var(--control-size) * 2);
  }
  /* Both side panels open: the release year steps aside and the status
     column closes up, so titles stay readable. */
  .head.tight,
  .tight .row {
    grid-template-columns: var(--art-xs) minmax(0, 1fr) var(--space-8) var(--status-icons-width) var(--space-8) calc(var(--control-size) * 2);
  }
  .head.tight.album,
  .tight .row.album {
    grid-template-columns: var(--art-xs) minmax(0, 3fr) minmax(0, 2fr) var(--space-8) var(--status-icons-width) var(--space-8) calc(var(--control-size) * 2);
  }
  .head.tight .year,
  .tight .year {
    display: none;
  }
  .list .row:hover {
    background: var(--color-surface-hover);
  }
  .list .row.selected {
    background: var(--color-surface-active);
  }
  .head {
    position: sticky;
    top: 0;
    z-index: 1;
    height: var(--button-height);
    border-bottom: var(--border-width) solid var(--color-border);
    border-radius: 0;
    background: var(--color-surface);
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  .row > span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .right {
    text-align: right;
  }
  .link {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
  }
  .link:hover {
    color: var(--color-text);
    text-decoration: underline;
  }
  .dim,
  .status {
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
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
    background: var(--color-overlay);
    opacity: 0;
    transition: opacity var(--duration-fast) var(--ease);
  }
  .row:hover .overlay,
  .cover-play:focus-visible .overlay {
    opacity: 1;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
  }
  .icon-button {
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
  .row:hover .icon-button,
  .icon-button:focus-visible {
    opacity: 1;
  }
  .icon-button:hover {
    color: var(--color-text);
    background: var(--color-surface-active);
  }
  .status {
    display: flex;
    align-items: center;
  }
</style>
