<script lang="ts">
  import { menuAt } from "../lib/menuat";
  import Said from "../components/Said.svelte";
  import { keep, kept } from "../lib/keep";
  import { windowed } from "../lib/windowed.svelte";
  import { formatRelease } from "../lib/dates";
  import ColumnHead from "../components/ColumnHead.svelte";
  import SortLabel from "../components/SortLabel.svelte";
  import { hasFile, trackArt } from "../lib/track";
  import Skeleton from "../components/Skeleton.svelte";
  // A folder of playlists: its name (rename in place), how much it holds,
  // Play and Shuffle, and the songs of all its playlists as one big list
  // (the playlists themselves are in the library panel).
  // A song in two of them shows once. Deleting the folder keeps its playlists.
  // Rows can be picked with Ctrl and Shift and dragged onto playlists
  // .
  import { tick, untrack } from "svelte";
  import { ApiError, get } from "../lib/api";
  import { formatTime, usePlayer } from "../lib/player.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { useRatings } from "../lib/ratings.svelte";
  import { usePrivacy } from "../lib/privacy.svelte";
  import { useBattles } from "../lib/battle.svelte";
  import { useLater } from "../lib/later.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import { totalLength } from "../lib/pages";
  import { resultStatus, siteOf, sourceMark } from "../lib/search";
  import { songFits } from "../lib/libraryfind";
  import { useSongCredits } from "../lib/songcredits.svelte";
  import { query, sortBy, sourceName, type Sort } from "../lib/find";
  import type { FolderView, PlaylistRef, Track } from "../lib/types";
  import type { View } from "../lib/view.svelte";
  import CreditsLeft from "../components/CreditsLeft.svelte";
  import FoundBy from "../components/FoundBy.svelte";
  import LibraryArtists from "../components/LibraryArtists.svelte";
  import LibraryAlbum from "../components/LibraryAlbum.svelte";
  import LibraryTitle from "../components/LibraryTitle.svelte";
  import Cover from "../components/Cover.svelte";
  import FolderCover from "../components/FolderCover.svelte";
  import Icon from "../components/Icon.svelte";
  import RowPlay from "../components/RowPlay.svelte";
  import RowMenu, { divider, type MenuEntry, type MenuItem } from "../components/RowMenu.svelte";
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
  import { exportMurmur, unavailableNote } from "../lib/murmurplaylist";
  import { baseName } from "../lib/m3u";

  let { view, fallback }: { view: View; fallback: () => void } = $props();
  const player = usePlayer();
  const library = useLibrary();
  // Each song's year, for the Year column.
  $effect(() => trackYears.want(library.version));
  // Null when the ratings module is off: no rating column or menu items then.
  const ratings = useRatings();
  // Null when neither Last.fm nor ListenBrainz is on: no \"Don't scrobble\" then.
  const privacy = usePrivacy();
  // Null when the battle module is off: no "Battle" in the song menu.
  const battles = useBattles();
  // Null when the listen-later module is off: no "Save for later" then.
  const later = useLater();
  // Null when the artists module is off: no Go to artist/album for library songs then.
  const artistPages = useArtists();
  // This screen exists only with the playlists module on.
  const playlists = usePlaylists()!;

  type Slot =
    | { state: "loading" }
    | { state: "done"; data: FolderView; tracks: Track[] }
    | { state: "error"; message: string };
  let slot = $state<Slot>({ state: "loading" });
  let menu = $state<{ x: number; y: number; items: MenuEntry[]; title?: string | null } | null>(null);
  let confirming = $state(false);
  /** Songs asked to be removed from the whole library, awaiting the answer. */
  let removeAsk = $state<{ ids: number[]; withFiles: number } | null>(null);
  let renaming = $state(false);
  let nameInput: HTMLInputElement | undefined = $state();
  let draft = $state("");

  const id = $derived(view.folder?.id ?? null);

  async function load(want: number, quiet: boolean) {
    if (!quiet) {
      const had = kept<{ data: FolderView; tracks: Track[] }>(`folder:${want}`);
      slot = had ? { state: "done", ...had } : { state: "loading" };
      quiet = had != null;
    }
    try {
      const [data, tracks] = await Promise.all([
        get<FolderView>(`/api/playlists/folders/${want}`),
        playlists.folderTracks(want),
      ]);
      if (want !== id) return;
      slot = { state: "done", data, tracks };
      keep(`folder:${want}`, { data, tracks });
      if (view.folder?.name !== data.name) view.renameFolder(data.id, data.name);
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

  // A new folder opens with its name ready to type.
  $effect(() => {
    if (id != null && playlists.namingFolder === id && slot.state === "done") {
      playlists.namingFolder = null;
      startRename();
    }
  });

  // Reload quietly when playlists move in or out, or their songs change.
  let seen = `${library.version}:${playlists.version}`;
  $effect(() => {
    const v = `${library.version}:${playlists.version}`;
    if (v === seen) return;
    seen = v;
    if (id != null && slot.state === "done") load(id, true);
  });

  const f = $derived(slot.state === "done" ? slot.data : null);
  const name = $derived(f?.name ?? view.folder?.name ?? "");
  const lists = $derived(f?.playlists ?? []);
  const songs = $derived(slot.state === "done" ? slot.tracks : []);
  const length = $derived(f ? totalLength([{ duration: f.duration }]) : null);
  const subfolders = $derived(f?.folders ?? []);
  /** Everything inside it, at any depth, one cover per playlist. */
  const covers = $derived(playlists.folderCovers(id ?? -1));
  // A removed song is passed over, unless it's the very one asked for: its
  // source may be back since it was last looked at.
  const playable = (t: Track) => (hasFile(t) || t.source_url != null) && !library.isGone(t);

  // Search and sort. Sorting the folder plays it in that order.
  let findText = $state("");
  const sortKey = $derived(`folder:${id}`);
  const sort = $derived(id != null ? view.sortOf(sortKey) : null);
  // Null when the song credits module is off: no search by producer then.
  const songCredits = useSongCredits();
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
  /** Plays and Rating are columns only when their modules are on. */
  // In a narrow main panel the Plays and Added columns step aside, so titles
  // keep their room (they're still sortable from a wide window).
  let listWidth = $state(0);
  const narrow = $derived(listWidth > 0 && listWidth < NARROW_LIST);
  const have = $derived({ plays: player != null, ratings: ratings != null });
  const hidden = $derived(view.hiddenOf("folder"));
  const wanted = (c: ColumnId) => showing(c, "folder", hidden, have, narrow);
  const fit = $derived(
    fitColumns(listWidth, columnChoices("folder", have).filter(wanted), view.widthsOf("folder"), sortedColumn(sort)),
  );
  const col = (c: ColumnId) => wanted(c) && !fit.dropped.has(c);
  const cols = $derived(
    gridColumns(
      "var(--space-7) var(--art-xs) minmax(var(--title-min), 3fr)",
      {
        album: "minmax(0, 2fr)",
        plays: "var(--plays-width)",
        rating: "var(--rating-width)",
        length: "calc(var(--space-8) + var(--icon-sm))",
        status: "var(--status-icons-width)",
        source: "var(--space-8)",
        year: "calc(var(--space-8) * 2)",
      },
      view.orderOf("folder").filter((c) => columnChoices("folder", have).includes(c)),
      col,
      "var(--control-size)",
      view.widthsOf("folder"),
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
      .map((id) => songs.find((t) => t.id === id))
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
      if (hasFile(t) || !t.source_url || library.isGone(t)) return false;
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

  /** Plays what's shown (a search narrows it) from that song on, each song
   * once. Play and Shuffle also set shuffle; a double-click leaves it. */
  function playFrom(trackId: number | null, shuffle?: boolean) {
    if (!player) return;
    const list = shown.filter((t) => playable(t) || (t.id === trackId && t.source_url != null));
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

  /** The playlists inside this folder, at any depth, that hold any of these songs. */
  async function holding(trackIds: number[]): Promise<PlaylistRef[]> {
    if (id == null) return [];
    const found = new Set<number>();
    // In parts: the songs go in the address.
    for (let i = 0; i < trackIds.length; i += 500) {
      const m = await playlists.membership(trackIds.slice(i, i + 500));
      for (const held of Object.values(m)) for (const r of held) found.add(r.id);
    }
    return playlists.playlistsInside(id).filter((p) => found.has(p.id));
  }

  function removeFrom(from: PlaylistRef[], trackIds: number[]) {
    selection.clear();
    void playlists.removeSongs(from, trackIds);
  }

  /** The Delete key: the picked songs leave every playlist in this folder. */
  async function removePicked(trackIds: number[]) {
    try {
      removeFrom(await holding(trackIds), trackIds);
    } catch (e) {
      library.say(e);
    }
  }

  async function openMenu(e: MouseEvent, trackId: number) {
    e.preventDefault();
    const ts = picked(trackId);
    if (!ts.length) return;
    const one = ts.length === 1 ? ts[0] : null;
    const at = { x: e.clientX, y: e.clientY };
    // The folder's playlists that hold the picked songs: to take them out,
    // and, for one song, to jump to its row.
    const ids = ts.map((t) => t.id);
    let holds: PlaylistRef[] = [];
    try {
      holds = await holding(ids);
    } catch {
      /* no jump or removing this time; the rest of the menu still opens */
    }
    const named = (run: (r: PlaylistRef) => void): MenuItem[] =>
      holds.map((r) => ({ label: r.name, icon: "playlist" as const, run: () => run(r) }));
    let showIn: MenuItem | null = null;
    if (one) {
      const show = (r: PlaylistRef) => {
        view.focusTrack = one.id;
        view.openPlaylist({ id: r.id, name: r.name });
      };
      if (holds.length === 1) showIn = { label: `Show in ${holds[0].name}`, run: () => show(holds[0]) };
      else if (holds.length > 1) showIn = { label: "Show in playlist", items: named(show) };
    }
    const end: MenuItem[] = [];
    if (holds.length === 1) end.push({ label: `Remove from ${holds[0].name}`, icon: "playlist-remove", run: () => removeFrom(holds, ids) });
    else if (holds.length > 1 && one)
      end.push({
        label: "Remove from playlist",
        icon: "playlist-remove",
        items: [...named((r) => removeFrom([r], ids)), divider, { label: "Remove from all of them", icon: "playlist-remove" as const, run: () => removeFrom(holds, ids) }],
      });
    else if (holds.length > 1) end.push({ label: "Remove from these playlists", icon: "playlist-remove", run: () => removeFrom(holds, ids) });
    end.push({
      label: "Remove from library",
      run: () => {
        removeAsk = { ids, withFiles: ts.filter(hasFile).length };
      },
    });
    const items = songMenu(
      ts.map((t) => trackSong(t, library)),
      {
        player,
        library,
        ratings,
        privacy,
        battles,
        listName: f?.name ?? null,
        playlists,
        later,
        play: one ? () => playFrom(one.id) : () => player?.playTracks(ts.filter(playable).map((t) => t.id)),
        ...libraryGo(one, view, artistPages),
        showIn,
        end,
      },
    );
    menu = { ...at, items, title: selectionTitle(ts.length) };
  }

  async function startRename() {
    if (!f) return;
    draft = f.name;
    renaming = true;
    await tick();
    nameInput?.focus();
    nameInput?.select();
  }

  async function finishRename(save: boolean) {
    if (!renaming) return;
    renaming = false;
    const next = draft.trim();
    if (!save || !f || !next || next === f.name) return;
    const r = await playlists.renameFolder(f.id, next);
    if (r) view.renameFolder(r.id, r.name);
  }

  async function answerDelete(yes: boolean) {
    confirming = false;
    if (!yes || !f) return;
    if (await playlists.removeFolder(f.id)) fallback();
  }

  /** A file Murmur didn't make is in the way of an export. */
  let replaceAsk: { path: string; resolve: (yes: boolean) => void } | null = $state(null);

  /** The folder and everything in it as a Murmur playlist file. */
  async function doExportMurmur() {
    if (!f) return;
    try {
      const path = await exportMurmur(
        { kind: "folder", id: f.id, name: f.name },
        (path) => new Promise<boolean>((resolve) => (replaceAsk = { path, resolve })),
      );
      if (path) library.notice = `Saved ${baseName(path)}.`;
    } catch (e) {
      library.say(e);
    }
  }

  /** Makes a playlist inside this folder and opens it, its name ready to type. */
  async function newPlaylistInside(folder: number) {
    const made = await playlists.create(undefined, folder);
    if (!made) return;
    playlists.naming = made.id;
    view.setFolderOpen(folder, true);
    view.openPlaylist({ id: made.id, name: made.name });
  }

  /** Makes a folder inside this one and opens it, its name ready to type. */
  async function newInside(parent: number) {
    const made = await playlists.createFolder(undefined, parent);
    if (!made) return;
    playlists.namingFolder = made.id;
    view.setFolderOpen(parent, true);
    view.openFolder({ id: made.id, name: made.name });
  }

  function headerMenu(e: MouseEvent) {
    menu = {
      ...menuAt(e),
      items: [
        { label: "Rename", run: startRename },
        ...(f
          ? [
              { label: "New playlist", run: () => void newPlaylistInside(f.id) },
              { label: "New folder", run: () => void newInside(f.id) },
              playlists.moveFolderMenu(f),
            ]
          : []),
        ...(battles && f ? [{ label: "Battle", run: () => void battles.askList(playlists, { folder: f.id, name: f.name }) }] : []),
        ...(f ? [{ label: "Export as Murmur playlist…", icon: "export" as const, run: doExportMurmur }] : []),
        divider,
        { label: "Delete folder", run: () => (confirming = true) },
      ],
    };
  }
</script>

<div class="screen" data-scroll bind:clientWidth={listWidth}>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <header class="head" oncontextmenu={headerMenu}>
    {#if covers[0]}
      <img
        class="backdrop"
        src={covers[0].src ?? trackArt({ id: covers[0].track_id })}
        alt=""
        draggable="false"
        onerror={(e) => ((e.currentTarget as HTMLImageElement).hidden = true)}
      />
    {/if}
    <div class="fade cover-shade"></div>
    <div class="cover"><FolderCover {covers} size="fill" /></div>
    <div class="info on-art">
      <span class="kind">Folder</span>
      {#if renaming}
        <input
          class="name-input"
          bind:this={nameInput}
          bind:value={draft}
          maxlength="200"
          aria-label="Folder name"
          onkeydown={(e) => {
            if (e.key === "Enter") finishRename(true);
            if (e.key === "Escape") finishRename(false);
          }}
          onblur={() => finishRename(true)}
        />
      {:else}
        <h1 title={name}><button class="name" title="Rename" onclick={startRename}>{name}</button></h1>
      {/if}
      {#if f}
        <p class="meta tabular">
          <span>{lists.length} {lists.length === 1 ? "playlist" : "playlists"}</span>
          {#if subfolders.length}<span>· {subfolders.length} {subfolders.length === 1 ? "folder" : "folders"}</span>{/if}
          <span>· {f.track_count.toLocaleString()} {f.track_count === 1 ? "song" : "songs"}</span>
          {#if length}<span>· {length}</span>{/if}
        </p>
      {/if}
    </div>
  </header>

  <div class="body">
    {#if slot.state === "loading"}
      <Skeleton label={`Loading ${name || "the folder"}`} />
    {:else if slot.state === "error"}
      <p class="error" role="alert"><Said text={slot.message} /></p>
    {:else if f}
      <div class="actions">
        {#if player && f.track_count > 0}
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
              kind="folder"
              {sort}
              onSort={setSort}
              ownLabel="Folder order"
              {have}
              {hidden}
              noRoom={columnChoices("folder", have).filter((c) => !hidden.includes(c) && !col(c) && !(c === "artist" && fit.artistUnder))}
          onColumn={(c, on) => view.setColumn("folder", c, on)}
            />
          </span>
        {/if}
      </div>
      {#if songs.length === 0}
        <p class="quiet">
          {#if lists.length === 0 && subfolders.length === 0}
            This folder is empty. Use ⋯ to make a playlist in it, or drag playlists or folders onto it in your library.
          {:else}
            Nothing in this folder has songs yet.
          {/if}
        </p>
      {:else}
        <div class="row head-row" style:grid-template-columns={cols}>
          <span class="num"><SortLabel {sort} key="own" onSort={setSort}>#</SortLabel></span>
          <span></span>
          <span class="pair">
            <SortLabel {sort} key="title" onSort={setSort}>Title</SortLabel>
            <span class="sep" aria-hidden="true">·</span>
            <SortLabel {sort} key="artist" onSort={setSort}>Artist</SortLabel>
          </span>
          {#if col("album")}<ColumnHead {view} {sort} onSort={setSort} kind="folder" id="album">Album</ColumnHead>{/if}
          {#if col("year")}<ColumnHead {view} {sort} onSort={setSort} kind="folder" id="year">Released</ColumnHead>{/if}
          {#if col("plays")}<ColumnHead {view} {sort} onSort={setSort} kind="folder" id="plays" align="right">Plays</ColumnHead>{/if}
          {#if col("rating")}<ColumnHead {view} {sort} onSort={setSort} kind="folder" id="rating" align="center">Rating</ColumnHead>{/if}
          {#if col("length")}<ColumnHead {view} {sort} onSort={setSort} kind="folder" id="length" align="right">Length</ColumnHead>{/if}
          {#if col("status")}<ColumnHead {view} {sort} onSort={setSort} kind="folder" id="status" align="center">Status</ColumnHead>{/if}
          {#if col("source")}<ColumnHead {view} {sort} onSort={setSort} kind="folder" id="source">Source</ColumnHead>{/if}
          <span style:order={100}></span>
        </div>
        {#if shown.length === 0}
          <p class="quiet nothing">Nothing in this folder matches “{findText.trim()}”.</p>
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
              class:unavailable={t.source === "unavailable"}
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
                {#if t.source === "unavailable"}
                  {@const note = unavailableNote(playlists.unavailable[t.id])}
                  <span class="a gone" title={note}>{t.artist ? `${t.artist} · ` : ""}{note}</span>
                {:else if library.isGone(t)}
                  <span class="a" title={library.goneNote(t)}>{t.artist ? `${t.artist} · ` : ""}Removed</span>
                {:else}
                  <span class="a" title={t.artist ?? ""}><LibraryArtists track={t} {view} /><FoundBy track={t} text={findText} /></span>
                {/if}
              </span>
              {#if col("album")}<span style:order={view.rank("folder", "album")} class="dim" title={t.album ?? ""}><LibraryAlbum track={t} {view} /></span>{/if}
              {#if col("year")}<span style:order={view.rank("folder", "year")} class="dim tabular">{formatRelease(trackYears.of(t.id))}</span>{/if}
              {#if col("plays")}<span style:order={view.rank("folder", "plays")} class="dim tabular right">{player?.plays[t.id] || ""}</span>{/if}
              {#if col("rating") && ratings}
                <span style:order={view.rank("folder", "rating")} class="rate">
                  <RatingBox value={ratings.rating(t.id)} label={t.title} onSave={(v) => void ratings.set([t.id], v)} />
                </span>
              {/if}
              {#if col("length")}<span style:order={view.rank("folder", "length")} class="dim tabular right">{t.duration != null ? formatTime(t.duration) : ""}</span>{/if}
              {#if col("status")}
                <span style:order={view.rank("folder", "status")} class="status">
                  <SongStatus
                    status={st}
                    site={siteOf(t.source)}
                    format={t.format}
                    title={t.title}
                    onDownload={library.downloadsOn && t.source_url ? () => library.download(t.source_url!, t.title, t.cover_url) : undefined}
                  />
                </span>
              {/if}
              {#if col("source")}<span style:order={view.rank("folder", "source")} class="src"><SourceMark site={sourceMark(t.source)} /></span>{/if}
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

<svelte:window onkeydown={(e) => selectionKeys(e, selection, order, false, (ids) => void removePicked(ids))} />

{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} title={menu.title} onClose={() => (menu = null)} />
{/if}
{#if confirming && f}
  <ConfirmDialog
    title={`Delete ${f.name}?`}
    note="Only the folder goes. The playlists and folders in it move up one level, with all their songs."
    confirm="Delete folder"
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
{#if replaceAsk}
  <ConfirmDialog
    title={`Replace ${baseName(replaceAsk.path)}?`}
    note="Murmur didn't make this file. Murmur keeps a copy of it in its backups for 30 days."
    confirm="Replace"
    onAnswer={(yes) => {
      replaceAsk?.resolve(yes);
      replaceAsk = null;
    }}
  />
{/if}

<style>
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
  .fade {
    position: absolute;
    inset: 0;
    background: var(--page-fade);
    mask-image: var(--page-mask);
  }
  .cover {
    position: relative;
    flex: none;
    width: var(--release-cover);
  }
  .info {
    position: relative;
    min-width: 0;
    flex: 1;
  }
  .kind {
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    color: var(--color-text-secondary);
  }
  h1 {
    overflow-wrap: anywhere;
    margin: var(--space-2) 0 var(--space-4);
    font-size: min(calc(var(--font-size-xxl) * 1.5), 9cqi);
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
    cursor: text;
  }
  .name-input {
    width: 100%;
    margin: var(--space-2) 0 var(--space-4);
    padding: 0 var(--space-2);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-surface-raised);
    color: var(--color-text);
    font: inherit;
    font-size: calc(var(--font-size-xxl) * 1.5);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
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
    margin: var(--space-5) 0;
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
  /* A song a Murmur playlist file couldn't bring back. */
  .row.unavailable .t {
    color: var(--color-text-secondary);
  }
  .a.gone {
    color: var(--color-warning);
  }
  /* Its source removed it: still in its place, only quieter. */
  .row.gone > :not(.icon-button) {
    opacity: var(--gone-opacity);
  }
</style>
