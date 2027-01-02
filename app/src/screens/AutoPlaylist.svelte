<script lang="ts">
  import StickyGlass from "../components/StickyGlass.svelte";
  import { menuAt } from "../lib/menuat";
  import Said from "../components/Said.svelte";
  import { keep, kept } from "../lib/keep";
  import { windowed } from "../lib/windowed.svelte";
  import { formatRelease } from "../lib/dates";
  import ColumnHead from "../components/ColumnHead.svelte";
  import SortLabel from "../components/SortLabel.svelte";
  import { hasFile, trackArt } from "../lib/track";
  import Skeleton from "../components/Skeleton.svelte";
  // One auto playlist: its name, the rules in words, Play and
  // Shuffle, and the songs that match right now, as a list that can't be
  // reordered or added to (the rules decide). It's worked out each time it
  // opens and again when the library, playlists or ratings change. Search,
  // sort and columns work as on the other lists; rows can be picked and
  // dragged onto playlists.
  import { untrack } from "svelte";
  import { ApiError, get } from "../lib/api";
  import { formatTime, usePlayer } from "../lib/player.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { useRatings } from "../lib/ratings.svelte";
  import { usePrivacy } from "../lib/privacy.svelte";
  import { useBattles } from "../lib/battle.svelte";
  import { useLater } from "../lib/later.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import { useSongCredits } from "../lib/songcredits.svelte";
  import { useAutoPlaylists, type AutoView } from "../lib/autoplaylists.svelte";
  import { joinWord, sortWords, specParts, specWords, type Have, type Spec } from "../lib/autorules";
  import { autoPictureUrl } from "../lib/api";
  import { isPicture } from "../lib/picture";
  import EditDetails from "../components/EditDetails.svelte";
  import HeadCover from "../components/HeadCover.svelte";
  import { totalLength } from "../lib/pages";
  import { resultStatus, siteOf, sourceMark } from "../lib/search";
  import { songFits } from "../lib/libraryfind";
  import { query, sortBy, sourceName, type Sort } from "../lib/find";
  import type { Track } from "../lib/types";
  import type { View } from "../lib/view.svelte";
  import CreditsLeft from "../components/CreditsLeft.svelte";
  import FoundBy from "../components/FoundBy.svelte";
  import LibraryArtists from "../components/LibraryArtists.svelte";
  import LibraryAlbum from "../components/LibraryAlbum.svelte";
  import LibraryTitle from "../components/LibraryTitle.svelte";
  import Cover from "../components/Cover.svelte";
  import Icon from "../components/Icon.svelte";
  import RowPlay from "../components/RowPlay.svelte";
  import AutoRules from "../components/AutoRules.svelte";
  import RowMenu, { divider, type MenuEntry } from "../components/RowMenu.svelte";
  import { Selection, onRowItself, selectionKeys, selectionTitle } from "../lib/selection.svelte";
  import { songMenu, trackSong } from "../lib/songmenu";
  import { libraryGo } from "../lib/goto";
  import { useArtists } from "../lib/artists.svelte";
  import { artistPlaces } from "../lib/librarylists.svelte";
  import { endSongDrag, startSongDrag } from "../lib/drag.svelte";
  import ConfirmDialog from "../components/ConfirmDialog.svelte";
  import RemoveSongsDialog from "../components/RemoveSongsDialog.svelte";
  import ListSearch from "../components/ListSearch.svelte";
  import ListTools from "../components/ListTools.svelte";
  import { columnChoices, gridColumns, fitColumns, showing, sortedColumn, type ColumnId } from "../lib/columns";
  import RatingBox from "../components/RatingBox.svelte";
  import SongStatus from "../components/SongStatus.svelte";
  import SourceMark from "../components/SourceMark.svelte";
  import { trackYears } from "../lib/trackyears.svelte";
  import DownloadAll from "../components/DownloadAll.svelte";
  import { NARROW_LIST } from "../lib/virtual";
  import { formatDate } from "../lib/dates";

  let { view, fallback }: { view: View; fallback: () => void } = $props();
  const player = usePlayer();
  const library = useLibrary();
  // Each song's year, for the Year column.
  $effect(() => trackYears.want(library.version));
  // Null when the ratings module is off: no rating column or menu items then.
  const ratings = useRatings();
  // Null when neither Last.fm nor ListenBrainz is on: no "Don't scrobble" then.
  const privacy = usePrivacy();
  // Null when the battle module is off: no "Battle" in the song menu.
  const battles = useBattles();
  // Null when the listen-later module is off: no "Save for later" then.
  const later = useLater();
  // Null when the artists module is off: no Go to artist/album for library songs then.
  const artistPages = useArtists();
  // Null when the playlists module is off.
  const playlists = usePlaylists();
  // This screen exists only with the auto playlists module on.
  const autos = useAutoPlaylists()!;
  // Null when the song credits module is off: no producer rule then.
  const songCredits = useSongCredits();

  type Slot = { state: "loading" } | { state: "done"; data: AutoView } | { state: "error"; message: string };
  let slot = $state<Slot>({ state: "loading" });
  let menu = $state<{ x: number; y: number; items: MenuEntry[]; title?: string | null } | null>(null);
  let confirming = $state(false);
  /** The rules card on the page, and the name and picture dialog. */
  let editing = $state(false);
  let detailing = $state(false);
  /** Songs asked to be removed from the whole library, awaiting the answer. */
  let removeAsk = $state<{ ids: number[]; withFiles: number } | null>(null);

  const id = $derived(view.auto?.id ?? null);

  // Another list starts with its rules closed, unless it was opened to edit them.
  $effect(() => {
    void id;
    untrack(() => (editing = false));
  });
  $effect(() => {
    if (id == null || autos.openRules !== id) return;
    editing = true;
    autos.openRules = null;
  });

  async function load(want: number, quiet: boolean) {
    if (!quiet) {
      const had = kept<AutoView>(`auto:${want}`);
      slot = had ? { state: "done", data: had } : { state: "loading" };
      quiet = had != null;
    }
    try {
      const data = await get<AutoView>(`/api/autoplaylists/${want}`);
      if (want !== id) return;
      slot = { state: "done", data };
      keep(`auto:${want}`, data);
      if (view.auto?.name !== data.name) view.renameAuto(data.id, data.name);
    } catch (e) {
      if (want !== id) return;
      // Deleted elsewhere (or before a restart): it leaves the history.
      if (e instanceof ApiError && e.status === 404) return fallback();
      if (!quiet) slot = { state: "error", message: e instanceof ApiError ? e.message : String(e) };
    }
  }

  $effect(() => {
    if (id != null) load(id, false);
  });

  // Worked out again when the library, playlists, ratings, producers or the rules change.
  let seen = `${library.version}:${playlists?.version}:${ratings?.version}:${autos.version}:${songCredits?.version}`;
  $effect(() => {
    const v = `${library.version}:${playlists?.version}:${ratings?.version}:${autos.version}:${songCredits?.version}`;
    if (v === seen) return;
    seen = v;
    if (id != null && slot.state === "done") load(id, true);
  });

  const a = $derived(slot.state === "done" ? slot.data : null);
  const name = $derived(a?.name ?? view.auto?.name ?? "");
  const songs = $derived(slot.state === "done" ? slot.data.tracks : []);
  const length = $derived(a ? totalLength([{ duration: a.duration }]) : null);
  const have = $derived<Have>({ plays: player != null, ratings: ratings != null, playlists: playlists != null, producers: songCredits?.enabled ?? false });
  const names = $derived({
    playlist: (pid: number) => playlists?.list.find((p) => p.id === pid)?.name ?? null,
    folder: (fid: number) => playlists?.folders.find((f) => f.id === fid)?.name ?? null,
  });
  // A removed song is passed over, unless it's the very one asked for.
  const playable = (t: Track) => (hasFile(t) || t.source_url != null) && !library.isGone(t);

  // Search and sort. The list's own order is the rules' sort.
  let findText = $state("");
  const sortKey = $derived(`auto:${id}`);
  const sort = $derived(id != null ? view.sortOf(sortKey) : null);
  const q = $derived(query(findText));
  const placeOf = artistPlaces(artistPages, () => sort?.key === "artist", () => songs);
  const ordered = $derived(
    sortBy(songs, sort, (t) => ({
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
  // In a narrow main panel the Plays and Added columns step aside, so titles
  // keep their room (they're still sortable from a wide window).
  let listWidth = $state(0);
  const narrow = $derived(listWidth > 0 && listWidth < NARROW_LIST);
  // The columns are the playlist page's, with the same choices.
  const colsHave = $derived({ plays: player != null, ratings: ratings != null });
  const hidden = $derived(view.hiddenOf("playlist"));
  const wanted = (c: ColumnId) => showing(c, "playlist", hidden, colsHave, narrow);
  const fit = $derived(
    fitColumns(listWidth, columnChoices("playlist", colsHave).filter(wanted), view.widthsOf("playlist"), sortedColumn(sort)),
  );
  const col = (c: ColumnId) => wanted(c) && !fit.dropped.has(c);
  const cols = $derived(
    gridColumns(
      "var(--space-7) var(--art-xs) minmax(var(--title-min), 3fr)",
      {
        album: "minmax(0, 2fr)",
        added: "minmax(calc(var(--space-8) * 2), 1fr)",
        plays: "var(--plays-width)",
        rating: "var(--rating-width)",
        length: "calc(var(--space-8) + var(--icon-sm))",
        status: "var(--status-icons-width)",
        source: "var(--space-8)",
        year: "calc(var(--space-8) * 2)",
      },
      view.orderOf("playlist").filter((c) => columnChoices("playlist", colsHave).includes(c)),
      col,
      "var(--control-size)",
      view.widthsOf("playlist"),
      sortedColumn(sort),
    ),
  );
  const shown = $derived(q ? ordered.filter((t) => songFits(q, t, songCredits?.names)) : ordered);
  const drawn = windowed(() => shown.length, () => list);
  let list: HTMLOListElement | undefined = $state();
  // "Locate playing song": its row may not be in the page yet.
  // svelte-ignore state_referenced_locally
  let locateSeen = view.locating;
  $effect(() => {
    const n = view.locating;
    if (n === locateSeen || !shown.length) return;
    locateSeen = n;
    untrack(() => {
      const at = shown.findIndex((t) => player?.isCurrentSong(t));
      if (at >= 0) void drawn.show(at);
    });
  });
  function setSort(s: Sort | null) {
    if (id != null) view.setSort(sortKey, s);
  }
  const order = $derived(shown.map((t) => t.id));
  const selection = new Selection<number>();
  $effect(() => selection.keep(songs.map((t) => t.id)));

  function picked(trackId: number): Track[] {
    return selection
      .target(trackId, order)
      .map((tid) => songs.find((t) => t.id === tid))
      .filter((t) => t != null);
  }

  function rowDragStart(e: DragEvent, trackId: number) {
    const ts = picked(trackId);
    if (!ts.length) return;
    drawn.hold();
    startSongDrag(e, { kind: "tracks", ids: ts.map((t) => t.id), label: ts.length === 1 ? ts[0].title : `${ts.length} songs` });
  }

  /** Songs that only stream and aren't on their way down already. */
  const missing = $derived(
    songs.filter((t) => {
      if (hasFile(t) || !t.source_url) return false;
      const d = library.downloads[t.source_url]?.status;
      return d !== "queued" && d !== "downloading" && d !== "done";
    }),
  );
  async function downloadMissing() {
    for (const t of missing) if (t.source_url) await library.download(t.source_url, t.title, t.cover_url);
  }

  function status(t: Track) {
    return resultStatus(
      { library: { track_id: t.id, downloaded: hasFile(t) } },
      t.source_url ? library.downloads[t.source_url] : undefined,
    );
  }

  /** Plays the list from that song on. Play and Shuffle also set shuffle; a
   * double-click leaves it. */
  function playFrom(trackId: number | null, shuffle?: boolean) {
    if (!player) return;
    const list = shown.filter((t) => playable(t) || (shuffle === undefined && t.id === trackId && t.source_url != null));
    if (!list.length) return;
    if (shuffle !== undefined) player.setShuffle(shuffle);
    const start = shuffle
      ? Math.floor(Math.random() * list.length)
      : Math.max(0, list.findIndex((t) => t.id === trackId));
    player.playTracks(
      list.map((t) => t.id),
      start,
      undefined,
      shuffle === undefined && trackId != null,
    );
  }

  function openMenu(e: MouseEvent, trackId: number) {
    e.preventDefault();
    const ts = picked(trackId);
    if (!ts.length) return;
    const one = ts.length === 1 ? ts[0] : null;
    const at = { x: e.clientX, y: e.clientY };
    const items = songMenu(
      ts.map((t) => trackSong(t, library)),
      {
        player,
        library,
        ratings,
        privacy,
        battles,
        listName: a?.name ?? null,
        playlists,
        later,
        play: one ? () => playFrom(one.id) : () => player?.playTracks(ts.filter(playable).map((t) => t.id)),
        ...libraryGo(one, view, artistPages),
        // Songs can leave the library from here (copies found while tidying
        // up); their files stay unless the confirm says otherwise.
        end: [
          {
            label: "Remove from library",
            run: () => {
              removeAsk = { ids: ts.map((t) => t.id), withFiles: ts.filter((t) => hasFile(t)).length };
            },
          },
        ],
      },
    );
    menu = { ...at, items, title: selectionTitle(ts.length) };
  }

  async function answerDelete(yes: boolean) {
    confirming = false;
    if (!yes || !a) return;
    if (await autos.remove(a.id)) fallback();
  }

  const picture = $derived(a && a.picture != null ? autoPictureUrl(a.id, a.picture) : null);
  const covers = $derived(songs.slice(0, 4).map((t) => ({ track_id: t.id })));
  const parts = $derived(a ? specParts(a, names) : []);
  /** Just made: nothing chooses its songs yet. */
  const unset = $derived(a != null && a.rules.length === 0 && a.limit == null);

  async function save(spec: Spec) {
    if (!a) return false;
    return (await autos.update(a.id, a.name, spec)) != null;
  }

  async function rename(newName: string) {
    detailing = false;
    if (!a || newName === a.name) return;
    const r = await autos.update(a.id, newName, {
      match_all: a.match_all,
      rules: a.rules,
      sort: a.sort,
      descending: a.descending,
      limit: a.limit,
    });
    if (r) view.renameAuto(r.id, r.name);
  }

  // A picture shows at once: the page takes it without waiting to reload.
  async function usePicture(file: File | undefined) {
    if (!file || !a) return;
    if (!isPicture(file)) {
      library.notice = "That isn't a picture. Choose a PNG, JPEG, WebP or GIF.";
      return;
    }
    const r = await autos.setPicture(a.id, file);
    if (r && slot.state === "done") slot.data.picture = r.picture;
  }

  async function useSongsCover() {
    if (!a) return;
    const r = await autos.clearPicture(a.id);
    if (r && slot.state === "done") slot.data.picture = r.picture;
  }

  function headerMenu(e: MouseEvent) {
    menu = {
      ...menuAt(e),
      items: [
        { label: "Edit details", icon: "edit", run: () => (detailing = true) },
        { label: unset ? "Add rules" : "Edit rules", icon: "settings", run: () => (editing = true) },
        divider,
        { label: "Delete auto playlist", run: () => (confirming = true) },
      ],
    };
  }
</script>

<div class="screen" data-scroll bind:clientWidth={listWidth}>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <header class="head" oncontextmenu={headerMenu}>
    {#if picture || songs[0]}
      <img
        class="backdrop"
        src={picture ?? trackArt({ id: songs[0].id })}
        alt=""
        draggable="false"
        onerror={(e) => ((e.currentTarget as HTMLImageElement).hidden = true)}
      />
    {/if}
    <div class="fade cover-shade"></div>
    <HeadCover {picture} {covers} onOpen={() => (detailing = true)} onFile={(f) => void usePicture(f)} />
    <div class="info on-art">
      <span class="kind"><Icon name="autoplaylist" size="sm" /> Auto playlist</span>
      <h1 title={name}><button class="name" title="Edit details" onclick={() => (detailing = true)}>{name}</button></h1>
      {#if a}
        <p class="meta tabular">
          <span>{a.tracks.length.toLocaleString()} {a.tracks.length === 1 ? "song" : "songs"}</span>
          {#if length}<span>· {length}</span>{/if}
        </p>
      {/if}
    </div>
  </header>

  {#if a && a.id === id && (editing || !unset || a.problem)}
    <div class="rules-area">
      {#if editing}
        {#key a.id}
          <AutoRules existing={a} {have} onSave={save} onClose={() => (editing = false)} />
        {/key}
      {:else if !unset}
        <!-- The rules as one sentence; clicking it opens them. -->
        <button class="strip" aria-expanded="false" title={specWords(a, names)} onclick={() => (editing = true)}>
          <span class="words">
            <span class="sentence">
              {#if parts.length === 0}
                Every song in your library
              {:else}
                Songs where
                {#each parts as part, i (i)}
                  {#if i > 0}<em>{` ${joinWord(a.match_all)} `}</em>{/if}
                  {#if part.bracket}({/if}{#each part.words as w, j (j)}{#if j > 0}<em>{` ${joinWord(part.all)} `}</em>{/if}{w}{/each}{#if part.bracket}){/if}
                {/each}
              {/if}
            </span>
            <span class="order">Sorted by {sortWords(a)}</span>
          </span>
          <span class="edit"><Icon name="edit" size="sm" /> Edit rules</span>
        </button>
      {/if}
      {#if a.problem && !editing}<p class="problem" role="alert"><Said text={a.problem} /></p>{/if}
    </div>
  {/if}

  <div class="body">
    {#if slot.state === "loading"}
      <Skeleton label={`Loading ${name || "the auto playlist"}`} />
    {:else if slot.state === "error"}
      <p class="error" role="alert"><Said text={slot.message} /></p>
    {:else if a}
      <div class="pinned">
        <StickyGlass />
      <div class="actions">
        {#if player && songs.length > 0}
          <button class="play" title="Play" aria-label={`Play ${name}`} disabled={!shown.length} onclick={() => playFrom(shown[0]?.id ?? null, false)}>
            <Icon name="play" filled />
          </button>
          <button class="round" title="Shuffle" aria-label={`Shuffle ${name}`} disabled={!shown.length} onclick={() => playFrom(null, true)}>
            <Icon name="shuffle" />
          </button>
        {/if}
        {#if library.downloadsOn}<DownloadAll count={missing.length} onKeep={downloadMissing} />{/if}
        <button class="round" title="More" aria-label={`More for ${name}`} onclick={headerMenu}>
          <Icon name="more" />
        </button>
        {#if songs.length}
          <span class="find">
            <ListSearch bind:value={findText} label={`Search in ${name}`} />
            <ListTools
              kind="playlist"
              {sort}
              onSort={setSort}
              ownLabel="Rule order"
              have={colsHave}
              {hidden}
              noRoom={columnChoices("playlist", colsHave).filter((c) => !hidden.includes(c) && !col(c) && !(c === "artist" && fit.artistUnder))}
          onColumn={(c, on) => view.setColumn("playlist", c, on)}
            />
          </span>
        {/if}
      </div>
      {#if songs.length}
        <div class="row head-row" style:grid-template-columns={cols}>
          <span class="num"><SortLabel {sort} key="own" onSort={setSort}>#</SortLabel></span>
          <span></span>
          <span class="pair">
            <SortLabel {sort} key="title" onSort={setSort}>Title</SortLabel>
            <span class="sep" aria-hidden="true">·</span>
            <SortLabel {sort} key="artist" onSort={setSort}>Artist</SortLabel>
          </span>
          {#if col("album")}<ColumnHead {view} {sort} onSort={setSort} kind="playlist" id="album">Album</ColumnHead>{/if}
          {#if col("year")}<ColumnHead {view} {sort} onSort={setSort} kind="playlist" id="year">Released</ColumnHead>{/if}
          {#if col("added")}<ColumnHead {view} {sort} onSort={setSort} kind="playlist" id="added">Added</ColumnHead>{/if}
          {#if col("plays")}<ColumnHead {view} {sort} onSort={setSort} kind="playlist" id="plays" align="right">Plays</ColumnHead>{/if}
          {#if col("rating")}<ColumnHead {view} {sort} onSort={setSort} kind="playlist" id="rating" align="center">Rating</ColumnHead>{/if}
          {#if col("length")}<ColumnHead {view} {sort} onSort={setSort} kind="playlist" id="length" align="right">Length</ColumnHead>{/if}
          {#if col("status")}<ColumnHead {view} {sort} onSort={setSort} kind="playlist" id="status" align="center">Status</ColumnHead>{/if}
          {#if col("source")}<ColumnHead {view} {sort} onSort={setSort} kind="playlist" id="source">Source</ColumnHead>{/if}
          <span style:order={100}></span>
        </div>
      {/if}
      </div>

      {#if unset}
        {#if !editing}
          <div class="unset">
            <Icon name="autoplaylist" />
            <h2>No rules yet</h2>
            <p>Say which songs belong here, and the list fills itself.</p>
            <button class="add-rules" onclick={() => (editing = true)}>Add rules</button>
          </div>
        {/if}
      {:else if songs.length === 0}
        <p class="quiet">
          {#if a?.problem}
            This auto playlist can't be worked out: {a.problem}. Change its rules, or turn that module back on.
          {:else}
            No songs match these rules.
          {/if}
        </p>
      {:else}
        {#if shown.length === 0}
          <p class="quiet nothing">Nothing in this list matches “{findText.trim()}”.</p>
        {/if}
        <ol class="list" aria-label={`${name} songs`} bind:this={list} style={drawn.style}>
          {#each shown.slice(drawn.start, drawn.end) as t, k (t.id)}
            {@const i = drawn.start + k}
            {@const current = player?.isCurrentSong(t) ?? false}
            {@const st = status(t)}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
            <li
              class="row"
              style:grid-template-columns={cols}
              class:current
              class:gone={library.isGone(t)}
              class:selected={selection.has(t.id)}
              aria-current={current ? "true" : undefined}
              draggable="true"
              ondragstart={(ev) => rowDragStart(ev, t.id)}
              ondragend={() => {
                drawn.release();
                endSongDrag();
              }}
              data-row={i}
              onmousedown={(ev) => selection.sweep(ev, i, order)}
              onclick={(ev) => onRowItself(ev) && selection.click(ev, t.id, order)}
              ondblclick={(ev) => onRowItself(ev) && playFrom(t.id)}
              oncontextmenu={(ev) => openMenu(ev, t.id)}
            >
              <span class="num tabular">
                <RowPlay number={i + 1} {current} title={t.title} onPlay={playable(t) ? () => playFrom(t.id) : undefined} />
              </span>
              <Cover trackId={t.id} size="xs" />
              <span class="text">
                <span class="t" title={t.title}><LibraryTitle track={t} {view} /></span>
                {#if library.isGone(t)}
                  <span class="a" title={library.goneNote(t)}>{t.artist ? `${t.artist} · ` : ""}Removed</span>
                {:else}
                  <span class="a" title={t.artist ?? ""}><LibraryArtists track={t} {view} /><FoundBy track={t} text={findText} /></span>
                {/if}
              </span>
              {#if col("album")}<span style:order={view.rank("playlist", "album")} class="dim" title={t.album ?? ""}><LibraryAlbum track={t} {view} /></span>{/if}
              {#if col("year")}<span style:order={view.rank("playlist", "year")} class="dim tabular">{formatRelease(trackYears.of(t.id))}</span>{/if}
              {#if col("added")}<span style:order={view.rank("playlist", "added")} class="dim tabular">{formatDate(t.added_at)}</span>{/if}
              {#if col("plays")}<span style:order={view.rank("playlist", "plays")} class="dim tabular right">{player?.plays[t.id] || ""}</span>{/if}
              {#if col("rating") && ratings}
                <span style:order={view.rank("playlist", "rating")} class="rate">
                  <RatingBox value={ratings.rating(t.id)} label={t.title} onSave={(v) => void ratings.set([t.id], v)} />
                </span>
              {/if}
              {#if col("length")}<span style:order={view.rank("playlist", "length")} class="dim tabular right">{t.duration != null ? formatTime(t.duration) : ""}</span>{/if}
              {#if col("status")}
                <span style:order={view.rank("playlist", "status")} class="status">
                  <SongStatus
                    status={st}
                    site={siteOf(t.source)}
                    format={t.format}
                    title={t.title}
                    onDownload={library.downloadsOn && t.source_url ? () => library.download(t.source_url!, t.title, t.cover_url) : undefined}
                  />
                </span>
              {/if}
              {#if col("source")}<span style:order={view.rank("playlist", "source")} class="src"><SourceMark site={sourceMark(t.source)} /></span>{/if}
              <button class="icon-button" style:order={100} title="More" aria-label={`More for ${t.title}`} onclick={(ev) => openMenu(ev, t.id)}>
                <Icon name="more" size="sm" />
              </button>
            </li>
          {/each}
        </ol>
        {#if q}<CreditsLeft {view} text={findText} none={!shown.length} />{/if}
      {/if}
    {/if}
  </div>
</div>

<svelte:window onkeydown={(e) => selectionKeys(e, selection, order)} />

{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} title={menu.title} onClose={() => (menu = null)} />
{/if}
{#if confirming && a}
  <ConfirmDialog
    title={`Delete ${a.name}?`}
    note="Only the rules go. Your songs and playlists are not touched."
    confirm="Delete auto playlist"
    onAnswer={answerDelete}
  />
{/if}
{#if removeAsk}
  <RemoveSongsDialog
    count={removeAsk.ids.length}
    withFiles={removeAsk.withFiles}
    onAnswer={(yes, deleteFiles) => {
      const ask = removeAsk;
      removeAsk = null;
      if (!yes || !ask) return;
      selection.clear();
      void library.removeMany(ask.ids, ask.withFiles > 0 && !deleteFiles, deleteFiles);
    }}
  />
{/if}
{#if detailing && a}
  <EditDetails
    item={{ name: a.name }}
    {picture}
    {covers}
    onPicture={(f) => void usePicture(f)}
    onClear={() => void useSongsCover()}
    onSave={(n) => void rename(n)}
    onClose={() => (detailing = false)}
  />
{/if}

<style>
  .backdrop {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    filter: blur(var(--page-blur));
    transform: scale(1.3);
    opacity: 0.45;
    mask-image: var(--page-mask);
  }
  /* The play button, search and column heads stay put while the songs
     scroll under them, as on a playlist page. */
  .pinned {
    position: sticky;
    top: 0;
    z-index: 2;
    background: var(--color-sticky);
  }
  .screen {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    /* The scrollbar's room is always kept, so a search that shortens the
       list doesn't make everything jump sideways. */
    scrollbar-gutter: stable;
    overflow-x: hidden;
  }
  .head {
    container-type: inline-size;
    position: relative;
    display: flex;
    align-items: flex-end;
    gap: var(--space-6);
    padding: var(--space-7) var(--space-6) var(--space-6);
    overflow: hidden;
  }
  .fade {
    position: absolute;
    inset: 0;
    background: var(--page-fade);
    mask-image: var(--page-mask);
  }
  .unset {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-7) var(--space-4);
    text-align: center;
    color: var(--color-text-secondary);
  }
  .unset h2 {
    margin: 0;
    font-size: var(--font-size-lg);
    color: var(--color-text);
  }
  .unset p {
    margin: 0 0 var(--space-2);
  }
  .add-rules {
    height: var(--button-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
    font-weight: var(--font-weight-bold);
  }
  .add-rules:hover {
    background: var(--color-primary-bg-hover);
  }
  .rules-area {
    padding: var(--space-4) var(--space-6) 0;
  }
  .strip {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    width: 100%;
    padding: var(--space-3) var(--space-4);
    border: none;
    border-radius: var(--radius-md);
    background: var(--color-surface-raised);
    color: var(--color-text);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .strip:hover {
    background: var(--color-surface-hover);
  }
  .words {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  .sentence em {
    font-style: normal;
    color: var(--color-text-secondary);
  }
  .order {
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  .edit {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .problem {
    margin: var(--space-2) 0 0;
    color: var(--color-danger);
  }
  .info {
    position: relative;
    min-width: 0;
    flex: 1;
  }
  .kind {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    color: var(--color-text-secondary);
  }
  h1 {
    overflow-wrap: anywhere;
    margin: var(--space-2) 0 var(--space-4);
    font-size: min(calc(var(--font-size-xxl) * 2), 9cqi);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
    overflow: hidden;
    text-overflow: ellipsis;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    text-shadow: var(--text-shadow-on-art);
  }
  .name {
    /* A button is one block to the heading's clamp, so it clamps its own lines. */
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .meta {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin: 0;
    color: var(--color-text-secondary);
  }
  .body {
    padding: 0 var(--space-6) var(--space-8);
  }
  .actions {
    display: flex;
    align-items: center;
    gap: var(--space-5);
    padding: var(--space-4) 0;
  }
  .play {
    width: var(--page-play);
    height: var(--page-play);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .play:hover {
    background: var(--color-primary-bg-hover);
  }
  .round {
    width: var(--control-main);
    height: var(--control-main);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-secondary);
  }
  .round:hover {
    color: var(--color-text);
    background: var(--color-surface-hover);
  }
  .quiet {
    color: var(--color-text-secondary);
  }
  .error {
    color: var(--color-danger);
  }
  /* Rows out of sight aren't laid out or painted, so long lists stay quick. */
  .list > .row {
    content-visibility: auto;
    contain-intrinsic-size: auto var(--row-height);
  }
  .list {
    position: relative;
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .row {
    display: grid;
    grid-template-columns: var(--space-7) var(--art-xs) minmax(0, 3fr) minmax(0, 2fr) calc(var(--space-8) + var(--icon-sm)) var(--status-icons-width) var(--control-size);
    align-items: center;
    gap: var(--space-4);
    height: var(--row-height);
    padding: 0 var(--space-4);
    border-radius: var(--radius-md);
  }
  .rate {
    display: flex;
    justify-content: center;
  }
  .list .row:hover {
    background: var(--color-surface-hover);
  }
  .list .row.selected {
    background: var(--color-surface-active);
  }
  .head-row {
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
  .num {
    text-align: right;
    color: var(--color-text-tertiary);
  }
  .num :global(svg) {
    vertical-align: middle;
  }
  .row.gone > :not(.icon-button) {
    opacity: var(--gone-opacity);
  }
  .row.current .t,
  .row.current .num {
    color: var(--accent, var(--color-accent-fallback));
  }
  .text {
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .t,
  .a {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .t {
    font-weight: var(--font-weight-medium);
  }
  .a,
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
    /* Centered, so it doesn't sit against a right-aligned column before it. */
    justify-content: center;
  }
  .pair {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .sep {
    color: var(--color-border-strong);
  }
  .find {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
  }
  .nothing {
    margin: var(--space-5) var(--space-4);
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
</style>
