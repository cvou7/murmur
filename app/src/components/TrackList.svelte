<script lang="ts">
  // A compact song list for artist and release pages: number or
  // tiny cover, title and artist, plays, length, status and actions. Playing
  // a song queues the rest of the list after it, the way an album plays.
  // Rows can be picked with Ctrl and Shift for the menu and dragging.
  import StickyGlass from "./StickyGlass.svelte";
  import { fitRow } from "../lib/rowfit";
  import type { Snippet } from "svelte";
  import { hasFile } from "../lib/track";
  import { songArt } from "../lib/api";
  import { formatTime, usePlayer } from "../lib/player.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { artistNames, useArtists } from "../lib/artists.svelte";
  import { useRatings } from "../lib/ratings.svelte";
  import { usePrivacy } from "../lib/privacy.svelte";
  import { useBattles } from "../lib/battle.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import { useLater } from "../lib/later.svelte";
  import { endSongDrag, startSongDrag } from "../lib/drag.svelte";
  import { resultStatus, siteOf, sourceMark } from "../lib/search";
  import type { ArtistKey, ItemSpec, PlaylistRef, SearchResult } from "../lib/types";
  import Cover from "./Cover.svelte";
  import Icon from "./Icon.svelte";
  import RowPlay from "./RowPlay.svelte";
  import SongStatus from "./SongStatus.svelte";
  import SourceMark from "./SourceMark.svelte";
  import { sourceFromUrl } from "../lib/jobs";
  import PossibleMatch from "./PossibleMatch.svelte";
  import RowMenu, { type MenuEntry, type MenuItem } from "./RowMenu.svelte";
  import { Selection, onRowItself, selectionKeys, selectionTitle } from "../lib/selection.svelte";
  import { resultSong, songMenu } from "../lib/songmenu";
  import SongNames from "./SongNames.svelte";
  import RatingBox from "./RatingBox.svelte";
  import { rowSpec } from "../lib/pages";

  let {
    tracks,
    numbered = false,
    showPlays = false,
    label,
    onArtist,
    onRelease,
    here = null,
    release,
    onPlaylist,
    showSite = true,
    keepSite = false,
    dimMissing = false,
    headed = false,
    note,
    noteCell,
    extra,
    rowActions,
    onName,
    onDelete,
    group,
  }: {
    tracks: SearchResult[];
    /** Track numbers instead of covers (inside a release). */
    numbered?: boolean;
    showPlays?: boolean;
    label: string;
    /** Opens an artist page; absent when there are none. */
    onArtist?: (a: ArtistKey, name: string | null) => void;
    /** Opens the release a song is on; absent inside a release. */
    onRelease?: (k: ArtistKey, title: string | null) => void;
    /** The artist whose page this is, never linked to itself. */
    here?: ArtistKey | null;
    /** The release this list is, so queued songs link back to it. */
    release?: ArtistKey;
    /** Opens a playlist ("In playlists"). */
    onPlaylist?: (p: PlaylistRef, at?: number) => void;
    /** The site mark on each row; off where every song is from one site. */
    showSite?: boolean;
    /** Narrowing keeps the site mark and drops plays and rating first. */
    keepSite?: boolean;
    /** Songs that aren't in the library are shown dimmed (a whole album). */
    dimMissing?: boolean;
    /** Laid out as a playlist is: column headings, and each row numbered. */
    headed?: boolean;
    /** A column of the list's own, after the names (a mix's "Relation"). */
    note?: { heading: string; of: (r: SearchResult, i: number) => string };
    /** How a note is drawn, where it's more than its words. */
    noteCell?: Snippet<[SearchResult, number]>;
    /** The list's own items at the foot of the menu, for the songs picked. */
    extra?: (rs: SearchResult[]) => MenuItem[];
    /** Two more buttons of the list's own, before a row's. */
    rowActions?: Snippet<[SearchResult, number]>;
    /** Looks up an artist the site gave no page for. */
    onName?: (name: string, r: SearchResult) => void;
    /** The Delete key, on the songs picked. */
    onDelete?: (rs: SearchResult[]) => void;
    /** Several lists that pick as one (History's days): the selection, every
     * row of all of them with a key each, and where this list's rows start. */
    group?: { selection: Selection<string>; rows: SearchResult[]; keys: string[]; start: number };
  } = $props();

  // A headed list drops columns as it narrows; the note goes last, as it's
  // what the list adds.
  let width = $state(0);
  const wide = (from: number) => !headed || width === 0 || width >= from;
  const rated = $derived(wide(820));
  const stated = $derived(wide(740));
  // The list's own buttons are in the menu too.
  const acting = $derived(rowActions != null && wide(620));
  const wideForLength = $derived(wide(380));
  const noted = $derived(note != null && wide(460));

  const player = usePlayer();
  const library = useLibrary();
  // Null when the artists module is off.
  const artistPages = useArtists();
  // Songs already in the library: keep which artist pages the site links.
  $effect(() => artistPages?.noteRows(tracks));
  // Null when the ratings module is off: no rating column or menu items then.
  const ratings = useRatings();
  // Null when neither Last.fm nor ListenBrainz is on: no \"Don't scrobble\" then.
  const privacy = usePrivacy();
  // Null when the battle module is off: no "Battle" in the song menu.
  const battles = useBattles();
  // Null when the playlists module is off: no playlist items then.
  const playlists = usePlaylists();
  // Null when the listen-later module is off: no "Save for later" then.
  const later = useLater();
  let menu = $state<{ x: number; y: number; items: MenuEntry[]; title?: string | null } | null>(null);

  /** The Source column's mark, from the list's own records when it has them. */
  const markOf = (r: SearchResult) =>
    r.source !== undefined
      ? (sourceMark(r.source) ?? siteOf(sourceFromUrl(r.url)))
      : r.local
        ? "local"
        : siteOf(sourceFromUrl(r.url));

  const spec = (r: SearchResult): ItemSpec => rowSpec(r, release);

  /**
   * The row of the song that's playing. Its own link first; failing that, the
   * same song from another upload of it, since a song played from search is
   * often a different video from the album's copy: same release (or artist)
   * and title, and about the same length.
   */
  const playingRow = $derived.by(() => {
    const c = player?.current;
    if (!player || !c) return -1;
    const byLink = tracks.findIndex((r) => player.isCurrentSong({ id: r.library?.track_id, source_url: r.url }));
    if (byLink >= 0 || !c.title) return byLink;
    const title = c.title.trim().toLowerCase();
    const rel = c.pages?.release;
    const sameRelease = rel != null && release != null && rel.site === release.site && rel.id === release.id;
    return tracks.findIndex(
      (r) =>
        r.title.trim().toLowerCase() === title &&
        (sameRelease ||
          (r.artist != null &&
            c.artist != null &&
            r.artist.toLowerCase() === c.artist.toLowerCase() &&
            r.duration != null &&
            c.duration != null &&
            Math.abs(r.duration - c.duration) <= 3)),
    );
  });

  /** Songs that can play: a playlist's grayed-out songs are only shown. */
  const playable = $derived(tracks.filter((r) => !r.unavailable));
  /** A library song its source removed: dimmed, passed over, still tried
   * when it's the one asked for. */
  const removed = (r: SearchResult) => library.isGone({ source_gone: r.gone });

  function play(i: number) {
    const list = playable.filter((r) => !removed(r) || r === tracks[i]);
    const at = list.indexOf(tracks[i]);
    if (at < 0) return;
    player?.playItems(list.map(spec), at, undefined, true);
  }

  /** Rates a song; one that isn't in the library yet goes in first. */
  async function rate(r: SearchResult, v: number | null) {
    if (!ratings) return;
    if (!r.library) {
      if (v == null) return;
      await add(r);
    }
    if (r.library) await ratings.set([r.library.track_id], v);
  }

  const question = $derived(tracks.some((r) => !r.library && r.possible));
  const fit = $derived(fitRow(width, { plays: showPlays, rating: ratings != null, site: showSite, question, keepSite }));
  const plays = $derived(headed ? showPlays : fit.plays);
  const stars = $derived(headed ? ratings != null && rated : fit.rating);
  const site = $derived(headed ? showSite : fit.site);
  const timed = $derived(headed ? wideForLength : fit.length);

  /** Lead, names, plays, rating, length, status, actions. */
  const cols = $derived(
    [
      headed ? "var(--space-7)" : "",
      "var(--art-xs)",
      !plays ? "minmax(0, 1fr)" : !headed && fit.tight ? "minmax(0, 1fr) var(--plays-width)" : "minmax(0, 3fr) minmax(0, 1fr)",
      noted ? "minmax(0, 0.8fr)" : "",
      stars ? "var(--rating-width)" : "",
      timed ? "var(--space-8)" : "",
      !stated ? "" : !headed && fit.tight && !question ? "var(--status-icons-width)" : "var(--status-width-sm)",
      site ? "var(--space-8)" : "",
      acting ? "calc(var(--control-size) * 4)" : "calc(var(--control-size) * 2)",
    ]
      .filter(Boolean)
      .join(" "),
  );

  async function add(r: SearchResult) {
    if (r.library) return;
    const t = await library.add(r);
    if (t) r.library = { track_id: t.id, downloaded: hasFile(t) };
  }

  /** What picks a row: its link. A group gives its own, as a song can repeat. */
  const keyOf = (r: SearchResult) => r.url;
  /** A row's place among all the rows picked from, and its key there. */
  const place = (i: number) => (group?.start ?? 0) + i;
  const rowKey = (r: SearchResult, i: number) => group?.keys[place(i)] ?? keyOf(r);
  const order = $derived(group?.keys ?? tracks.flatMap((r, i) => (r.unavailable ? [] : [keyOf(r)])));
  const own = new Selection<string>();
  const selection = $derived(group?.selection ?? own);
  $effect(() => selection.keep(order));
  /** The rows with these keys, in every list of the group. */
  function rowsOf(keys: string[]): SearchResult[] {
    const byKey = new Map(group ? group.rows.map((x, n) => [group.keys[n], x]) : tracks.map((x) => [keyOf(x), x]));
    return keys.map((k) => byKey.get(k)).filter((x) => x != null);
  }

  function picked(r: SearchResult, i: number): SearchResult[] {
    return rowsOf(selection.target(rowKey(r, i), order));
  }

  function rowDragStart(e: DragEvent, r: SearchResult, i: number) {
    const rs = picked(r, i);
    const label = rs.length === 1 ? rs[0].title : `${rs.length} songs`;
    // Library songs (a library artist's page) go by their IDs.
    const ids = rs.map((x) => (x.local ? x.library?.track_id : undefined));
    if (ids.every((id) => id != null)) startSongDrag(e, { kind: "tracks", ids: ids as number[], label });
    else startSongDrag(e, { kind: "songs", songs: rs, label });
  }

  async function openMenu(e: MouseEvent, r: SearchResult, i: number) {
    e.preventDefault();
    const { clientX: x, clientY: y } = e;
    const rs = picked(r, i);
    const one = rs.length === 1 ? rs[0] : null;
    const a = one?.artist_page;
    const k = one?.release_page;
    const items = songMenu(
      rs.map((x) => resultSong(x, library, release)),
      {
        player,
        library,
        ratings,
        privacy,
        battles,
        playlists,
        later,
        play: one ? () => play(i) : () => player?.playItems(rs.map(spec)),
        onAdded: (n, t) => (rs[n].library = { track_id: t.id, downloaded: hasFile(t) }),
        // Never a link to the page you're on.
        artist:
          onArtist && a && !(here && here.site === a.site && here.id === a.id)
            ? () => onArtist(a, one!.artist)
            : onName && !a && one?.artist
              ? () => onName(artistNames([{ text: one.artist!, page: null }], artistPages)[0].text, one)
              : null,
        album: onRelease && k ? () => onRelease(k, one!.album) : null,
        inPlaylists: one && playlists && onPlaylist ? await playlists.inMenu(one.library?.track_id, onPlaylist) : null,
        end: extra?.(rs),
      },
    );
    menu = { x, y, items, title: selectionTitle(rs.length) };
  }
