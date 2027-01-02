<script lang="ts">
  // "Your library": the screens, then (with the playlists module on) the
  // folders and playlists, with a "+" to make either. Songs dragged from any
  // list drop onto a playlist to add them, or onto "+" to start a new
  // playlist with them. A playlist or a folder dragged onto a folder goes in
  // it (folders nest to any depth); onto the Playlists heading, out to the top
  // level. A double-click on a playlist or folder plays it.
  // Saved YouTube Music and SoundCloud playlists sit among the
  // playlists by name, with their site's mark. A site playlist dragged from
  // Search or its page is saved when dropped on the panel (into a folder when
  // dropped on one), copied when dropped on "+", and its songs are added when
  // dropped on one of the user's playlists.
  import type { ScreenId, ScreenDef } from "../lib/modules";
  import { deleteNote, useShared, withWhom } from "../lib/shared.svelte";
  import type { Playlists } from "../lib/playlists.svelte";
  import type { PlaylistFolder, PlaylistSummary, SitePlaylist } from "../lib/types";
  import { siteKey, type SiteDetails } from "../lib/playlists.svelte";
  import SiteIcon from "./SiteIcon.svelte";
  import LibraryTools, { styleEntries } from "./LibraryTools.svelte";
  import { playlistTile } from "../lib/covergrid";
  import { carriesSitePlaylist, carriesSongs, dragging, endSitePlaylistDrag, endSongDrag } from "../lib/drag.svelte";
  import { carriesFiles } from "../lib/filedrop";
  import Cover from "./Cover.svelte";
  import LibraryBrowse from "./LibraryBrowse.svelte";
  import { SORT_LABELS, type LibraryTab, type PlaylistSort } from "../lib/librarylists";
  import type { View } from "../lib/view.svelte";
  import FolderCover from "./FolderCover.svelte";
  import Icon from "./Icon.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import RowMenu, { divider, type MenuEntry } from "./RowMenu.svelte";
  import { useBattles } from "../lib/battle.svelte";
  import type { AutoPlaylists } from "../lib/autoplaylists.svelte";
  import type { AutoPlaylist } from "../lib/autorules";
  import { autoPictureUrl } from "../lib/api";
  import { usePlayer } from "../lib/player.svelte";
  import CoverPlay from "./CoverPlay.svelte";
  import { openPage } from "../lib/open";
  import { useLayout } from "../lib/layout.svelte";
  import LayoutPiece from "./LayoutPiece.svelte";

  let {
    screens,
    active,
    onSelect,
    counts = {},
    playlists = null,
    autos = null,
    activeAuto = null,
    onOpenAuto,
    activePlaylist = null,
    activeFolder = null,
    openFolders = [],
    onOpenPlaylist,
    onCreatePlaylist,
    onOpenFolder,
    onCreateFolder,
    onImport,
    onImportLink,
    onToggleFolder,
    onPlay,
    onFiles,
    activeSite = null,
    onOpenSite,
    onPlaySite,
    onCopySite,
    onAddSiteTo,
    compact = false,
    browse = null,
    styles = null,
    listOnly = false,
    screensOnly = false,
    addOnly = false,
  }: {
    screens: readonly ScreenDef[];
    active: ScreenId | null;
    onSelect: (id: ScreenId) => void;
    /** A number shown beside a screen, such as how much is waiting in Listen later. */
    counts?: Partial<Record<ScreenId, number>>;
    /** Null when the playlists module is off: no section at all then. */
    playlists?: Playlists | null;
    /** Null when the auto playlists module is off: no entries and no menu item then. */
    autos?: AutoPlaylists | null;
    activeAuto?: number | null;
    onOpenAuto?: (id: number, name: string) => void;
    activePlaylist?: number | null;
    activeFolder?: number | null;
    /** Folders shown open. */
    openFolders?: readonly number[];
    onOpenPlaylist?: (id: number, name: string) => void;
    onCreatePlaylist?: () => void;
    onOpenFolder?: (id: number, name: string) => void;
    onCreateFolder?: () => void;
    /** Opens the Import screen (with the musicbee module on). */
    onImport?: () => void;
    /** Opens the playlist-link import; absent when it's off. */
    onImportLink?: () => void;
    onToggleFolder?: (id: number, open: boolean) => void;
    /** Music files from the computer dropped on a playlist; absent when files can't be imported. */
    onFiles?: (files: File[], playlist: number) => void;
    /** Plays a playlist or folder (a double-click, or the button on a cover);
     * absent with playback off. */
    onPlay?: (what: { playlist: number } | { folder: number } | { auto: number }) => void;
    /** The saved site playlist showing, as `siteKey`. */
    activeSite?: string | null;
    /** Opens a saved site playlist's page; absent with search off (then
     * saved site playlists aren't shown at all). */
    onOpenSite?: (p: SitePlaylist) => void;
    /** Plays a saved site playlist, the same ways. */
    onPlaySite?: (p: SitePlaylist) => void;
    /** Makes the user's own copy of a site playlist, in a folder or at the top. */
    onCopySite?: (p: SiteDetails, folder: number | null) => void;
    /** A site playlist dropped on one of the user's playlists: its songs join it. */
    onAddSiteTo?: (p: SiteDetails, to: PlaylistSummary) => void;
    /** Shrunk to icons and covers (names show on hover). */
    compact?: boolean;
    /** Albums and artists (the artists module): the view keeps which list
     * shows. Null when it's off. */
    browse?: View | null;
    /** The view keeps how the playlists are sorted and drawn. */
    styles?: View | null;
    /** Only the playlists, for the expanded library's tab: the same rows,
     * menus, "+" and drops as in the panel. */
    listOnly?: boolean;
    /** Only the screens: the bar beside the expanded library, where the lists
     * it would hold are already open next to it. */
    screensOnly?: boolean;
    /** Only the "+", for the expanded library's header. */
    addOnly?: boolean;
  } = $props();

  const layout = useLayout();
  const player = usePlayer();
  const allTabs = $derived<{ id: LibraryTab; label: string }[]>([
    ...(playlists || autos ? [{ id: "playlists" as const, label: "Playlists" }] : []),
    ...(browse
      ? [
          { id: "albums" as const, label: "Albums" },
          { id: "artists" as const, label: "Artists" },
        ]
      : []),
  ]);
  const tabPiece = (id: LibraryTab) => `tab.${id}` as const;
  /** The lists in the user's order, without the ones they hid. */
  const tabs = $derived(
    layout.show("tabs", (p) => allTabs.some((t) => tabPiece(t.id) === p)).map((p) => allTabs.find((t) => tabPiece(t.id) === p)!),
  );
  /** The list showing: the one last picked, if its module is still on. */
  const tab = $derived(tabs.find((t) => t.id === browse?.libraryTab)?.id ?? tabs[0]?.id ?? null);

  /** What's under the pointer while dragging: a playlist or folder to drop
   * on, "new" for "+", or "top" for the Playlists heading. */
  type Target = { playlist: number } | { site: number } | { folder: number } | "new" | "top" | "panel";
  let over = $state<string | null>(null);
  /** The playlist or folder being dragged in the panel, to file it in a folder. */
  let moving = $state<{ playlist: number } | { folder: number } | { site: number } | null>(null);
  let menu = $state<{ x: number; y: number; items: MenuEntry[] } | null>(null);
  /** The playlist or folder waiting on "Delete?"; the screen showing it falls
   * back by itself when it's gone. */
  let deleting = $state<{ playlist: number; name: string } | { folder: number; name: string } | null>(null);

  async function answerDelete(yes: boolean) {
    const what = deleting;
    deleting = null;
    if (!yes || !what || !playlists) return;
    if ("playlist" in what) await playlists.remove(what.playlist);
    else await playlists.removeFolder(what.folder);
  }

  // Null when the shared playlists module is off.
  const shared = useShared();
  const deletingShared = $derived(deleting && "playlist" in deleting ? deleteNote(shared?.of(deleting.playlist) ?? null) : null);
  let deletingAuto = $state<AutoPlaylist | null>(null);

  /** A new one is made at once and opens, as a new playlist does; its rules
   * are added from its page. */
  async function newAuto() {
    styles?.setLibraryTab?.("playlists");
    const made = await autos?.createBlank();
    if (made) onOpenAuto?.(made.id, made.name);
  }

  async function answerDeleteAuto(yes: boolean) {
    const what = deletingAuto;
    deletingAuto = null;
    if (yes && what && autos) await autos.remove(what.id);
  }

  function autoMenu(e: MouseEvent, a: AutoPlaylist) {
    e.preventDefault();
    menu = {
      x: e.clientX,
      y: e.clientY,
      items: [
        { label: a.rules.length === 0 && a.limit == null ? "Add rules" : "Edit rules", icon: "edit", run: () => {
          if (autos) autos.openRules = a.id;
          onOpenAuto?.(a.id, a.name);
        } },
        divider,
        { label: "Delete auto playlist", run: () => (deletingAuto = a) },
      ],
    };
  }

  const key = (t: Target) => (typeof t === "string" ? t : "playlist" in t ? `p${t.playlist}` : "folder" in t ? `f${t.folder}` : "panel");
  const into = (t: Target) => (typeof t === "object" && "folder" in t ? t.folder : null);
  const sitesOn = $derived(onOpenSite != null);
  type Listed = { kind: "own"; p: PlaylistSummary } | { kind: "site"; p: SitePlaylist };
  /** The user's playlists and saved site ones in a folder (null: the top level), by name. */
  function listedIn(folder: number | null): Listed[] {
    if (!playlists) return [];
    const own: Listed[] = playlists.playlistsIn(folder).map((p) => ({ kind: "own", p }));
    if (!sitesOn) return own;
    const sites: Listed[] = playlists.sitesIn(folder).map((p) => ({ kind: "site", p }));
    const name = (x: Listed) => (x.kind === "own" ? x.p.name : x.p.title);
    return [...own, ...sites].sort((a, b) => ordered(name(a), name(b), added(a), added(b)));
  }
  const added = (x: Listed) => (x.kind === "own" ? x.p.created_at : x.p.added_at);
  /** By name, or newest first. */
  function ordered(a: string, b: string, madeA: string, madeB: string): number {
    const byName = a.localeCompare(b, undefined, { sensitivity: "base" });
    return sort === "added" ? madeB.localeCompare(madeA) || byName : byName;
  }
  const sort = $derived<PlaylistSort>(styles?.playlistSort ?? "name");
  const sorted = <T extends { name: string; created_at: string }>(list: T[]) =>
    [...list].sort((a, b) => ordered(a.name, b.name, a.created_at, b.created_at));
  const loose = $derived(listedIn(null));
  const nothing = $derived(
    !playlists || (playlists.list.length === 0 && playlists.folders.length === 0 && (!sitesOn || playlists.sites.length === 0)),
  );
  const topFolders = $derived(sorted(playlists?.foldersIn(null) ?? []));
  /** "2 folders · 3 playlists", what's directly in a folder. */
  function inside(folders: number, lists: number): string {
    const parts = [];
    if (folders) parts.push(`${folders} ${folders === 1 ? "folder" : "folders"}`);
    if (lists || !folders) parts.push(`${lists} ${lists === 1 ? "playlist" : "playlists"}`);
    return parts.join(" · ");
  }
  const autoList = $derived(sort === "added" ? sorted(autos?.list ?? []) : (autos?.list ?? []));
  const style = $derived(compact ? "list" : (styles?.libraryStyle ?? "list"));
  const grid = $derived(style === "grid" || style === "compact-grid");
  const art = $derived(grid ? "fill" : "sm");
  /** Compact list: names with no picture. Compact grid: pictures with no name. */
  const pictured = $derived(style !== "compact-list");
  const named = $derived(!compact && style !== "compact-grid");

  /** Covers have a play button, but not in the icon rail, where a click opens. */
  const coverPlay = $derived(player != null && pictured && !compact);
  /** Whether what's in the player was played from this list. */
  function playedFrom(screen: "playlist" | "folder" | "autoplaylist" | "webplaylist", id: number | string, site?: string) {
    const from = player?.view?.from as
      | { screen?: string; playlist?: { id: number }; folder?: { id: number }; auto?: { id: number }; page?: { site: string; id: string } }
      | undefined;
    if (!player?.current || from?.screen !== screen) return false;
    if (screen === "webplaylist") return from.page?.id === id && from.page.site === site;
    return (screen === "autoplaylist" ? from.auto : from[screen])?.id === id;
  }
  /** Pauses or goes on with the list that's playing; starts any other. */
  function pressPlay(here: boolean, start: () => void) {
    if (here) void player?.toggle();
    else start();
  }

  let find = $state("");
  const needle = $derived(compact ? "" : find.trim().toLocaleLowerCase());
  const matches = (name: string) => name.toLocaleLowerCase().includes(needle);
  /** While searching: every folder and playlist that matches, at any depth, side by side. */
  const found = $derived.by(() => {
    if (!needle || !playlists) return null;
    const own: Listed[] = playlists.list.filter((p) => matches(p.name)).map((p) => ({ kind: "own", p }));
    const sites: Listed[] = sitesOn ? playlists.sites.filter((p) => matches(p.title)).map((p) => ({ kind: "site", p })) : [];
    const name = (x: Listed) => (x.kind === "own" ? x.p.name : x.p.title);
    return {
      folders: sorted(playlists.folders.filter((f) => matches(f.name))),
      lists: [...own, ...sites].sort((a, b) => ordered(name(a), name(b), added(a), added(b))),
    };
  });
  const shownAutos = $derived(needle ? autoList.filter((a) => matches(a.name)) : autoList);
  /** Folders open in place only in a list that isn't a search. */
  const unfolds = $derived(!grid && !needle);

  function sortMenu(e: MouseEvent) {
    if (!styles) return;
    const view = styles;
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const sorts: MenuEntry[] = (["name", "added"] as const).map((s) => ({
      label: SORT_LABELS[s],
      checked: sort === s,
      run: () => view.setLibraryList({ playlistSort: s }),
    }));
    menu = { x: r.left, y: r.bottom, items: [...sorts, ...styleEntries(view)] };
  }
  const isOpen = (id: number) => openFolders.includes(id);

  /** Anything being dragged over the panel: rows dim except the drop target. */
  const dragActive = $derived(moving != null || dragging.current != null || dragging.sitePlaylist != null);
  /** Holding over a closed folder opens it, so what's inside can be a target. */
  let hoverOpen: { id: number; timer: ReturnType<typeof setTimeout> } | null = null;
  function hoverFolder(id: number | null) {
    if (hoverOpen?.id === id) return;
    if (hoverOpen) clearTimeout(hoverOpen.timer);
    hoverOpen = null;
    if (id == null || isOpen(id)) return;
    hoverOpen = { id, timer: setTimeout(() => ((hoverOpen = null), onToggleFolder?.(id, true)), 500) };
  }

  /** What's under the pointer, read once for the whole panel (not per row, so
   * moving over a row's picture or text never counts as leaving it). Null: a
   * gap between rows, which takes nothing. */
  function targetOf(e: DragEvent): Target | null {
    const el = (e.target as Element | null)?.closest?.("[data-drop]") as HTMLElement | null;
    const v = el?.dataset.drop;
    if (!v) return (e.target as Element | null)?.closest?.("li") ? null : "panel";
    if (v === "new" || v === "top") return v;
    const id = Number(v.slice(1));
    return v[0] === "p" ? { playlist: id } : v[0] === "s" ? { site: id } : { folder: id };
  }

  /** The folder a dragged playlist or folder would land in under `t` (null:
   * the top level; undefined: nowhere). A playlist row counts as "beside it". */
  function landing(t: Target): number | null | undefined {
    if (t === "new") return undefined;
    if (t === "top" || t === "panel") return null;
    if ("folder" in t) return t.folder;
    if ("playlist" in t) return playlists?.list.find((x) => x.id === t.playlist)?.folder_id ?? null;
    return playlists?.sites.find((x) => x.id === t.site)?.folder_id ?? null;
  }

  /** What lights up for `t` if it takes what's being dragged, else null. */
  function lit(e: DragEvent, t: Target): string | null {
    if (carriesFiles(e)) return onFiles != null && typeof t === "object" && "playlist" in t ? key(t) : null;
    if (carriesSitePlaylist(e)) return playlists != null && sitesOn ? key(t) : null;
    const drag = moving;
    if (drag != null) {
      const dest = landing(t);
      if (dest === undefined || !playlists) return null;
      let from: number | null | undefined;
      if ("site" in drag) from = playlists.sites.find((x) => x.id === drag.site)?.folder_id;
      else if ("playlist" in drag) from = playlists.list.find((x) => x.id === drag.playlist)?.folder_id;
      else {
        const f = playlists.folders.find((x) => x.id === drag.folder);
        if (!f) return null;
        from = f.parent_id;
        if (dest != null && !playlists.canHold(f.id, dest)) return null;
      }
      if ((from ?? null) === dest) return null;
      return dest == null ? "panel" : `f${dest}`;
    }
    if (!carriesSongs(e) || typeof t !== "object" && t !== "new") return null;
    if (typeof t === "object" && !("playlist" in t)) return null;
    // A playlist's own song dropped back on it does nothing.
    const d = dragging.current;
    return d?.kind === "tracks" && typeof t === "object" && "playlist" in t && d.from?.playlist === t.playlist ? null : key(t);
  }

  function dragOver(e: DragEvent) {
    const t = targetOf(e);
    hoverFolder(t && typeof t === "object" && "folder" in t ? t.folder : null);
    const hit = t ? lit(e, t) : null;
    if (hit == null) {
      over = null;
      return;
    }
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = moving != null ? "move" : "copy";
    over = hit;
  }

  function dragLeave(e: DragEvent) {
    if (e.relatedTarget instanceof Node && (e.currentTarget as HTMLElement).contains(e.relatedTarget)) return;
    over = null;
    hoverFolder(null);
  }

  function drop(e: DragEvent) {
    const t = targetOf(e);
    const hit = t ? lit(e, t) : null;
    hoverFolder(null);
    over = null;
    if (t == null || hit == null) return;
    if (carriesFiles(e)) {
      if (onFiles && typeof t === "object" && "playlist" in t && e.dataTransfer) {
        e.preventDefault();
        // The window's own drop (play it) must not run as well.
        e.stopPropagation();
        onFiles([...e.dataTransfer.files], t.playlist);
      }
      return;
    }
    if (!playlists) return;
    if (carriesSitePlaylist(e)) {
      const site = dragging.sitePlaylist;
      endSitePlaylistDrag();
      if (!site || !sitesOn) return;
      e.preventDefault();
      if (t === "new") onCopySite?.(site, null);
      else if (typeof t === "object" && "playlist" in t) {
        const p = playlists.list.find((x) => x.id === t.playlist);
        if (p) onAddSiteTo?.(site, p);
      } else void playlists.saveSite(site, into(t));
      return;
    }
    if (moving != null) {
      const what = moving;
      moving = null;
      e.preventDefault();
      const into = landing(t) ?? null;
      if ("site" in what) playlists.moveSiteToFolder(what.site, into);
      else if ("playlist" in what) playlists.moveToFolder(what.playlist, into);
      else playlists.moveFolder(what.folder, into);
      return;
    }
    const what = dragging.current;
    if (!what) return;
    e.preventDefault();
    endSongDrag();
    if (t === "new") playlists.dropOnNew(what);
    else if (typeof t === "object" && "playlist" in t) {
      const p = playlists.list.find((x) => x.id === t.playlist);
      if (p) playlists.dropOn(p, what);
    }
  }

  function panelDragStart(e: DragEvent, what: { playlist: number } | { folder: number } | { site: number }, name: string) {
    if (!e.dataTransfer) return;
    moving = what;
    e.dataTransfer.effectAllowed = "move";
    e.dataTransfer.setData("text/plain", name);
    // Just the name as a small pill, like a song drag, not the whole row.
    const ghost = document.createElement("div");
    ghost.className = "drag-ghost";
    ghost.textContent = name;
    document.body.appendChild(ghost);
    e.dataTransfer.setDragImage(ghost, 12, 12);
    requestAnimationFrame(() => ghost.remove());
  }

  function panelDragEnd() {
    hoverFolder(null);
    moving = null;
    over = null;
  }

  // Null when the battle module is off: no right-click menu on the rows then.
  const battles = useBattles();

  /** A playlist's or folder's right-click menu: Battle, and for a
   * folder a new playlist or folder inside it and a move to another folder. */
  function rowMenu(e: MouseEvent, what: { playlist: number; name: string } | { folder: number; name: string }) {
    if (!playlists) return;
    const pl = playlists;
    const items: MenuEntry[] = [];
    if (battles) items.push({ label: "Battle", run: () => void battles.askList(pl, what) });
    if ("folder" in what) {
      const f = pl.folders.find((x) => x.id === what.folder);
      if (f) {
        items.push({
          label: "New playlist",
          run: async () => {
            const made = await pl.create(undefined, f.id);
            if (made) {
              onToggleFolder?.(f.id, true);
              pl.naming = made.id;
              onOpenPlaylist?.(made.id, made.name);
            }
          },
        });
        items.push({
          label: "New folder",
          run: async () => {
            const made = await pl.createFolder(undefined, f.id);
            if (made) {
              onToggleFolder?.(f.id, true);
              pl.namingFolder = made.id;
              onOpenFolder?.(made.id, made.name);
            }
          },
        });
        items.push(pl.moveFolderMenu(f));
      }
    }
    if (shared && "playlist" in what)
      items.push({ label: "Share with friends…", run: () => (shared.sharing = { id: what.playlist, name: what.name }) });
    if (items.length) items.push(divider);
    items.push({ label: "folder" in what ? "Delete folder" : "Delete playlist", run: () => (deleting = what) });
    e.preventDefault();
    menu = { x: e.clientX, y: e.clientY, items };
  }

  /** A saved site playlist's right-click menu. */
  function siteMenu(e: MouseEvent, p: SitePlaylist) {
    if (!playlists) return;
    const pl = playlists;
    const where = p.site === "soundcloud" ? "SoundCloud" : "YouTube Music";
    const items: MenuEntry[] = [];
    if (onCopySite)
      items.push({
        label: "Make a Murmur copy",
        run: () => onCopySite({ site: p.site, site_id: p.site_id, title: p.title }, p.folder_id),
      });
    items.push(pl.siteFolderMenu(p));
    items.push({ label: `Open on ${where}`, run: () => void openPage(p.link) });
    items.push(divider);
    items.push({ label: "Remove from library", run: () => void pl.removeSite(p.id) });
    e.preventDefault();
    menu = { x: e.clientX, y: e.clientY, items };
  }

  /** What a folder holds, as menu entries: its subfolders (each a list that opens beside it) and its playlists. */
  function folderEntries(folderId: number): MenuEntry[] {
    if (!playlists) return [];
    const entries: MenuEntry[] = [];
    for (const sub of playlists.foldersIn(folderId)) {
      entries.push({
        label: sub.name,
        icon: "folder",
        items: [{ label: `Open ${sub.name}`, run: () => onOpenFolder?.(sub.id, sub.name) }, divider, ...folderEntries(sub.id)],
      });
    }
    // Own playlists and saved site ones, by name, as the panel lists them.
    for (const x of listedIn(folderId)) {
      if (x.kind === "own") {
        const p = x.p;
        entries.push({ label: p.name, icon: "playlist", run: () => onOpenPlaylist?.(p.id, p.name) });
      } else {
        const p = x.p;
        entries.push({ label: p.title, icon: "playlist", run: () => onOpenSite?.(p) });
      }
    }
    return entries;
  }

  /** In the icon rail a folder can't open downward: clicking it opens its contents as a menu beside it. */
  function folderFlyout(e: MouseEvent, f: PlaylistFolder) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const inside = folderEntries(f.id);
    menu = {
      x: r.right,
      y: r.top,
      items: [{ label: `Open ${f.name}`, run: () => onOpenFolder?.(f.id, f.name) }, ...(inside.length ? [divider, ...inside] : [])],
    };
  }

  function addMenu(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = {
      x: r.left,
      y: r.bottom,
      items: [
        { label: "New playlist", run: () => onCreatePlaylist?.() },
        { label: "New folder", run: () => onCreateFolder?.() },
        ...(autos ? [{ label: "New auto playlist", icon: "autoplaylist" as const, run: () => void newAuto() }] : []),
        ...(onImportLink ? [{ label: "Import playlist from link…", run: () => onImportLink() }] : []),
        ...(shared ? [{ label: "Join a shared playlist…", run: () => (shared.joining = true) }] : []),
        ...(onImport ? [{ label: "Import…", run: () => onImport() }] : []),
      ],
    };
  }
