<script lang="ts">
  import StickyGlass from "../components/StickyGlass.svelte";
  import { useHighlights } from "../lib/highlights.svelte";
  import { menuAt } from "../lib/menuat";
  import Said from "../components/Said.svelte";
  import { keep, kept } from "../lib/keep";
  import { windowed } from "../lib/windowed.svelte";
  import { untrack } from "svelte";
  import { formatRelease } from "../lib/dates";
  import ColumnHead from "../components/ColumnHead.svelte";
  import SortLabel from "../components/SortLabel.svelte";
  import { hasFile, trackArt } from "../lib/track";
  import { RowReorder } from "../lib/reorder.svelte";
  import Skeleton from "../components/Skeleton.svelte";
  // One playlist: a cover from its first songs, the name (rename in place)
  // and description (edit in place), Play / Shuffle and Download missing,
  // with Rename, Move to folder, Export and Delete in its menu, then its songs
  // in order. Drag a row to reorder; the order is saved at once. The songs
  // can be searched and sorted by a column; reordering by drag
  // works only in the playlist's own order with no search. Rows can be
  // picked with Ctrl and Shift; the menu and a drag then act on all of them
  // .
  import { ApiError, get } from "../lib/api";
  import { formatTime, usePlayer } from "../lib/player.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { useRatings } from "../lib/ratings.svelte";
  import { usePrivacy } from "../lib/privacy.svelte";
  import { useBattles } from "../lib/battle.svelte";
  import { useLater } from "../lib/later.svelte";
  import { deleteNote, endedNote, nameOf, useShared, withWhom } from "../lib/shared.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import { baseName, exportMessage, exportPlaylist } from "../lib/m3u";
  import { exportMurmur, unavailableNote } from "../lib/murmurplaylist";
  import { totalLength } from "../lib/pages";
  import { resultStatus, siteOf, sourceMark } from "../lib/search";
  import { songFits } from "../lib/libraryfind";
  import { useSongCredits } from "../lib/songcredits.svelte";
  import { query, sortBy, sourceName, type Sort } from "../lib/find";
  import type { ColumnId } from "../lib/columns";
  import { NARROW_LIST } from "../lib/virtual";
  import { formatDate } from "../lib/dates";
  import type { Playlist, Track } from "../lib/types";
  import type { View } from "../lib/view.svelte";
  import CreditsLeft from "../components/CreditsLeft.svelte";
  import FoundBy from "../components/FoundBy.svelte";
  import LibraryArtists from "../components/LibraryArtists.svelte";
  import LibraryAlbum from "../components/LibraryAlbum.svelte";
  import LibraryTitle from "../components/LibraryTitle.svelte";
  import Cover from "../components/Cover.svelte";
  import { playlistPictureUrl } from "../lib/api";
  import { isPicture } from "../lib/picture";
  import { revealRow } from "../lib/locate";
  import Icon from "../components/Icon.svelte";
  import RowPlay from "../components/RowPlay.svelte";
  import RowMenu, { divider, type MenuEntry } from "../components/RowMenu.svelte";
  import { Selection, onRowItself, selectionKeys, selectionTitle } from "../lib/selection.svelte";
  import { songMenu, trackSong } from "../lib/songmenu";
  import { libraryGo } from "../lib/goto";
  import { useArtists } from "../lib/artists.svelte";
  import { artistPlaces } from "../lib/librarylists.svelte";
  import ConfirmDialog from "../components/ConfirmDialog.svelte";
  import RemoveSongsDialog from "../components/RemoveSongsDialog.svelte";
  import { carriesSongs, dragging, endSongDrag, startSongDrag } from "../lib/drag.svelte";
  import ListSearch from "../components/ListSearch.svelte";
  import ListTools from "../components/ListTools.svelte";
  import { columnChoices, gridColumns, fitColumns, showing, sortedColumn } from "../lib/columns";
  import RatingBox from "../components/RatingBox.svelte";
  import SongStatus from "../components/SongStatus.svelte";
  import SourceMark from "../components/SourceMark.svelte";
  import { trackYears } from "../lib/trackyears.svelte";
  import DownloadAll from "../components/DownloadAll.svelte";
  import EditDetails from "../components/EditDetails.svelte";
  import HeadCover from "../components/HeadCover.svelte";
  import PageHead from "../components/PageHead.svelte";
  import MissingSongs from "../components/MissingSongs.svelte";
  import Recommended from "../components/Recommended.svelte";

  let { view, fallback, searchOn = true }: { view: View; fallback: () => void; searchOn?: boolean } = $props();
  const player = usePlayer();
  const library = useLibrary();
  // Each song's year, for the Year column.
  $effect(() => trackYears.want(library.version));
  // Null when the ratings module is off: no rating column or menu items then.
  const ratings = useRatings();
  // Null when neither Last.fm nor ListenBrainz is on: no \"Don't scrobble\" then.
  const privacy = usePrivacy();
  const highlights = useHighlights();
  // Null when the battle module is off: no "Battle" in the song menu.
  const battles = useBattles();
  // Null when the listen-later module is off: no "Save for later" then.
  const later = useLater();
  // Null when the artists module is off: no Go to artist/album for library songs then.
  const artistPages = useArtists();
  // This screen exists only with the playlists module on.
  const playlists = usePlaylists()!;
  // Null when the shared playlists module is off.
  const shared = useShared();

  type Slot = { state: "loading" } | { state: "done"; data: Playlist } | { state: "error"; message: string };
  let slot = $state<Slot>({ state: "loading" });
  let menu = $state<{ x: number; y: number; items: MenuEntry[]; title?: string | null } | null>(null);
  let confirming = $state(false);
  /** Songs asked to be removed from the whole library, awaiting the answer. */
  let removeAsk = $state<{ ids: number[]; withFiles: number } | null>(null);
  /** Some of the songs being removed have files (which stay). */
  /** The Edit details dialog. */
  let editing = $state(false);

  const id = $derived(view.playlist?.id ?? null);

  // Opened at a song ("Show in playlist", "In playlists"): scroll to it and light it up.
  $effect(() => {
    const want = view.focusTrack;
    if (want == null || slot.state !== "done" || slot.data.id !== id) return;
    view.focusTrack = null;
    const at = untrack(() => shown.findIndex((e) => e.track.id === want));
    void (at < 0 ? Promise.resolve() : drawn.show(at)).then(() => revealRow(document, `[data-track="${want}"]`, 3000));
  });

  async function load(want: number, quiet: boolean) {
    if (!quiet) {
      const had = kept<Playlist>(`playlist:${want}`);
      slot = had ? { state: "done", data: had } : { state: "loading" };
      quiet = had != null;
    }
    try {
      const data = await get<Playlist>(`/api/playlists/${want}`);
      if (want !== id) return;
      slot = { state: "done", data };
      keep(`playlist:${want}`, data);
      if (view.playlist?.name !== data.name) view.renamePlaylist(data.id, data.name);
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

  // A new playlist from the panel opens with its name ready to type.
  $effect(() => {
    if (id != null && playlists.naming === id && slot.state === "done") {
      playlists.naming = null;
      editing = true;
    }
  });

  // Reload quietly when songs are added, removed, moved or downloaded.
  let seen = `${library.version}:${playlists.version}`;
  $effect(() => {
    const v = `${library.version}:${playlists.version}`;
    if (v === seen) return;
    seen = v;
    if (id != null && slot.state === "done") load(id, true);
  });

  /** How it's shared with friends, if it is. */
  const friends = $derived(shared?.of(id) ?? null);
  const ended = $derived(shared?.ended(id) ?? null);
  /** Shared by a friend to listen only: songs can't be added, moved or removed. */
  const locked = $derived(id != null && playlists.locked.has(id));
  /** Only the owner names a shared playlist. */
  const nameNote = $derived.by(() => {
    if (!friends || friends.mine) return null;
    const owner = friends.people.find((x) => x.role == null);
    return `Only ${owner ? nameOf(owner) : "the owner"} can change the name and description. The picture is just yours.`;
  });
  const p = $derived(slot.state === "done" ? slot.data : null);
  /** The covers the header picture draws (lib/covergrid). */
  /** The picture the user chose, if there is one: it replaces the cover from the songs. */
  const picture = $derived(p && p.picture != null ? playlistPictureUrl(p.id, p.picture) : null);

  async function usePicture(file: File | undefined) {
    if (!file || !p) return;
    if (!isPicture(file)) {
      library.notice = "That isn't a picture. Choose a PNG, JPEG, WebP or GIF.";
      return;
    }
    const r = await playlists.setPicture(p.id, file);
    if (r && slot.state === "done") slot.data.picture = r.picture;
  }

  async function useSongsCover() {
    if (!p) return;
    const r = await playlists.clearPicture(p.id);
    if (r && slot.state === "done") slot.data.picture = r.picture;
  }

  const hasFiles = (e: DragEvent) => !!e.dataTransfer && [...e.dataTransfer.types].includes("Files");
  const name = $derived(p?.name ?? view.playlist?.name ?? "");
  const entries = $derived(p?.entries ?? []);
  let findText = $state("");
  const sortKey = $derived(`playlist:${id}`);
  const sort = $derived(id != null ? view.sortOf(sortKey) : null);
  // Null when the song credits module is off: no search by producer then.
  const songCredits = useSongCredits();
  const q = $derived(query(findText));
  /** The playlist in the order shown: its own, or sorted by a column. */
  /** Plays and Rating are columns only when their modules are on. */
  // In a narrow main panel the Plays and Added columns step aside, so titles
  // keep their room (they're still sortable from a wide window).
  let listWidth = $state(0);
  const narrow = $derived(listWidth > 0 && listWidth < NARROW_LIST);
  const have = $derived({ plays: player != null, ratings: ratings != null });
  const hidden = $derived(view.hiddenOf("playlist"));
  const wanted = (c: ColumnId) => showing(c, "playlist", hidden, have, narrow);
  const fit = $derived(
    fitColumns(listWidth, columnChoices("playlist", have).filter(wanted), view.widthsOf("playlist"), sortedColumn(sort)),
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
      view.orderOf("playlist").filter((c) => columnChoices("playlist", have).includes(c)),
      col,
      "var(--control-size)",
      view.widthsOf("playlist"),
      sortedColumn(sort),
    ),
  );
  const placeOf = artistPlaces(artistPages, () => sort?.key === "artist", () => entries);
  const ordered = $derived(
    sortBy(entries, sort, (e) => ({
      ...e.track,
      added: e.added_at,
      plays: player?.plays[e.track.id] ?? 0,
      rating: ratings?.rating(e.track.id),
      released: trackYears.of(e.track.id),
      source: sourceName(e.track.source),
      downloaded: hasFile(e.track),
      place: placeOf(e.track),
    })),
  );
  /** What's shown: the order above, narrowed by the search. */
  const shown = $derived(
    q ? ordered.filter((e) => songFits(q, e.track, songCredits?.names)) : ordered,
  );
  const drawn = windowed(() => shown.length, () => list);
  // "Locate playing song": its row may not be in the page yet.
  // svelte-ignore state_referenced_locally
  let locateSeen = view.locating;
  $effect(() => {
    const n = view.locating;
    if (n === locateSeen || !shown.length) return;
    locateSeen = n;
    untrack(() => {
      const at = shown.findIndex((e) => player?.isCurrentSong(e.track));
      if (at >= 0) void drawn.show(at);
    });
  });
  const order = $derived(shown.map((e) => e.entry_id));
  const selection = new Selection<number>();
  // Songs that left the playlist leave the selection.
  $effect(() => selection.keep(entries.map((e) => e.entry_id)));
  /** Rows move by dragging only in the playlist's own order, unfiltered. */
  const reorderable = $derived(sort == null && q == null && !locked);

  function setSort(s: Sort | null) {
    if (id != null) view.setSort(sortKey, s);
  }
  const length = $derived(totalLength(entries.map((e) => e.track)));
  // A removed song is passed over, unless it's the very one asked for: its
  // source may be back since it was last looked at.
  const playable = (t: Track) => (hasFile(t) || t.source_url != null) && !library.isGone(t);
  const missing = $derived(
    entries.filter((e) => {
      const t = e.track;
      if (hasFile(t) || !t.source_url || library.isGone(t)) return false;
      const d = library.downloads[t.source_url]?.status;
      return d !== "queued" && d !== "downloading" && d !== "done";
    }),
  );

  function status(t: Track) {
    return resultStatus(
      { library: { track_id: t.id, downloaded: hasFile(t) } },
      t.source_url ? library.downloads[t.source_url] : undefined,
    );
  }

  /**
   * Plays what's shown from that entry on (sorted and narrowed by a search,
   * if it is). Play
   * and Shuffle also set shuffle; a double-click leaves it.
   */
  function playHighlights() {
    const ids = ordered.filter((e) => playable(e.track)).map((e) => e.track.id);
    if (ids.length) void player?.playHighlights(ids);
  }

  function playFrom(entryId: number | null, shuffle?: boolean) {
    if (!player) return;
    const list = shown.filter((e) => playable(e.track) || (e.entry_id === entryId && e.track.source_url != null));
    if (!list.length) return;
    if (shuffle !== undefined) player.setShuffle(shuffle);
    const start = shuffle
      ? Math.floor(Math.random() * list.length)
      : Math.max(0, list.findIndex((e) => e.entry_id === entryId));
    player.playTracks(
      list.map((e) => e.track.id),
      start,
      undefined,
      shuffle === undefined && entryId != null,
    );
  }

  async function downloadMissing() {
    for (const e of missing) if (e.track.source_url) await library.download(e.track.source_url, e.track.title, e.track.cover_url);
  }

  async function doExport() {
    if (!p) return;
    try {
      const r = await exportPlaylist(
        { id: p.id, name: p.name },
        (path) => new Promise<boolean>((resolve) => (replaceAsk = { path, resolve })),
      );
      if (r) library.notice = exportMessage(r);
    } catch (e) {
      library.say(e);
    }
  }

  /** Export in Murmur's own format: keeps streaming songs and links. */
  async function doExportMurmur() {
    if (!p) return;
    try {
      const path = await exportMurmur(
        { kind: "playlist", id: p.id, name: p.name },
        (path) => new Promise<boolean>((resolve) => (replaceAsk = { path, resolve })),
      );
      if (path) library.notice = `Saved ${baseName(path)}.`;
    } catch (e) {
      library.say(e);
    }
  }

  async function saveDetails(nextName: string, nextDescription: string) {
    editing = false;
    if (!p) return;
    if (nextName !== p.name) {
      const r = await playlists.rename(p.id, nextName);
      if (r) view.renamePlaylist(r.id, r.name);
    }
    if (nextDescription !== (p.description ?? "")) {
      const r = await playlists.describe(p.id, nextDescription);
      if (r && slot.state === "done") slot.data.description = r.description;
    }
  }

  /** A file Murmur didn't make is in the way of an export. */
  let replaceAsk: { path: string; resolve: (yes: boolean) => void } | null = $state(null);

  function answerReplace(yes: boolean) {
    replaceAsk?.resolve(yes);
    replaceAsk = null;
  }

  async function answerDelete(yes: boolean) {
    confirming = false;
    if (!yes || !p) return;
    if (await playlists.remove(p.id)) fallback();
  }

  function headerMenu(e: MouseEvent) {
    menu = {
      ...menuAt(e),
      items: [
        { label: "Edit details", icon: "edit" as const, run: () => (editing = true) },
        ...(p ? [playlists.folderMenu(p)] : []),
        ...(p && shared ? [{ label: "Share with friends…", run: () => p && (shared.sharing = { id: p.id, name: p.name }) }] : []),
        ...(p && p.track_count > 0
          ? [
              { label: "Export as Murmur playlist…", icon: "export" as const, run: doExportMurmur },
              { label: "Export as M3U…", run: doExport },
            ]
          : []),
        ...(library.findLyrics && entries.length
          ? [{ label: "Find new lyrics", run: () => library.findLyrics?.(entries.map((x) => x.track.id)) }]
          : []),
        ...(highlights && player && p && p.track_count > 0 ? [{ label: "Play only highlights", run: playHighlights }] : []),
        ...(p && privacy ? privacy.playlistItems(p.id) : []),
        ...(battles && p && p.track_count > 1
          ? [{ label: "Battle", run: () => void battles.askList(playlists, { playlist: p.id, name: p.name }) }]
          : []),
        divider,
        { label: "Delete playlist", run: () => (confirming = true) },
      ],
    };
  }

  /**
   * Takes entries out of the playlist (the songs stay in the library), noting
   * where each was so Undo can put it back in the same place.
   */
  function removePicked(ids: number[]) {
    if (!p || locked) return;
    const gone = new Set(ids);
    const restore = entries.flatMap((x, i) =>
      gone.has(x.entry_id) ? [{ track_id: x.track.id, position: i, added_at: x.added_at }] : [],
    );
    selection.clear();
    void playlists.removeEntries(p.id, ids, restore);
  }

  function openMenu(e: MouseEvent, entryId: number) {
    e.preventDefault();
    if (!p) return;
    const ids = selection.target(entryId, order);
    const picked = ids.map((id) => entries.find((x) => x.entry_id === id)).filter((x) => x != null);
    if (!picked.length) return;
    const one = picked.length === 1 ? picked[0] : null;
    const items = songMenu(
      picked.map((x) => trackSong(x.track, library)),
      {
        player,
        library,
        ratings,
        privacy,
        battles,
        listName: p?.name ?? null,
        playlists,
        later,
        ...libraryGo(one?.track ?? null, view, artistPages),
        play: one
          ? () => playFrom(one.entry_id)
          : () => player?.playTracks(picked.filter((x) => playable(x.track)).map((x) => x.track.id)),
        // Only the playlist entries go: the songs stay in the library.
        end: [
          ...(locked ? [] : [{ label: "Remove from this playlist", run: () => removePicked(ids) }]),
          // Songs can leave the library from here too; their files stay
          // unless the user turns on deleting them in the confirm.
          {
            label: "Remove from library",
            run: () => {
              removeAsk = {
                ids: picked.map((x) => x.track.id),
                withFiles: picked.filter((x) => hasFile(x.track)).length,
              };
            },
          },
        ],
      },
    );
    menu = { x: e.clientX, y: e.clientY, items, title: selectionTitle(picked.length) };
  }

  // Dragging a row reorders the playlist; dropped on another playlist in
  // the panel, it's added there. `dragIds` are the entries being moved and
  // `dropSlot` the gap it would drop into (0..length).
  let list: HTMLOListElement | undefined = $state();
  let scroller: HTMLDivElement | undefined = $state();
  const reorder = new RowReorder<number>(() =>
    list && scroller
      ? {
          scroller,
          top: list.getBoundingClientRect().top,
          count: entries.length,
          inset: scroller.querySelector<HTMLElement>(".pinned")?.offsetHeight ?? 0,
        }
      : null,
  );

  function rowDragStart(e: DragEvent, entryId: number) {
    if (!p) return;
    const ids = selection.target(entryId, order);
    const picked = ids.map((id) => entries.find((x) => x.entry_id === id)).filter((x) => x != null);
    if (!picked.length) return;
    // Sorted or searched, rows can still go onto a playlist in the panel,
    // but not move within this one.
    if (reorderable) reorder.start(ids);
    drawn.hold();
    startSongDrag(e, {
      kind: "tracks",
      ids: picked.map((x) => x.track.id),
      label: picked.length === 1 ? picked[0].track.title : `${picked.length} songs`,
      from: { playlist: p.id, entry: entryId },
    });
  }

  /** Songs being dragged that this page can take: anything from elsewhere
   * (the player bar, Now Playing), not this playlist's own rows, which only
   * reorder. While one is, the page dims, and the list lights up when the
   * song is over it, like a playlist in the library panel. */
  const holding = $derived.by(() => {
    const d = dragging.current;
    return p != null && !locked && d != null && !(d.kind === "tracks" && d.from?.playlist === p.id);
  });
  let adding = $state(false);
  /** The highlight is one rounded box behind the play row and the list. It is
   * drawn over the window, so that it ends in rounded corners inside the
   * screen even when the list runs on past it. */
  let box = $state("");
  function frame() {
    const pinned = scroller?.querySelector(".pinned");
    const rows = scroller?.querySelector(".list, .empty-list");
    if (!scroller || !pinned || !rows) return;
    const screen = scroller.getBoundingClientRect();
    const top = pinned.getBoundingClientRect();
    const end = rows.getBoundingClientRect();
    box = `--left:${top.left}px;--width:${top.width}px;--pinned-top:${top.top}px;--screen-top:${screen.top}px;--list-bottom:${end.bottom}px;--screen-bottom:${screen.bottom}px`;
  }
  /** The list takes a drop (or, with no songs, the space it would be), and so
   * do the play row and column heads above it, which add to the end. */
  function takes(e: DragEvent): boolean {
    return holding && carriesSongs(e) && !!(e.target as Element | null)?.closest?.(".pinned, .list, .empty-list");
  }
  function pageDragOver(e: DragEvent) {
    reorder.edge(e);
    adding = takes(e);
    if (!adding) {
      if (!reorder.active) reorder.end();
      return;
    }
    // In the playlist's own order the song goes where it's dropped. Sorted or
    // searched, a place among the rows means nothing: it goes at the end.
    // Over the play row it's the end too, and the page mustn't scroll away
    // from under the pointer.
    if (reorderable && !(e.target as Element | null)?.closest?.(".pinned")) reorder.hover(e);
    else if (!reorder.active) reorder.end();
    frame();
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "copy";
  }
  function pageDragLeave(e: DragEvent) {
    if (e.relatedTarget instanceof Node && scroller?.contains(e.relatedTarget)) return;
    stopAdding();
  }
  function stopAdding() {
    adding = false;
    if (!reorder.active) reorder.end();
  }
  // A drag given up elsewhere leaves no line behind.
  $effect(() => {
    if (dragging.current == null) untrack(stopAdding);
  });
  function pageDrop(e: DragEvent) {
    const what = dragging.current;
    const take = takes(e);
    const at = reorderable ? reorder.slot : null;
    stopAdding();
    if (!take || !p || !what) return;
    e.preventDefault();
    endSongDrag();
    void playlists.dropOn(p, what, at ?? undefined);
  }

  function dragEnd() {
    drawn.release();
    reorder.end();
    endSongDrag();
  }

  // Only this playlist's own rows reorder here.
  function listDragOver(e: DragEvent) {
    reorder.over(e);
  }

  function listDrop(e: DragEvent) {
    const got = reorder.drop(e);
    // Songs from elsewhere go on to the page's own drop, which adds them.
    if (!got) return;
    endSongDrag();
    const moving = got.ids;
    const s = got.slot;
    /** The order before, to put back on undo. */
    const orderBefore = entries.map((x) => x.entry_id);
    if (!p) return;
    if (moving.length > 1) {
      // Several together: they land in the gap in their own order.
      const set = new Set(moving);
      const before = entries.slice(0, s).filter((x) => !set.has(x.entry_id)).length;
      const rest = entries.filter((x) => !set.has(x.entry_id));
      rest.splice(before, 0, ...entries.filter((x) => set.has(x.entry_id)));
      if (rest.every((x, i) => x.entry_id === entries[i].entry_id)) return;
      if (slot.state === "done") slot.data.entries = rest;
      playlists.moveEntries(p.id, moving, s, orderBefore);
      return;
    }
    const entryId = moving[0];
    const from = entries.findIndex((x) => x.entry_id === entryId);
    if (from < 0) return;
    const to = s > from ? s - 1 : s;
    if (to === from) return;
    // Show the new order at once; the backend's answer follows.
    const moved = [...entries];
    const [m] = moved.splice(from, 1);
    moved.splice(to, 0, m);
    if (slot.state === "done") slot.data.entries = moved;
    playlists.move(p.id, entryId, to, orderBefore);
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="screen" data-scroll
  class:holding
  class:adding={adding && holding}
  bind:this={scroller}
  bind:clientWidth={listWidth}
  ondragover={pageDragOver}
  ondragleave={pageDragLeave}
  ondrop={pageDrop}
  onscroll={() => adding && frame()}
>
  <PageHead onMenu={headerMenu} backdrop={picture ?? (p?.covers[0] ? trackArt({ id: p.covers[0].track_id }) : null)}>
    {#snippet cover()}
      <HeadCover {picture} covers={p?.covers ?? []} onOpen={() => (editing = true)} onFile={(f) => void usePicture(f)} />
    {/snippet}
    <span class="kind">Playlist</span>
    <h1 title={name}><button class="name" title="Edit details" onclick={() => (editing = true)}>{name}</button></h1>
    {#if p && p.description}
      <button class="desc" title="Edit details" onclick={() => (editing = true)}>{p.description}</button>
    {/if}
    {#if p}
      <p class="meta tabular">
        <span>{p.track_count.toLocaleString()} {p.track_count === 1 ? "song" : "songs"}</span>
        {#if length}<span>· {length}</span>{/if}
        {#if friends && shared}
          <span>·</span>
          <button class="friends" onclick={() => (shared.sharing = { id: p.id, name: p.name })}>
            <Icon name="friends" size="sm" />
            {withWhom(friends) ? `Shared with ${withWhom(friends)}` : "Shared, nobody joined yet"}
          </button>
          {#if locked}<span>· You can only listen</span>{/if}
        {/if}
      </p>
    {/if}
  </PageHead>

  <div class="body">
    {#if slot.state === "loading"}
      <Skeleton label={`Loading ${name || "the playlist"}`} />
    {:else if slot.state === "error"}
      <p class="error" role="alert"><Said text={slot.message} /></p>
    {:else if p}
      {#if ended && shared}
        <p class="ended" role="status">
          <span>{endedNote(ended)}</span>
          <button onclick={() => void shared.forget(ended).catch((e) => library.say(e))}>OK</button>
        </p>
      {/if}
      {#if !locked}<MissingSongs playlist={p} {searchOn} />{/if}
      <div class="pinned">
        <StickyGlass />
      <div class="actions">
        {#if player && entries.length}
          <button class="page-play" title="Play" aria-label={`Play ${name}`} disabled={!shown.length} onclick={() => playFrom(ordered[0]?.entry_id ?? null, false)}>
            <Icon name="play" filled />
          </button>
          <button class="page-round" title="Shuffle" aria-label={`Shuffle ${name}`} disabled={!shown.length} onclick={() => playFrom(null, true)}>
            <Icon name="shuffle" />
          </button>
        {/if}
        {#if library.downloadsOn}<DownloadAll count={missing.length} onKeep={downloadMissing} />{/if}
        <button class="page-round" title="More" aria-label={`More for ${name}`} onclick={headerMenu}>
          <Icon name="more" />
        </button>
        {#if entries.length}
          <span class="find">
            <ListSearch bind:value={findText} label={`Search in ${name}`} />
            <ListTools
            kind="playlist"
            {sort}
            onSort={setSort}
            ownLabel="Playlist order"
            {have}
            {hidden}
            noRoom={columnChoices("playlist", have).filter((c) => !hidden.includes(c) && !col(c) && !(c === "artist" && fit.artistUnder))}
          onColumn={(c, on) => view.setColumn("playlist", c, on)}
          />
          </span>
        {/if}
      </div>

      {#if entries.length}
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

      {#if entries.length === 0}
        <p class="quiet empty-list">
          No songs yet. Add songs from search, an artist or album page, or Songs, with “Add to playlist” in a song's menu.
        </p>
      {:else}
        {#if shown.length === 0}
          <p class="quiet nothing">Nothing in this playlist matches “{findText.trim()}”.</p>
        {/if}
        <ol
          class="list"
          aria-label={`${name} songs`}
          bind:this={list}
          style={drawn.style}
          ondragover={listDragOver}
          ondragleave={(ev) => {
            if (!list?.contains(ev.relatedTarget as Node)) reorder.slot = null;
          }}
          ondrop={listDrop}
        >
          {#if reorder.slot != null}
            <li class="drop" aria-hidden="true" style:transform={`translateY(calc(var(--row-height) * ${reorder.slot}${reorder.slot === shown.length ? " - var(--drop-line)" : ""}))`}></li>
          {/if}
          {#each shown.slice(drawn.start, drawn.end) as e, k (e.entry_id)}
            {@const i = drawn.start + k}
            {@const t = e.track}
            {@const current = player?.isCurrentSong(t) ?? false}
            {@const st = status(t)}
            <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
            <li
              class="row"
              data-track={t.id}
              style:grid-template-columns={cols}
              class:current
              class:unavailable={t.source === "unavailable"}
              class:gone={library.isGone(t)}
              class:dragging={reorder.has(e.entry_id)}
              class:selected={selection.has(e.entry_id)}
              aria-current={current ? "true" : undefined}
              draggable="true"
              ondragstart={(ev) => rowDragStart(ev, e.entry_id)}
              ondragend={dragEnd}
              data-row={i}
              onmousedown={(ev) => selection.sweep(ev, i, order)}
              onclick={(ev) => onRowItself(ev) && selection.click(ev, e.entry_id, order)}
              ondblclick={(ev) => onRowItself(ev) && playFrom(e.entry_id)}
              oncontextmenu={(ev) => openMenu(ev, e.entry_id)}
            >
              <span class="num tabular">
                <RowPlay number={i + 1} {current} title={t.title} onPlay={playable(t) ? () => playFrom(e.entry_id) : undefined} />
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
              {#if col("album")}<span style:order={view.rank("playlist", "album")} class="dim" title={t.album ?? ""}><LibraryAlbum track={t} {view} /></span>{/if}
              {#if col("year")}<span style:order={view.rank("playlist", "year")} class="dim tabular">{formatRelease(trackYears.of(t.id))}</span>{/if}
              {#if col("added")}<span style:order={view.rank("playlist", "added")} class="dim tabular">{formatDate(e.added_at)}</span>{/if}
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
              <button class="icon-button" style:order={100} title="More" aria-label={`More for ${t.title}`} onclick={(ev) => openMenu(ev, e.entry_id)}>
                <Icon name="more" size="sm" />
              </button>
            </li>
          {/each}
        </ol>
        {#if q}<CreditsLeft {view} text={findText} none={!shown.length} />{/if}
      {/if}
      <!-- Set only with the discovery module on. -->
      {#if library.startMix && entries.length && !locked && !view.recommendedOff}
        {#key p.id}
          <Recommended playlist={p} trackIds={entries.map((e) => e.track.id)} {view} />
        {/key}
      {/if}
    {/if}
  </div>
  {#if holding}
    <div class="drop-box" class:on={adding} style={box} aria-hidden="true"></div>
  {/if}
  {#if adding && dragging.current && !reorderable && entries.length}
    <p class="at-end" role="status">
      Adds to the end while the list is {sort ? "sorted" : "searched"}
    </p>
  {/if}
</div>

<svelte:window
  onkeydown={(e) =>
    selectionKeys(e, selection, order, false, (ids) => removePicked(ids))}
/>

{#if editing && p}
  <EditDetails
    item={{ name: p.name, description: p.description ?? "" }}
    {picture}
    covers={p.covers}
    onPicture={(f) => void usePicture(f)}
    onClear={() => void useSongsCover()}
    onSave={(n, d) => void saveDetails(n, d)}
    onClose={() => (editing = false)}
    fixed={nameNote}
  />
{/if}
{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} title={menu.title} onClose={() => (menu = null)} />
{/if}
{#if confirming && p}
  <ConfirmDialog
    title={`Delete ${p.name}?`}
    note={`Only the playlist goes. Its songs stay in your library, and no files are deleted.${friends ? ` ${deleteNote(friends)}` : ""}`}
    confirm="Delete playlist"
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
    onAnswer={answerReplace}
  />
{/if}

<style>
  .friends {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    padding: 0;
    border: none;
    background: transparent;
    color: inherit;
    font: inherit;
  }
  .friends:hover {
    color: var(--color-text);
    text-decoration: underline;
  }
  .ended {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    margin: 0 0 var(--space-4);
    color: var(--color-text-secondary);
  }
  .ended button {
    flex: none;
    height: var(--button-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-surface-active);
    color: var(--color-text);
    font-weight: var(--font-weight-bold);
  }
  .screen {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    /* The scrollbar's room is always kept, so a search that shortens the
       list doesn't make everything jump sideways. */
    scrollbar-gutter: stable;
    overflow-x: hidden;
    display: flex;
    flex-direction: column;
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
  .desc {
    display: block;
    width: 100%;
    max-width: var(--description-width);
    margin: 0 0 var(--space-3);
    font: inherit;
    font-size: var(--font-size-sm);
    line-height: var(--line-height-normal);
    color: var(--color-text-secondary);
    white-space: pre-line;
  }
  .desc {
    padding: 0;
    border: none;
    background: none;
    text-align: left;
    cursor: text;
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .desc:hover {
    color: var(--color-text);
  }
  /* Said while a song is held over a sorted or searched list. */
  .at-end {
    position: sticky;
    bottom: var(--space-4);
    width: max-content;
    margin: 0 auto;
    padding: var(--space-2) var(--space-4);
    border-radius: var(--radius-pill);
    background: var(--color-float);
    backdrop-filter: var(--float-filter);
    box-shadow: var(--shadow-float);
    font-size: var(--font-size-sm);
    color: var(--color-text);
    pointer-events: none;
    z-index: 5;
  }
  /* The list runs to the foot of the screen, however few songs it has. */
  .body {
    flex: 1 0 auto;
    display: flex;
    flex-direction: column;
    padding: 0 var(--space-6) var(--space-8);
  }
  .empty-list {
    flex: 1 0 auto;
    margin: 0;
    padding: var(--space-4);
  }
  /* While songs from elsewhere are dragged, the page dims as the library
     panel's rows do (the pinned bar's parts, not the bar, so rows never show
     through it). Over the play row or the list, the two come back and light
     up in one box. */
  .screen.holding :global(.head),
  .screen.holding:not(.adding) .pinned > *,
  .screen.holding:not(.adding) .list,
  .screen.holding:not(.adding) .empty-list {
    opacity: 0.45;
  }
  /* Room around the content, into the page's margins but clear of the banner,
     the scrollbar and the screen's edges. It lies over the rows, and "screen"
     lights the dark behind them to the panel's lit-row color while leaving
     the text as it is. */
  .drop-box {
    --box-top: max(var(--pinned-top), var(--screen-top) + var(--space-2));
    position: fixed;
    top: var(--box-top);
    left: calc(var(--left) - var(--space-4));
    width: calc(var(--width) + 2 * var(--space-4));
    height: calc(min(var(--list-bottom) + var(--space-4), var(--screen-bottom) - var(--space-2)) - var(--box-top));
    border-radius: var(--radius-md);
    background: var(--color-surface-hover);
    mix-blend-mode: var(--glow-blend);
    pointer-events: none;
    z-index: 3;
    opacity: 0;
    transition: opacity var(--duration-fast) var(--ease);
  }
  .drop-box.on {
    opacity: 1;
  }
  /* The play button, search and column heads stay put while the songs
     scroll under them. */
  .pinned {
    position: sticky;
    top: 0;
    z-index: 2;
    background: var(--color-sticky);
  }
  .actions {
    display: flex;
    align-items: center;
    gap: var(--space-5);
    padding: var(--space-4) 0;
  }
  /* Rows out of sight aren't laid out or painted, so long lists stay quick. */
  .list > .row {
    content-visibility: auto;
    contain-intrinsic-size: auto var(--row-height);
  }
  .list {
    flex: 1 0 auto;
    position: relative;
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .row {
    display: grid;
    grid-template-columns: var(--space-7) var(--art-xs) minmax(0, 3fr) minmax(0, 2fr) minmax(0, 1fr) calc(var(--space-8) + var(--icon-sm)) var(--status-icons-width) var(--control-size);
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
  .row.dragging {
    opacity: 0.5;
  }
  .head-row {
    height: var(--button-height);
    border-bottom: var(--border-width) solid var(--color-border);
    border-radius: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  .drop {
    position: absolute;
    left: var(--space-3);
    right: var(--space-3);
    top: 0;
    height: var(--drop-line);
    background: var(--accent, var(--color-accent-fallback));
    z-index: 1;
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
  .quiet {
    color: var(--color-text-tertiary);
  }
  .error {
    color: var(--color-danger);
    user-select: text;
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