</script>

{#if headed}
  <div class="row head-row" style:grid-template-columns={cols}>
    <StickyGlass />
    <span class="right">#</span>
    <span></span>
    <span>Title · Artist</span>
    {#if noted}<span>{note!.heading}</span>{/if}
    {#if stars}<span class="rate">Rating</span>{/if}
    {#if timed}<span class="right">Length</span>{/if}
    {#if stated}<span>Status</span>{/if}
    <span></span>
  </div>
{/if}
<ul class="list" aria-label={label} bind:clientWidth={width}>
  {#each tracks as r, i (rowKey(r, i))}
    {#if r.unavailable}
      <!-- Removed or not playable on the site: shown quietly, nothing to do with it. -->
      <li class="row gone" style:grid-template-columns={cols} title="Not available on the site any more">
        <span class="lead"><Cover src={songArt(r)} size="xs" /></span>
        <span class="names">
          <span class="gone-title">{r.title}</span>
          <span class="gone-sub">{r.artist ? `${r.artist} · ` : ""}Not available any more</span>
        </span>
        {#if plays}<span></span>{/if}
        {#if noted}<span></span>{/if}
        {#if stars}<span></span>{/if}
        {#if timed}<span class="dim tabular right">{r.duration != null ? formatTime(r.duration) : ""}</span>{/if}
        {#if stated}<span></span>{/if}
        {#if site}<span></span>{/if}
        <span></span>
      </li>
    {:else}
    {@const current = i === playingRow}
    {@const st = resultStatus(r, library.downloads[r.url])}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
    <li
      class="row"
      class:plays={plays}
      style:grid-template-columns={cols}
      class:current
      class:missing={dimMissing && !r.library}
      class:selected={selection.has(rowKey(r, i))}
      class:removed={removed(r)}
      title={removed(r) ? library.goneNote({ source: sourceFromUrl(r.url) ?? "youtube" }) : undefined}
      aria-current={current ? "true" : undefined}
      draggable={playlists ? "true" : undefined}
      ondragstart={(ev) => rowDragStart(ev, r, i)}
      ondragend={endSongDrag}
      data-row={place(i)}
      onmousedown={(ev) => selection.sweep(ev, place(i), order)}
      onclick={(ev) => onRowItself(ev) && selection.click(ev, rowKey(r, i), order)}
      ondblclick={(ev) => onRowItself(ev) && play(i)}
      oncontextmenu={(e) => openMenu(e, r, i)}
    >
      {#if headed}
        <span class="dim"><RowPlay number={i + 1} {current} title={r.title} onPlay={() => play(i)} /></span>
      {/if}
      {#if numbered}
        <span class="lead number">
          <RowPlay number={r.track_number ?? i + 1} {current} title={r.title} onPlay={() => play(i)} centered />
        </span>
      {:else if player && !headed}
        <button class="lead cover-play" title="Play" aria-label={`Play ${r.title}`} onclick={() => play(i)}>
          <Cover src={songArt(r)} size="xs" />
          <span class="overlay"><Icon name="play" size="sm" filled /></span>
        </button>
      {:else}
        <span class="lead"><Cover src={songArt(r)} size="xs" /></span>
      {/if}
      <SongNames {r} {here} page={release} {onArtist} {onRelease} onName={onName && ((n) => onName(n, r))} />
      {#if plays}<span class="dim tabular" title={r.plays ?? ""}>{r.plays ?? ""}</span>{/if}
      {#if noted}<span class="dim" title={note!.of(r, i)}>{#if noteCell}{@render noteCell(r, i)}{:else}{note!.of(r, i)}{/if}</span>{/if}
      {#if ratings && stars}
        <span class="rate">
          <RatingBox value={ratings.rating(r.library?.track_id)} label={r.title} onSave={(v) => void rate(r, v)} />
        </span>
      {/if}
      {#if timed}<span class="dim tabular right">{r.duration != null ? formatTime(r.duration) : ""}</span>{/if}
      {#if stated}
      <span class="status">
        {#if st.kind !== "none" || !r.possible}
          <SongStatus
            status={st}
            site={siteOf(sourceFromUrl(r.url))}
            title={r.title}
            onDownload={library.downloadsOn && sourceFromUrl(r.url) ? () => library.download(r.url, r.title, songArt(r)) : undefined}
          />
        {:else if r.possible}<PossibleMatch {r} />{/if}
      </span>
      {/if}
      {#if site}<span class="src"><SourceMark site={markOf(r)} /></span>{/if}
      <span class="actions">
        {#if acting}{@render rowActions!(r, i)}{/if}
        <!-- In the library is shown by the status marks, not a second mark here. -->
        {#if !r.library}
          <button
            class="icon-button"
            title="Add to library"
            aria-label={`Add ${r.title} to library`}
            onclick={() => add(r)}
          >
            <Icon name="plus" size="sm" />
          </button>
        {/if}
        <button class="icon-button" title="More" aria-label={`More for ${r.title}`} onclick={(e) => openMenu(e, r, i)}>
          <Icon name="more" size="sm" />
        </button>
      </span>
    </li>
    {/if}
  {/each}
</ul>

<svelte:window
  onkeydown={(e) => {
    // One list of a group answers the keys for all of them.
    if (!group?.start) selectionKeys(e, selection, order, true, onDelete && ((keys) => onDelete(rowsOf(keys))));
  }}
/>

{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} title={menu.title} onClose={() => (menu = null)} />
{/if}

<style>
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .row {
    display: grid;
    grid-template-columns: var(--art-xs) minmax(0, 1fr) var(--space-8) var(--status-width-sm) calc(var(--control-size) * 2);
    align-items: center;
    gap: var(--space-4);
    height: var(--row-height);
    padding: 0 var(--space-4);
    border-radius: var(--radius-md);
  }
  /* Stays while the songs scroll under it, as a playlist's does. */
  .head-row {
    position: sticky;
    top: 0;
    z-index: 2;
    background: var(--color-sticky);
    height: var(--button-height);
    border-bottom: var(--border-width) solid var(--color-border);
    border-radius: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  .head-row:hover {
    background: var(--color-sticky);
  }
  .row.plays {
    grid-template-columns: var(--art-xs) minmax(0, 3fr) minmax(0, 1fr) var(--space-8) var(--status-width-sm) calc(var(--control-size) * 2);
  }
  .row:hover {
    background: var(--color-surface-hover);
  }
  /* A song the site no longer has: there, but quiet. */
  .row.gone {
    color: var(--color-text-tertiary);
  }
  .row.gone:hover {
    background: none;
  }
  .names {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .gone-title,
  .gone-sub {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .gone-sub {
    font-size: var(--font-size-sm);
  }
  .row.gone .lead {
    filter: grayscale(1);
  }
  .row.removed > :global(:not(.actions)) {
    opacity: var(--gone-opacity);
  }
  /* Everything but the buttons that add it. */
  .row.missing > :global(:not(.actions)) {
    opacity: 0.4;
  }
  .row.selected {
    background: var(--color-surface-active);
  }
  /* The song that's playing, as in a playlist (its title is colored by SongNames). */
  .row.current .number {
    color: var(--accent, var(--color-accent-fallback));
  }
  .row > span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .right {
    text-align: right;
  }
  .dim,
  .status {
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .lead {
    position: relative;
    display: grid;
    place-items: center;
    width: var(--art-xs);
    height: var(--art-xs);
    padding: 0;
    border: none;
    background: none;
    border-radius: var(--radius-art);
    overflow: hidden;
    color: var(--color-text-secondary);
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
  .rate {
    display: flex;
    justify-content: center;
  }
</style>