</script>

{#snippet playlistRow(p: PlaylistSummary, depth: number)}
  {@const isActive = active === "playlist" && activePlaylist === p.id}
  {@const c = playlistTile(p)}
  {@const here = playedFrom("playlist", p.id)}
  {@const friends = shared?.of(p.id) ?? null}
  <li class="play-host">
    <button
      class:active={isActive}
      class:over={over === `p${p.id}`}
      class:nested={depth > 0 && !compact}
      style:--depth={depth}
      aria-current={isActive ? "page" : undefined}
      title={named ? undefined : p.name}
      draggable="true"
      onclick={() => onOpenPlaylist?.(p.id, p.name)}
      ondblclick={() => onPlay?.({ playlist: p.id })}
      oncontextmenu={(e) => rowMenu(e, { playlist: p.id, name: p.name })}
      ondragstart={(e) => panelDragStart(e, { playlist: p.id }, p.name)}
      ondragend={panelDragEnd}
      data-drop={`p${p.id}`}
    >
      {#if !pictured}<!-- names only -->{:else if p.picture != null && c}
        <Cover trackId={c.track_id} src={c.src} size={art} />
      {:else}
        <FolderCover covers={p.covers} icon="playlist" size={art} />
      {/if}
      {#if named}
        <span class="text">
          <span class="name" title={p.name}>{p.name}</span>
          {#if pictured}<span class="sub tabular"
            >{#if friends}<span class="from" title={withWhom(friends) ? `Shared with ${withWhom(friends)}` : "Shared"}><Icon name="friends" size="sm" /></span>{/if}{p.track_count.toLocaleString()} {p.track_count === 1 ? "song" : "songs"}</span>{/if}
        </span>
      {/if}
    </button>
    {#if coverPlay && onPlay && p.track_count > 0}
      <CoverPlay
        name={p.name}
        playing={here && !!player?.view?.playing}
        {grid}
        {depth}
        onClick={() => pressPlay(here, () => onPlay({ playlist: p.id }))}
        onMenu={(e) => rowMenu(e, { playlist: p.id, name: p.name })}
        onDragStart={(e) => panelDragStart(e, { playlist: p.id }, p.name)}
        onDragEnd={panelDragEnd}
        drop={`p${p.id}`}
      />
    {/if}
  </li>
{/snippet}

{#snippet autoRow(a: AutoPlaylist)}
  {@const isActive = active === "autoplaylist" && activeAuto === a.id}
  {@const here = playedFrom("autoplaylist", a.id)}
  <li class="play-host">
    <button
      class:active={isActive}
      aria-current={isActive ? "page" : undefined}
      title={named ? undefined : a.name}
      onclick={() => onOpenAuto?.(a.id, a.name)}
      oncontextmenu={(e) => autoMenu(e, a)}
    >
      {#if pictured}<FolderCover covers={a.picture != null ? [{ track_id: a.covers[0]?.track_id ?? 0, src: autoPictureUrl(a.id, a.picture) }] : a.covers} icon="playlist" size={art} />{/if}
      {#if named}
        <span class="text">
          <span class="name" title={a.name}>{a.name}</span>
          {#if pictured}<span class="sub tabular">
            {#if a.track_count == null}Can't be worked out{:else}Auto · {a.track_count.toLocaleString()} {a.track_count === 1 ? "song" : "songs"}{/if}
          </span>{/if}
        </span>
      {/if}
    </button>
    {#if coverPlay && onPlay && a.track_count}
      <CoverPlay
        name={a.name}
        playing={here && !!player?.view?.playing}
        {grid}
        onClick={() => pressPlay(here, () => onPlay({ auto: a.id }))}
        onMenu={(e) => autoMenu(e, a)}
      />
    {/if}
  </li>
{/snippet}

{#snippet siteRow(p: SitePlaylist, depth: number)}
  {@const isActive = activeSite === siteKey(p.site, p.site_id)}
  {@const here = playedFrom("webplaylist", p.site_id, p.site)}
  <li class="play-host">
    <button
      class:active={isActive}
      class:nested={depth > 0 && !compact}
      style:--depth={depth}
      aria-current={isActive ? "page" : undefined}
      title={named ? undefined : p.title}
      draggable="true"
      onclick={() => onOpenSite?.(p)}
      ondblclick={() => onPlaySite?.(p)}
      oncontextmenu={(e) => siteMenu(e, p)}
      ondragstart={(e) => panelDragStart(e, { site: p.id }, p.title)}
      ondragend={panelDragEnd}
      data-drop={`s${p.id}`}
    >
      {#if !pictured}<!-- names only -->{:else if p.cover_url}
        <Cover src={p.cover_url} size={art} />
      {:else}
        <FolderCover covers={[]} icon="playlist" size={art} />
      {/if}
      {#if named}
        <span class="text">
          <span class="name" title={p.title}>{p.title}</span>
          {#if pictured}<span class="sub tabular"
            ><span class="from" aria-label={p.site === "soundcloud" ? "SoundCloud" : "YouTube Music"}
              ><SiteIcon site={p.site} size="sm" /></span
            >{#if p.track_count != null}{p.track_count.toLocaleString()} {p.track_count === 1 ? "song" : "songs"}{:else}Playlist{/if}</span
          >{/if}
        </span>
      {/if}
    </button>
    {#if coverPlay && onPlaySite}
      <CoverPlay
        name={p.title}
        playing={here && !!player?.view?.playing}
        {grid}
        {depth}
        onClick={() => pressPlay(here, () => onPlaySite(p))}
        onMenu={(e) => siteMenu(e, p)}
        onDragStart={(e) => panelDragStart(e, { site: p.id }, p.title)}
        onDragEnd={panelDragEnd}
        drop={`s${p.id}`}
      />
    {/if}
  </li>
{/snippet}

{#snippet listed(x: Listed, depth: number)}
  {#if x.kind === "own"}
    {@render playlistRow(x.p, depth)}
  {:else}
    {@render siteRow(x.p, depth)}
  {/if}
{/snippet}

{#snippet folderNode(f: PlaylistFolder, depth: number)}
  {@const open = isOpen(f.id)}
  {@const subfolders = playlists?.foldersIn(f.id) ?? []}
  {@const lists = listedIn(f.id)}
  {@const isActive = active === "folder" && activeFolder === f.id}
  {@const here = playedFrom("folder", f.id)}
  <li>
    <!-- The arrow is part of its folder: dropping on it files into it. -->
    <div class="folder-row play-host" data-drop={`f${f.id}`}>
      <button
        class="folder"
        class:plain={!unfolds}
        class:active={isActive}
        class:over={over === `f${f.id}`}
        class:nested={depth > 0 && !compact}
        style:--depth={depth}
        title={named ? undefined : f.name}
        aria-current={isActive ? "page" : undefined}
        draggable="true"
        onclick={(e) => (compact ? folderFlyout(e, f) : onOpenFolder?.(f.id, f.name))}
        ondblclick={() => onPlay?.({ folder: f.id })}
        oncontextmenu={(e) => rowMenu(e, { folder: f.id, name: f.name })}
        ondragstart={(e) => panelDragStart(e, { folder: f.id }, f.name)}
        ondragend={panelDragEnd}
        data-drop={`f${f.id}`}
      >
        {#if pictured}<FolderCover covers={playlists?.folderCovers(f.id) ?? []} size={art} />{:else}<Icon name="folder" size="sm" />{/if}
        {#if named}
          <span class="text">
            <span class="name" title={f.name}>{f.name}</span>
            {#if pictured}<span class="sub tabular">{inside(subfolders.length, lists.length)}</span>{/if}
          </span>
        {/if}
      </button>
      {#if coverPlay && onPlay}
        <CoverPlay
          name={f.name}
          playing={here && !!player?.view?.playing}
          {grid}
          {depth}
          onClick={() => pressPlay(here, () => onPlay({ folder: f.id }))}
          onMenu={(e) => rowMenu(e, { folder: f.id, name: f.name })}
          onDragStart={(e) => panelDragStart(e, { folder: f.id }, f.name)}
          onDragEnd={panelDragEnd}
          drop={`f${f.id}`}
        />
      {/if}
      {#if compact}<span class="caret" aria-hidden="true"><Icon name="forward" size="sm" /></span>{:else if unfolds}<button
        class="chevron"
        class:open
        aria-expanded={open}
        aria-label={`${open ? "Close" : "Open"} ${f.name}`}
        onclick={() => onToggleFolder?.(f.id, !open)}
      >
        <Icon name="forward" size="sm" />
      </button>{/if}
    </div>
    {#if open && !compact && unfolds}
      <ul aria-label={`In ${f.name}`}>
        {#each subfolders as sub (sub.id)}
          {@render folderNode(sub, depth + 1)}
        {/each}
        {#each lists as x (`${x.kind}${x.p.id}`)}
          {@render listed(x, depth + 1)}
        {/each}
      </ul>
    {/if}
  </li>
{/snippet}

{#if addOnly}
  <!-- Songs dropped on it start a new playlist, as on the panel's. -->
  <span class="lone" role="presentation" ondragover={dragOver} ondragleave={dragLeave} ondrop={drop}>
    <button class="add" class:over={over === "new"} title="New playlist or folder (or drop songs here)" aria-label="New playlist or folder" onclick={addMenu} data-drop="new">
      <Icon name="plus" size="sm" />
    </button>
  </span>
{:else if !screensOnly || screens.length}
<aside
  class="panel sheet"
  class:compact
  class:listOnly
  class:over={over === "panel"}
  class:drag={dragActive}
  aria-label="Your library"
  ondragover={dragOver}
  ondragleave={dragLeave}
  ondrop={drop}
>
  {#if !listOnly}
    <div class="head">
      {#if !compact}<h2>Your library</h2>{/if}
      {#if browse && !compact}
        <span class="actions">
          {#if playlists}
            <button
              class="add"
              class:over={over === "new"}
              title="New playlist or folder (or drop songs here)"
              aria-label="New playlist or folder"
              onclick={addMenu}
              data-drop="new"
            >
              <Icon name="plus" size="sm" />
            </button>
          {/if}
          <button
            class="widen"
            title="Expand library"
            aria-label="Expand library"
            onclick={() => browse.setLibraryExpanded(true)}
          >
            <Icon name="expand" size="sm" />
          </button>
        </span>
      {/if}
    </div>
    <!-- No empty list: its box would keep the margins above and below apart. -->
    {#if screens.length}
  <ul>
      {#each screens as s (s.id)}
        <li>
          <button
            class:active={s.id === active}
            aria-current={s.id === active ? "page" : undefined}
            title={compact ? s.label : undefined}
            onclick={() => onSelect(s.id)}
          >
            <span class="glyph"><Icon name={s.icon} /></span>
            {#if !compact}<span>{s.label}</span>{/if}
            {#if counts[s.id] && !compact}<span class="count tabular">{counts[s.id]}</span>{/if}
          </button>
        </li>
      {/each}
    </ul>
    {/if}
  {/if}

  {#if !screensOnly}
    {#if browse && !compact && tabs.length}
      <div class="tabs" role="group" aria-label="Library lists" data-zone="tabs" data-dir="x">
        {#each tabs as t (t.id)}
          <LayoutPiece id={tabPiece(t.id)} zone="tabs">
          <button
            class="tab"
            class:on={tab === t.id}
            aria-pressed={tab === t.id}
            onclick={() => browse.setLibraryTab(t.id)}
            ondragenter={(e) => {
              // Songs held over "Playlists" bring the playlists up to drop on.
              if (t.id === "playlists" && carriesSongs(e)) browse.setLibraryTab(t.id);
            }}
          >
            {t.label}
          </button>
          </LayoutPiece>
        {/each}
      </div>
    {/if}

    <div class="lists" inert={layout.editing}>
    {#if browse && !tabs.length}
      <!-- The user hid every list. -->
    {:else if browse && (tab === "albums" || tab === "artists")}
      {#key tab}
        <div class="browse"><LibraryBrowse kind={tab} view={browse} {compact} /></div>
      {/key}
    {:else if playlists}
      <!-- With the list pills, they name the list and hold its "+"; a
           playlist dropped anywhere off the rows goes to the top level. -->
      {#if (!browse || compact) && !listOnly}
        <div
          class="section"
          class:over={over === "top"}
          role="group"
          aria-label="Playlists heading"
          data-drop="top"
        >
          {#if !compact}<h3>Playlists</h3>{/if}
          <button
            class="add"
            class:over={over === "new"}
            title="New playlist or folder (or drop songs here)"
            aria-label="New playlist or folder"
            onclick={addMenu}
            data-drop="new"
          >
            <Icon name="plus" size="sm" />
          </button>
        </div>
      {/if}
      {#if styles && !compact && !(nothing && !autoList.length)}
        <LibraryTools what="playlists" bind:find sortName={SORT_LABELS[sort]} onSort={sortMenu} />
      {/if}
      {#if shared?.pending.length && !compact}
        <button class="joining" onclick={() => (shared.joining = true)}>
          <Icon name="friends" size="sm" />
          <span>{shared.pending.some((l) => l.status === "removed") ? "An invite code didn't work" : "Joining a shared playlist"}</span>
        </button>
      {/if}
      <div class="scroll">
      {#if compact && nothing && !autoList.length}
        <!-- nothing to show in the rail -->
      {:else if nothing && !autoList.length}
        <p class="empty">Make a playlist with +, or from any song's menu.</p>
      {:else}
        <ul class="rows" class:grid class:tight={style === "compact-grid"} aria-label="Playlists">
          {#each found?.folders ?? topFolders as f (f.id)}
            {@render folderNode(f, 0)}
          {/each}
          {#each found?.lists ?? loose as x (`${x.kind}${x.p.id}`)}
            {@render listed(x, 0)}
          {/each}
          {#each shownAutos as a (a.id)}
            {@render autoRow(a)}
          {/each}
        </ul>
        {#if found && !found.folders.length && !found.lists.length && !shownAutos.length}
          <p class="empty">Nothing matches.</p>
        {/if}
      {/if}
      </div>
    {:else if autos}
      <!-- Without the playlists module the auto playlists have a section of their own. -->
      <div class="section" role="group" aria-label="Auto playlists heading">
        {#if !compact}<h3>Auto playlists</h3>{/if}
        <button
          class="add"
          title="New auto playlist"
          aria-label="New auto playlist"
          onclick={() => void newAuto()}
        >
          <Icon name="plus" size="sm" />
        </button>
      </div>
      <div class="scroll">
      {#if autoList.length}
        <ul aria-label="Auto playlists">
          {#each autoList as a (a.id)}
            {@render autoRow(a)}
          {/each}
        </ul>
      {:else if !compact}
        <p class="empty">Make one with +: a playlist that fills itself from rules.</p>
      {/if}
      </div>
    {/if}
    </div>
  {/if}
</aside>
{/if}

{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
{/if}
{#if deletingAuto}
  <ConfirmDialog
    title={`Delete ${deletingAuto.name}?`}
    note="Only the rules go. Your songs and playlists are not touched."
    confirm="Delete auto playlist"
    onAnswer={answerDeleteAuto}
  />
{/if}
{#if deleting}
  <ConfirmDialog
    title={`Delete ${deleting.name}?`}
    note={"folder" in deleting
      ? "Only the folder goes. The playlists and folders in it move up one level, with all their songs."
      : `Only the playlist goes. Its songs stay in your library.${deletingShared ? ` ${deletingShared}` : ""}`}
    confirm={"folder" in deleting ? "Delete folder" : "Delete playlist"}
    onAnswer={answerDelete}
  />
{/if}

<style>
  .joining {
    border: none;
    background: transparent;
    text-align: left;
    width: 100%;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .panel {
    /* Playlist rows a little smaller than the art size elsewhere. */
    --art-sm: var(--art-panel);
    height: 100%;
    display: flex;
    flex-direction: column;
    /* Only the rows scroll. The panel itself does when the window is too short
       for its top part and a few rows. */
    overflow-y: auto;
    padding: var(--space-5) var(--space-3);
  }
  .panel > * {
    flex-shrink: 0;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    margin: 0 0 var(--space-4);
  }
  .head h2 {
    margin: 0;
  }
  .head h2 {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .actions {
    display: flex;
    flex: none;
    margin-left: auto;
  }
  .panel .head .add,
  .panel .head .widen {
    flex: none;
    width: var(--control-size);
    height: var(--control-size);
    display: grid;
    place-items: center;
    padding: 0;
    border-radius: var(--radius-pill);
    color: var(--color-text-secondary);
  }
  .compact {
    padding-inline: var(--space-2);
  }
  .panel.compact > .lists {
    margin-inline: calc(var(--space-2) * -1);
  }
  .compact .lists > .section {
    margin-inline: var(--space-2);
  }
  .compact .scroll {
    padding-inline: var(--space-2);
    /* A bar here would push the pictures off centre from what stays above. */
    scrollbar-width: none;
  }
  .compact .browse {
    --list-inset: var(--space-2);
    padding-inline: var(--space-2);
  }
  .panel.listOnly > .lists {
    margin-inline: calc(var(--space-2) * -1);
  }
  .listOnly .lists > .section {
    margin-inline: var(--space-2);
  }
  .listOnly .scroll {
    padding-inline: var(--space-2);
  }
  .compact .head {
    display: none;
  }
  .compact button {
    justify-content: center;
    padding: var(--space-2);
  }
  .compact .section {
    justify-content: center;
    padding: 0;
  }
  .compact .folder {
    padding-right: var(--space-2);
  }
  h2 {
    margin: 0 0 var(--space-4);
    padding: 0 var(--space-3);
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .section {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin: var(--space-5) 0 var(--space-2);
    padding: 0 var(--space-3);
    border-radius: var(--radius-md);
    transition: background var(--duration-fast) var(--ease);
  }
  .tabs {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    margin: var(--space-5) 0 var(--space-4);
    padding: 0;
  }
  /* Straight under the heading (no screens between), its own margin is the gap. */
  .head + .tabs,
  .head + .section {
    margin-top: 0;
  }
  /* The three share the panel's width, so each is easy to read and hit. */
  .panel .tabs .tab {
    flex: 1 1 auto;
    justify-content: center;
    width: auto;
    padding: var(--space-3) var(--space-2);
    border-radius: var(--radius-pill);
    background: var(--color-surface-raised);
    color: var(--color-text);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-bold);
  }
  .panel .tabs .tab.on {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  /* As wide while the layout is edited. */
  .tabs :global(.piece) {
    flex: 1 1 auto;
  }
  /* The list's search and sort stay put; its rows take the rest and scroll,
     out to the panel's edges so the scrollbar sits where the panel's did. */
  .panel > .lists {
    flex: 1 0 0;
    min-height: calc(var(--row-height) * 3);
    display: flex;
    flex-direction: column;
    margin: 0 calc(var(--space-3) * -1) calc(var(--space-5) * -1);
  }
  .lists > .section {
    margin-inline: var(--space-3);
  }
  .lists > :global(.tools) {
    padding-inline: calc(var(--space-3) * 2);
  }
  .scroll,
  .browse {
    --list-inset: var(--space-3);
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .browse {
    padding-inline: var(--list-inset);
  }
  .scroll {
    overflow-y: auto;
    padding: 0 var(--space-3) var(--space-5);
  }
  .scroll > * {
    flex-shrink: 0;
  }
  .section.over {
    background: var(--color-surface-active);
  }
  /* A site playlist held over the panel: it's saved where it's dropped. */
  .panel.over {
    border-color: var(--color-border-strong);
    box-shadow: var(--shadow-ring) color-mix(in srgb, var(--accent, var(--color-accent-fallback)) 45%, transparent);
  }
  /* While dragging, every row dims but the one that takes the drop. */
  .panel.drag ul button:not(.over) {
    opacity: 0.45;
  }
  .panel.drag button.folder.over {
    background: color-mix(in srgb, var(--accent, var(--color-accent-fallback)) 40%, var(--color-surface));
    color: var(--color-text);
  }
  .lone {
    display: flex;
    flex: none;
  }
  .lone button {
    border: none;
    background: transparent;
  }
  .lone button:hover,
  .lone button.over {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  .folder.plain {
    padding-right: var(--space-3);
  }
  ul.grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(var(--library-tile), 1fr));
    align-content: start;
  }
  .grid li {
    min-width: 0;
  }
  ul.tight {
    grid-template-columns: repeat(auto-fill, minmax(calc(var(--library-tile) - var(--space-6)), 1fr));
  }
  .panel .grid button {
    flex-direction: column;
    align-items: stretch;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
  }
  .from {
    display: inline-flex;
    vertical-align: middle;
    margin-right: var(--space-2);
    color: var(--color-text-tertiary);
  }
  h3 {
    margin: 0;
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-bold);
    color: var(--color-text-secondary);
  }
  .add {
    width: var(--control-size);
    height: var(--control-size);
    display: grid;
    place-items: center;
    padding: 0;
    border-radius: var(--radius-pill);
    color: var(--color-text-secondary);
  }
  .empty {
    margin: 0;
    padding: 0 var(--space-3);
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  /* Each row takes the drop over its half of the gap around it, so a drag
     passing from row to row never falls between them and flashes. */
  .rows li button:not(.chevron) {
    position: relative;
  }
  .rows li button:not(.chevron)::after {
    content: "";
    position: absolute;
    inset: calc(var(--space-1) / -2);
  }
  /* A folder's contents sit one gap below it, like rows do below each other. */
  li > ul {
    margin-top: var(--space-1);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  button {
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
  button:hover {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  button.active {
    background: var(--color-surface-active);
    color: var(--color-text);
  }
  /* A drop target under dragged songs: lifted, never ringed. */
  button.over {
    background: var(--color-surface-active);
    color: var(--color-text);
  }
  .folder-row,
  li.play-host {
    position: relative;
  }
  /* The row stays lit with the pointer on its cover's play button. */
  .play-host:hover > button:not(.active, .over, .chevron) {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  .folder {
    padding-right: calc(var(--control-size) + var(--space-3));
  }
  .chevron {
    position: absolute;
    top: 50%;
    right: var(--space-2);
    width: var(--control-size);
    height: var(--control-size);
    padding: 0;
    display: grid;
    place-items: center;
    border-radius: var(--radius-pill);
    transform: translateY(-50%);
  }
  /* Collapsed rail: the same arrow, small, beside the tile (the flyout opens that way). */
  .caret {
    position: absolute;
    top: 50%;
    right: calc(var(--space-2) * -1);
    display: grid;
    place-items: center;
    transform: translateY(-50%) scale(0.7);
    color: var(--color-text-tertiary);
    pointer-events: none;
  }
  .chevron :global(svg) {
    transition: transform var(--duration-fast) var(--ease);
  }
  .chevron.open :global(svg) {
    transform: rotate(90deg);
  }
  /* Each level in is one step further right. */
  button.nested {
    padding-left: calc(var(--space-3) + var(--space-5) * var(--depth));
  }
  .glyph {
    flex: none;
    width: var(--art-sm);
    height: var(--art-sm);
    display: grid;
    place-items: center;
    border-radius: var(--radius-art);
    background: var(--color-surface-raised);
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
  .count {
    margin-left: auto;
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-regular);
    color: var(--color-text-tertiary);
  }
  .sub {
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-regular);
    color: var(--color-text-tertiary);
  }
  .panel.listOnly {
    padding: 0 var(--space-2) var(--space-5);
    background: none;
    border: none;
    border-radius: 0;
  }
  .listOnly .section {
    margin-top: 0;
  }
</style>
