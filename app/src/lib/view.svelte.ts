// View state: the only thing the UI keeps for itself. Which screen is open
// (for Search, what was searched and in which source; for an artist or
// release page, which one; for a playlist or folder, its ID), the back/forward
// history, the library panel's width and which right-hand panel shows.
// Saved locally so the app reopens where it was left.

import type { CoverLook } from "./coverlooks";
import type { Measure } from "./waveform";
import { CUSTOM_ACCENT, CUSTOM_MAIN, SURFACES, THEMES, type Surface, type Theme, type Tuning } from "./theme";
import type { SpecificQuery } from "./specific";
import type { SongSource } from "./search";
import type { ScreenId } from "./modules";
import type { ArtistKey, SearchSource, Site, ReleaseKind } from "./types";
import type { Sort } from "./find";
import type { AlbumShow, AlbumSort, ArtistSort, LibraryTab, LibraryStyle, PlaylistSort } from "./librarylists";
import type { Look } from "./layout";
import { arranged, DEFAULT_HIDDEN, type ColumnId, type ListKind } from "./columns";

/** The artist or release a page shows. The name is shown while it loads. */
export interface PageRef extends ArtistKey {
  name?: string | null;
  /** What the card that was clicked already showed, for the page's header
   * while the rest loads. */
  cover_url?: string | null;
  kind?: ReleaseKind | null;
  year?: number | null;
}

/** Screens that show one artist or release. */
const PAGES = ["artist", "release", "webplaylist"] as const;
function isPage(s: ScreenId | null): boolean {
  return PAGES.includes(s as (typeof PAGES)[number]);
}

const KEY = "strata.view";

/** The tabs of Clean up. */
export type ResolveTab = "fixes" | "copies" | "files" | "changed";

/** One place in the history; also where a queue was played from. */
export interface Place {
  screen: ScreenId;
  query?: string;
  source?: SearchSource;
  page?: PageRef;
  playlist?: PlaylistRef;
  folder?: PlaylistRef;
  auto?: PlaylistRef;
  battle?: PlaylistRef;
  /** The library was expanded over this screen, so Back opens it again. */
  expanded?: boolean;
}

/** The playlist the playlist screen shows. The name is shown while it loads. */
export interface PlaylistRef {
  id: number;
  name?: string | null;
}

/** How rounded covers, rows, panels and buttons are. */
export type Corners = "sharp" | "rounded" | "rounder";

interface Saved {
  corners?: Corners;
  /** "glass" was a theme before surfaces were their own setting. */
  theme?: Theme | "glass";
  surface?: Surface;
  /** Each surface's sliders, only those the user moved. */
  tuning?: Tuning;
  customMain?: string;
  /** null: the playing cover's color. */
  customAccent?: string | null;
  coverLook?: CoverLook;
  waveMeasure?: Measure;
  /** From before Edit layout decided this: every view had its own icon. */
  allTabs?: boolean;
  screen?: ScreenId;
  panelWidth?: number;
  /** The library panel on the left is hidden. */
  panelHidden?: boolean;
  /** The library panel shows only icons and covers. */
  panelRail?: boolean;
  /** The library takes the middle of the window. */
  libraryExpanded?: boolean;
  /** Width of the right-hand panel. */
  rightWidth?: number;
  nowPlaying?: boolean;
  query?: string;
  source?: SearchSource;
  page?: PageRef;
  playlist?: PlaylistRef;
  folder?: PlaylistRef;
  /** The auto playlist its screen shows. */
  auto?: PlaylistRef;
  /** The battle the battle screen shows (same ID-and-name shape). */
  battle?: PlaylistRef;
  /** Folders open in the library panel. */
  openFolders?: number[];
  wideWaveform?: boolean;
  /** Which list the library panel shows, and how its albums and artists
   *  are ordered and narrowed. */
  libraryTab?: LibraryTab;
  libraryStyle?: LibraryStyle;
  playlistSort?: PlaylistSort;
  albumSort?: AlbumSort;
  albumShow?: AlbumShow;
  artistSort?: ArtistSort;
  featuredArtists?: boolean;
  waveComments?: boolean;
  /** The bass visualizer's strip is showing. */
  bassStrip?: boolean;
  /** React to music follows the bass only, not the voice and highs. */
  bassOnly?: boolean;
  /** Full screen keeps its controls showing when left alone. */
  idleFade?: boolean;
  /** A SoundCloud song page's comments are hidden. */
  commentsHidden?: boolean;
  /** The Now Playing panel's lyrics are folded away. */
  lyricsHidden?: boolean;
  /** Recommended songs under playlists: switched off, or folded away. */
  recommendedOff?: boolean;
  recommendedFolded?: boolean;
  descriptionHidden?: boolean;
  /** Each list's sort: "songs", "playlist:<id>" or "folder:<id>". */
  sorts?: Record<string, Sort>;
  hiddenColumns?: Partial<Record<ListKind, ColumnId[]>>;
  /** Column widths the user dragged, in pixels, per kind of list. */
  columnWidths?: Partial<Record<ListKind, Partial<Record<ColumnId, number>>>>;
  /** The order the user dragged the columns into, per kind of list. */
  columnOrder?: Partial<Record<ListKind, ColumnId[]>>;
  /** Which sites the Songs pill (and Top's songs) show, any mix. */
  songSites?: SongSource[];
  /** Which sites the Artists, Albums and Playlists pills show. */
  cardSites?: Site[];
}

function load(): Saved {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? "{}") as Saved;
  } catch {
    return {};
  }
}

export class View {
  screen = $state<ScreenId | null>(null);
  /** What the Search screen shows. */
  query = $state("");
  source = $state<SearchSource>("songs");
  /** What the artist or release screen shows. */
  page = $state<PageRef | null>(null);
  /** What the playlist screen shows. */
  playlist = $state<PlaylistRef | null>(null);
  /** What the folder screen shows (a folder uses the same ID-and-name shape). */
  folder = $state<PlaylistRef | null>(null);
  /** What the auto playlist screen shows. */
  auto = $state<PlaylistRef | null>(null);
  /** What the battle screen shows. */
  battle = $state<PlaylistRef | null>(null);
  /** Folders open in the library panel; closed until opened. */
  openFolders = $state<number[]>([]);
  /** Search shows which playlists hold each song. Off until asked for. */
  /** The full-width waveform above the player bar. On until turned off. */
  wideWaveform = $state(true);
  libraryTab = $state<LibraryTab>("playlists");
  libraryStyle = $state<LibraryStyle>("list");
  playlistSort = $state<PlaylistSort>("name");
  albumSort = $state<AlbumSort>("added");
  albumShow = $state<AlbumShow>("albums");
  artistSort = $state<ArtistSort>("name");
  /** Artists who are only ever featured are listed too. */
  featuredArtists = $state(false);
  corners = $state<Corners>("rounded");
  /** The app's colors. */
  theme = $state<Theme>("dark");
  /** What its panels are made of. */
  surface = $state<Surface>("solid");
  tuning = $state.raw<Tuning>({});
  customMain = $state(CUSTOM_MAIN);
  customAccent = $state<string | null>(CUSTOM_ACCENT);
  /** How one song's cover turns into the next one's. */
  coverLook = $state<CoverLook>("fade");
  /** What the waveform's height stands for. */
  waveMeasure = $state<Measure>("level");
  /** The old "Top bar" setting, if one was picked; the layout takes it over once. */
  #allTabs: boolean | undefined;
  /** SoundCloud comments along that waveform. Off until turned on. */
  waveComments = $state(false);
  /** The bass visualizer's strip. Off until turned on. */
  bassStrip = $state(false);
  /** Off: voice and highs move React to music's glow and flash too. */
  bassOnly = $state(false);
  /** Full screen fades its controls when left alone. */
  idleFade = $state(true);
  /** The comments on a SoundCloud song's page are hidden (kept across songs and restarts). */
  commentsHidden = $state(false);
  /** The Now Playing panel's lyrics are folded away (kept across songs and restarts). */
  lyricsHidden = $state(false);
  recommendedOff = $state(false);
  recommendedFolded = $state(false);
  /** The screens that exist now (modules that are on), as Shell last settled them. */
  available = $state<ScreenId[]>([]);
  descriptionHidden = $state(false);
  panelWidth = $state<number | null>(null);
  /** The library panel is collapsed away; remembered across restarts. */
  panelHidden = $state(false);
  /** The panel shrunk to a narrow rail of icons and covers. */
  panelRail = $state(false);
  /** The library takes the middle of the window; leaving for any page ends it. */
  libraryExpanded = $state(false);
  /** The album and artist picked in the expanded view, kept while away. */
  expandedPick = $state<{ albums: string | null; artists: string | null }>({ albums: null, artists: null });
  /** Width of the right-hand panel (Now Playing or the queue); null is its default. */
  rightWidth = $state<number | null>(null);
  /** Each list's sort, by "songs", "playlist:<id>" or "folder:<id>"; absent is the list's own order. */
  sorts = $state<Record<string, Sort>>({});
  /** Song-list columns the user turned off, per kind of list (lib/columns). */
  hiddenColumns = $state<Partial<Record<ListKind, ColumnId[]>>>({});
  columnWidths = $state<Partial<Record<ListKind, Partial<Record<ColumnId, number>>>>>({});
  columnOrder = $state<Partial<Record<ListKind, ColumnId[]>>>({});
  songSites = $state<SongSource[]>(["songs"]);
  cardSites = $state<Site[]>(["youtube", "soundcloud"]);
  /** The now-playing panel; stays hidden after a restart once hidden. */
  nowPlaying = $state(true);
  /** The full-screen Now Playing view. Never remembered:
   *  the app always starts in its normal layout. */
  fullScreen = $state(false);
  /** The mini full view: Now Playing's full view inside the middle panel.
   *  Never remembered, and any navigation leaves it. */
  miniFull = $state(false);
  /** The queue panel, which takes the now-playing panel's place while open. */
  queueOpen = $state(false);
  /** Goes up by one for each "Locate playing song", so long lists can
   *  scroll the playing song into view (Songs draws only the rows in view). */
  locating = $state(0);
  /** Songs picked for "Organize files" in the song menu (not saved). */
  organizeSongs = $state<number[] | null>(null);
  /** Settings should open at its Organizing part, which starts over (not saved). */
  showOrganize = $state(false);
  /** The open tab of Clean up; null lets the page choose (not saved). */
  resolveTab = $state<ResolveTab | null>(null);
  /** A song to scroll to and light up when the playlist screen opens (not saved). */
  focusTrack = $state<number | null>(null);
  #back: Place[] = [];
  #forward: Place[] = [];
  canBack = $state(false);
  canForward = $state(false);
  /** How far down the open page is scrolled; set by the shell, which can see it. */
  measure: (() => number) | null = null;
  /** How far down each place in the history was left. */
  #scrolled = new WeakMap<Place, number>();
  /** The same for the page under the mini full view. */
  #underMini = 0;
  /** Where the page just shown should be scrolled to. */
  arrived = $state.raw<{ top: number } | null>(null);

  constructor() {
    const saved = load();
    // Credits, Find duplicates and Library check became part of Clean up, and
    // Organize files part of Settings.
    const was = saved.screen as string | undefined;
    if (was === "duplicates") this.resolveTab = "copies";
    if (was === "check") this.resolveTab = "files";
    if (was === "organize") this.settingsSection = "library";
    this.screen = was === "credits" || was === "duplicates" || was === "check" ? "resolve" : was === "organize" ? "settings" : (saved.screen ?? null);
    this.panelWidth = saved.panelWidth ?? null;
    this.panelHidden = saved.panelHidden ?? false;
    this.panelRail = saved.panelRail ?? false;
    this.libraryExpanded = saved.libraryExpanded ?? false;
    this.rightWidth = saved.rightWidth ?? null;
    this.nowPlaying = saved.nowPlaying ?? true;
    this.query = saved.query ?? "";
    this.source = saved.source ?? "top";
    this.page = saved.page ?? null;
    this.playlist = saved.playlist ?? null;
    this.folder = saved.folder ?? null;
    this.auto = saved.auto ?? null;
    this.battle = saved.battle ?? null;
    this.openFolders = saved.openFolders ?? [];
    this.wideWaveform = saved.wideWaveform ?? true;
    this.libraryTab = saved.libraryTab ?? "playlists";
    this.libraryStyle = saved.libraryStyle ?? "list";
    this.playlistSort = saved.playlistSort ?? "name";
    this.albumSort = saved.albumSort ?? "added";
    this.albumShow = saved.albumShow ?? "albums";
    this.artistSort = saved.artistSort ?? "name";
    this.featuredArtists = saved.featuredArtists ?? false;
    this.corners = saved.corners ?? "rounded";
    const theme = saved.theme === "glass" ? "dark" : saved.theme;
    this.theme = THEMES.some((t) => t.value === theme) ? (theme as Theme) : "dark";
    const surface = saved.surface ?? (saved.theme === "glass" ? "frosted" : "solid");
    this.surface = SURFACES.some((s) => s.value === surface) ? surface : "solid";
    this.tuning = saved.tuning ?? {};
    this.customMain = saved.customMain ?? CUSTOM_MAIN;
    this.customAccent = saved.customAccent === undefined ? CUSTOM_ACCENT : saved.customAccent;
    this.coverLook = saved.coverLook ?? "fade";
    this.waveMeasure = saved.waveMeasure ?? "level";
    this.#allTabs = saved.allTabs;
    this.waveComments = saved.waveComments ?? false;
    this.bassStrip = saved.bassStrip ?? false;
    this.bassOnly = saved.bassOnly ?? false;
    this.idleFade = saved.idleFade ?? true;
    this.commentsHidden = saved.commentsHidden ?? false;
    this.lyricsHidden = saved.lyricsHidden ?? false;
    this.recommendedOff = saved.recommendedOff ?? false;
    this.recommendedFolded = saved.recommendedFolded ?? false;
    this.descriptionHidden = saved.descriptionHidden ?? false;
    this.sorts = saved.sorts ?? {};
    this.hiddenColumns = saved.hiddenColumns ?? {};
    this.columnWidths = saved.columnWidths ?? {};
    this.columnOrder = saved.columnOrder ?? {};
    this.songSites = saved.songSites?.length ? saved.songSites : ["songs"];
    this.cardSites = saved.cardSites?.length ? saved.cardSites : ["youtube", "soundcloud"];
  }

  /** A list's sort, or null for its own order. */
  sortOf(list: string): Sort | null {
    return this.sorts[list] ?? null;
  }

  /** Remembers a list's sort; null goes back to its own order. */
  setSort(list: string, sort: Sort | null) {
    const next = { ...this.sorts };
    if (sort) next[list] = sort;
    else delete next[list];
    this.sorts = next;
    this.#save();
  }

  /** The columns of a kind of song list that are turned off. */
  hiddenOf(kind: ListKind): readonly ColumnId[] {
    return this.hiddenColumns[kind] ?? DEFAULT_HIDDEN[kind];
  }

  /** Shows or hides one column of a kind of song list; remembered. */
  setColumn(kind: ListKind, id: ColumnId, shown: boolean) {
    const rest = this.hiddenOf(kind).filter((c) => c !== id);
    this.hiddenColumns = { ...this.hiddenColumns, [kind]: shown ? rest : [...rest, id] };
    this.#save();
  }

  /** Turns one site of the Songs pill on or off; one always stays on. */
  toggleSongSite(site: SongSource) {
    const on = this.songSites.includes(site);
    if (on && this.songSites.length === 1) return;
    const order: SongSource[] = ["songs", "videos", "soundcloud"];
    const next = on ? this.songSites.filter((s) => s !== site) : [...this.songSites, site];
    this.songSites = order.filter((s) => next.includes(s));
    this.#save();
  }

  /** Turns one site of the Artists, Albums and Playlists pills on or off; one always stays on. */
  toggleCardSite(site: Site) {
    const on = this.cardSites.includes(site);
    if (on && this.cardSites.length === 1) return;
    const next = on ? this.cardSites.filter((s) => s !== site) : [...this.cardSites, site];
    this.cardSites = (["youtube", "soundcloud"] as Site[]).filter((s) => next.includes(s));
    this.#save();
  }

  /** The widths dragged for a kind of song list. */
  widthsOf(kind: ListKind): Partial<Record<ColumnId, number>> {
    return this.columnWidths[kind] ?? {};
  }

  /** Remembers one column's dragged width; null goes back to its default. */
  setColumnWidth(kind: ListKind, id: ColumnId, px: number | null) {
    const next = { ...this.widthsOf(kind) };
    if (px == null) delete next[id];
    else next[id] = px;
    this.columnWidths = { ...this.columnWidths, [kind]: next };
    this.#save();
  }

  /** The columns of a kind of list in the order shown (all it can have). */
  orderOf(kind: ListKind): ColumnId[] {
    return arranged(kind, this.columnOrder[kind]);
  }

  /** Where a column sits in the order: its place in the row's grid. */
  rank(kind: ListKind, id: ColumnId): number {
    return this.orderOf(kind).indexOf(id) + 1;
  }

  /** Moves a column so it sits just before `before` (null: at the end). */
  moveColumn(kind: ListKind, id: ColumnId, before: ColumnId | null) {
    if (id === before) return;
    const rest = this.orderOf(kind).filter((c) => c !== id);
    const at = before == null ? rest.length : rest.indexOf(before);
    rest.splice(at < 0 ? rest.length : at, 0, id);
    this.columnOrder = { ...this.columnOrder, [kind]: rest };
    this.#save();
  }

  setDescriptionHidden(hidden: boolean) {
    this.descriptionHidden = hidden;
    this.#save();
  }

  setCommentsHidden(hidden: boolean) {
    this.commentsHidden = hidden;
    this.#save();
  }

  setLibraryTab(tab: LibraryTab) {
    this.libraryTab = tab;
    this.#save();
  }

  /** Changes how the panel's albums or artists are listed; remembered. */
  setLibraryList(change: Partial<Pick<View, "albumSort" | "albumShow" | "artistSort" | "featuredArtists" | "libraryStyle" | "playlistSort">>) {
    Object.assign(this, change);
    this.#save();
  }

  setBassStrip(on: boolean) {
    this.bassStrip = on;
    this.#save();
  }

  setBassOnly(on: boolean) {
    this.bassOnly = on;
    this.#save();
  }

  setWideWaveform(on: boolean) {
    this.wideWaveform = on;
    this.#save();
  }

  setRecommended(on: boolean) {
    this.recommendedOff = !on;
    this.#save();
  }

  setRecommendedFolded(folded: boolean) {
    this.recommendedFolded = folded;
    this.#save();
  }

  setWaveComments(on: boolean) {
    this.waveComments = on;
    this.#save();
  }

  setCorners(corners: Corners) {
    this.corners = corners;
    this.#save();
  }

  setCoverLook(look: CoverLook) {
    this.coverLook = look;
    this.#save();
  }

  setWaveMeasure(measure: Measure) {
    this.waveMeasure = measure;
    this.#save();
  }

  /** What the old "Top bar" setting asked for. Answers once. */
  takeTopPages(): "all" | "main" | null {
    if (this.#allTabs === undefined) return null;
    const asked = this.#allTabs ? "all" : "main";
    this.#allTabs = undefined;
    this.#save();
    return asked;
  }

  setTheme(theme: Theme) {
    this.theme = theme;
    this.#save();
  }

  setSurface(surface: Surface) {
    this.surface = surface;
    this.#save();
  }

  /** Moves one slider of a surface; null puts them all back where they start. */
  tune(surface: Surface, id: string | null, value = 0) {
    const { [surface]: was, ...rest } = this.tuning;
    this.tuning = id == null ? rest : { ...rest, [surface]: { ...was, [id]: value } };
    this.#save();
  }

  setCustomMain(color: string) {
    this.customMain = color;
    this.#save();
  }

  /** null: the playing cover's color. */
  setCustomAccent(color: string | null) {
    this.customAccent = color;
    this.#save();
  }

  setIdleFade(on: boolean) {
    this.idleFade = on;
    this.#save();
  }

  /** Makes sure the open screen exists; falls back to the first one that does. */
  settle(available: readonly ScreenId[]) {
    this.available = [...available];
    const keep = (p: Place) => available.includes(p.screen);
    this.#back = this.#back.filter(keep);
    this.#forward = this.#forward.filter(keep);
    const searchGone = this.screen === "search" && !this.query;
    const pageGone = isPage(this.screen) && !this.page;
    const playlistGone = this.screen === "playlist" && !this.playlist;
    const folderGone = this.screen === "folder" && !this.folder;
    const autoGone = this.screen === "autoplaylist" && !this.auto;
    const battleGone = this.screen === "battle" && !this.battle;
    if (
      !this.screen ||
      !available.includes(this.screen) ||
      searchGone ||
      pageGone ||
      playlistGone ||
      folderGone ||
      autoGone ||
      battleGone
    ) {
      this.screen = available[0] ?? null;
    }
    this.#sync();
  }

  /** Where the view is now, as a place to come back to. */
  here(): Place | null {
    const here = this.#here();
    if (here) delete here.expanded;
    return here;
  }

  /** Opens a place (a step in the history), unless it's open already. */
  goTo(p: Place) {
    const here = this.#here();
    if (here && JSON.stringify(here) === JSON.stringify(p)) return this.setMiniFull(false);
    this.#leave();
    this.#show(p);
    this.#sync();
  }

  /** Remembers where the user is before a step elsewhere, which also shrinks
   *  an expanded library so the new screen shows. */
  #leave() {
    this.#remember(this.#back);
    this.#forward = [];
    this.libraryExpanded = false;
    this.arrived = { top: 0 };
  }

  #remember(into: Place[]) {
    const here = this.#here();
    if (!here) return;
    this.#scrolled.set(here, this.miniFull ? this.#underMini : (this.measure?.() ?? 0));
    into.push(here);
  }

  #here(): Place | null {
    const at = this.#screenPlace();
    return at && this.libraryExpanded ? { ...at, expanded: true } : at;
  }

  #screenPlace(): Place | null {
    if (!this.screen) return null;
    if (this.screen === "search") return { screen: "search", query: this.query, source: this.source };
    if (isPage(this.screen) && this.page) return { screen: this.screen, page: this.page };
    if (this.screen === "playlist" && this.playlist) return { screen: "playlist", playlist: this.playlist };
    if (this.screen === "folder" && this.folder) return { screen: "folder", folder: this.folder };
    if (this.screen === "autoplaylist" && this.auto) return { screen: "autoplaylist", auto: this.auto };
    if (this.screen === "battle" && this.battle) return { screen: "battle", battle: this.battle };
    return { screen: this.screen };
  }

  #show(p: Place) {
    this.screen = p.screen;
    if (p.screen === "search") {
      this.query = p.query ?? "";
      this.source = p.source ?? "songs";
    }
    if (p.page) this.page = p.page;
    if (p.playlist) this.playlist = p.playlist;
    if (p.folder) this.folder = p.folder;
    if (p.auto) this.auto = p.auto;
    if (p.battle) this.battle = p.battle;
    this.libraryExpanded = p.expanded ?? false;
  }

  /** Opens a battle (a step in the history). */
  openBattle(b: PlaylistRef) {
    if (this.screen === "battle" && this.battle?.id === b.id && !this.libraryExpanded) return this.setMiniFull(false);
    this.#leave();
    this.screen = "battle";
    this.battle = { id: b.id, name: b.name ?? null };
    this.#sync();
  }

  /** Leaves the battle screen: back where it was started from, and the
   *  battle leaves the history (it's picked up from where it began). */
  leaveBattle(fallback: ScreenId) {
    const keep = (p: Place) => p.screen !== "battle";
    this.#back = this.#back.filter(keep);
    this.#forward = this.#forward.filter(keep);
    if (this.screen === "battle") {
      const prev = this.#back.pop();
      if (prev) this.#show(prev);
      else this.screen = fallback;
    }
    this.battle = null;
    this.#sync();
  }

  /** Opens an auto playlist (a step in the history). */
  openAuto(a: PlaylistRef) {
    if (this.screen === "autoplaylist" && this.auto?.id === a.id && !this.libraryExpanded) return this.setMiniFull(false);
    this.#leave();
    this.screen = "autoplaylist";
    this.auto = { id: a.id, name: a.name ?? null };
    this.#sync();
  }

  /** Forgets a deleted auto playlist, as `forgetPlaylist` does for playlists. */
  forgetAuto(id: number, fallback: ScreenId) {
    const keep = (p: Place) => !(p.screen === "autoplaylist" && p.auto?.id === id);
    this.#back = this.#back.filter(keep);
    this.#forward = this.#forward.filter(keep);
    if (this.screen === "autoplaylist" && this.auto?.id === id) {
      const prev = this.#back.pop();
      if (prev) this.#show(prev);
      else this.screen = fallback;
      if (this.screen !== "autoplaylist") this.auto = null;
    }
    this.#sync();
  }

  /** Keeps the shown name current after a rename. */
  renameAuto(id: number, name: string) {
    const fix = (p: PlaylistRef | null | undefined) => {
      if (p?.id === id) p.name = name;
    };
    fix(this.auto);
    for (const p of [...this.#back, ...this.#forward]) fix(p.auto);
    this.#save();
  }

  /** Opens a folder of playlists (a step in the history). */
  openFolder(f: PlaylistRef) {
    if (this.screen === "folder" && this.folder?.id === f.id && !this.libraryExpanded) return this.setMiniFull(false);
    this.#leave();
    this.screen = "folder";
    this.folder = { id: f.id, name: f.name ?? null };
    this.#sync();
  }

  /** Forgets a deleted folder, as `forgetPlaylist` does for playlists. */
  forgetFolder(id: number, fallback: ScreenId) {
    const keep = (p: Place) => !(p.screen === "folder" && p.folder?.id === id);
    this.#back = this.#back.filter(keep);
    this.#forward = this.#forward.filter(keep);
    this.openFolders = this.openFolders.filter((f) => f !== id);
    if (this.screen === "folder" && this.folder?.id === id) {
      const prev = this.#back.pop();
      if (prev) this.#show(prev);
      else this.screen = fallback;
      if (this.screen !== "folder") this.folder = null;
    }
    this.#sync();
  }

  /** Keeps a folder's shown name current after a rename. */
  renameFolder(id: number, name: string) {
    const fix = (p: PlaylistRef | null | undefined) => {
      if (p?.id === id) p.name = name;
    };
    fix(this.folder);
    for (const p of [...this.#back, ...this.#forward]) fix(p.folder);
    this.#save();
  }

  /** Opens or closes a folder in the library panel; remembered. */
  setFolderOpen(id: number, open: boolean) {
    const rest = this.openFolders.filter((f) => f !== id);
    this.openFolders = open ? [...rest, id] : rest;
    this.#save();
  }

  /** Opens a playlist (a step in the history). */
  openPlaylist(p: PlaylistRef, at?: number) {
    // A song to scroll to and light up there.
    if (at != null) this.focusTrack = at;
    if (this.screen === "playlist" && this.playlist?.id === p.id && !this.libraryExpanded) return this.setMiniFull(false);
    this.#leave();
    this.screen = "playlist";
    this.playlist = { id: p.id, name: p.name ?? null };
    this.#sync();
  }

  /**
   * Forgets a deleted playlist: it leaves the history, and if it's open the
   * view steps back (or to `fallback` when there's nothing to go back to).
   */
  forgetPlaylist(id: number, fallback: ScreenId) {
    const keep = (p: Place) => !(p.screen === "playlist" && p.playlist?.id === id);
    this.#back = this.#back.filter(keep);
    this.#forward = this.#forward.filter(keep);
    if (this.screen === "playlist" && this.playlist?.id === id) {
      const prev = this.#back.pop();
      if (prev) this.#show(prev);
      else this.screen = fallback;
      if (this.screen !== "playlist") this.playlist = null;
    }
    this.#sync();
  }

  /** Keeps the shown name current after a rename. */
  renamePlaylist(id: number, name: string) {
    const fix = (p: PlaylistRef | null | undefined) => {
      if (p?.id === id) p.name = name;
    };
    fix(this.playlist);
    for (const p of [...this.#back, ...this.#forward]) fix(p.playlist);
    this.#save();
  }

  /** Opens an artist's page (a step in the history). */
  openArtist(a: PageRef) {
    this.#open("artist", a);
  }

  /** Shows another source of the same artist (the source row):
   *  the page changes in place, without a step in the history. */
  swapArtist(a: PageRef) {
    if (this.screen !== "artist") return;
    this.page = { site: a.site, id: a.id, name: a.name ?? null };
    this.#save();
  }

  /** Opens an album, EP or single. */
  openRelease(r: PageRef) {
    this.#open("release", r);
  }

  /** Opens a community playlist from YouTube Music or SoundCloud. */
  openWebPlaylist(p: PageRef) {
    this.#open("webplaylist", p);
  }

  #open(screen: "artist" | "release" | "webplaylist", p: PageRef) {
    if (this.screen === screen && this.page?.site === p.site && this.page.id === p.id && !this.libraryExpanded) return this.setMiniFull(false);
    this.#leave();
    this.screen = screen;
    this.page = { site: p.site, id: p.id, name: p.name ?? null };
    this.#sync();
  }

  /** Opens organizing in Settings, for the picked songs or (none) the whole library. */
  openOrganize(ids: number[] | null) {
    this.organizeSongs = ids?.length ? [...ids] : null;
    this.showOrganize = true;
    this.settingsSection = "library";
    this.go("settings");
  }

  /** The section Settings shows, kept while the app is open. */
  settingsSection = $state("playback");

  /** Settings should open at its Sound part. */
  showSound = false;

  openSound() {
    this.showSound = true;
    this.go("settings");
  }

  /** Opens Clean up on one of its tabs. */
  openResolve(tab: ResolveTab) {
    this.resolveTab = tab;
    this.go("resolve");
  }

  go(id: ScreenId) {
    if (id === this.screen && !this.libraryExpanded) return this.setMiniFull(false);
    this.#leave();
    this.screen = id;
    this.#sync();
  }

  /**
   * Opens Search for this query. While typing on the Search screen the entry
   * is updated in place, so Back doesn't step through every keystroke.
   */
  search(query: string, opts: { replace?: boolean } = {}) {
    const q = query.trim();
    if (!q) return;
    if (this.screen === "search" && !this.libraryExpanded && (opts.replace || q === this.query)) {
      this.query = q;
      this.#sync();
      return;
    }
    this.#leave();
    this.screen = "search";
    this.query = q;
    this.#sync();
  }

  /** The advanced search last asked for, shown on the Search
   *  screen's "specific" source. Not kept between runs. */
  advanced = $state<SpecificQuery | null>(null);
  /** Whether the advanced search dropdown under the search box is open. */
  advancedOpen = $state(false);

  /** Opens or closes the advanced search dropdown. */
  toggleAdvanced(open = !this.advancedOpen) {
    this.advancedOpen = open;
  }

  /** Runs an advanced search: the Search screen shows its songs. */
  runAdvanced(q: SpecificQuery) {
    this.advanced = { ...q, sources: q.sources ? [...q.sources] : undefined };
    this.advancedOpen = false;
    if (this.screen !== "search" || this.libraryExpanded) {
      this.#leave();
      this.screen = "search";
    }
    this.source = "specific";
    this.#sync();
  }

  /** Switches the source on the Search screen; not a history step of its own. */
  setSource(s: SearchSource) {
    this.source = s;
    this.#save();
  }

  back() {
    const prev = this.#back.pop();
    if (!prev) return;
    this.#remember(this.#forward);
    this.#show(prev);
    this.arrived = { top: this.#scrolled.get(prev) ?? 0 };
    this.#sync();
  }

  forward() {
    const next = this.#forward.pop();
    if (!next) return;
    this.#remember(this.#back);
    this.#show(next);
    this.arrived = { top: this.#scrolled.get(next) ?? 0 };
    this.#sync();
  }

  /** The panels and strips showing, for a saved layout. */
  look(): Look {
    return {
      panelHidden: this.panelHidden,
      panelRail: this.panelRail,
      panelWidth: this.panelWidth,
      nowPlaying: this.nowPlaying,
      rightWidth: this.rightWidth,
      wideWaveform: this.wideWaveform,
      bassStrip: this.bassStrip,
    };
  }

  setLook(look: Look) {
    Object.assign(this, look);
    this.#save();
  }

  setPanelWidth(w: number) {
    this.panelWidth = Math.round(w);
    this.#save();
  }

  setPanelHidden(hidden: boolean) {
    if (hidden) this.libraryExpanded = false;
    this.panelHidden = hidden;
    this.#save();
  }

  /** Sets the right panel's width; null goes back to its default. */
  setRightWidth(w: number | null) {
    this.rightWidth = w == null ? null : Math.round(w);
    this.#save();
  }

  setPanelRail(rail: boolean) {
    this.panelRail = rail;
    this.#save();
  }

  setLibraryExpanded(on: boolean) {
    if (on === this.libraryExpanded) return;
    this.libraryExpanded = on;
    this.#save();
  }

  /** Goes to a page that shows inside the expanded library (a playlist, on its
   *  Playlists tab), so the library stays open over it. */
  stayExpanded(how: () => void) {
    const before = JSON.stringify(this.here());
    const steps = this.#back.length;
    how();
    // Picking what's already shown isn't a step for Back to undo.
    if (JSON.stringify(this.here()) === before) this.#back.length = steps;
    this.libraryExpanded = true;
    this.#sync();
  }

  setFullScreen(on: boolean) {
    // The mini view stays underneath, so leaving full screen comes back to it.
    this.fullScreen = on;
  }

  setMiniFull(on: boolean) {
    if (on === this.miniFull) return;
    // The page under the mini view is redrawn when it closes.
    if (on) this.#underMini = this.measure?.() ?? 0;
    else this.arrived = { top: this.#underMini };
    this.miniFull = on;
  }

  setNowPlaying(open: boolean) {
    this.nowPlaying = open;
    if (open) this.queueOpen = false;
    this.#save();
  }

  toggleQueue() {
    this.queueOpen = !this.queueOpen;
  }

  /** The queue's own X: the side closes, instead of Now Playing coming up in
   *  its place. The full views keep what was there under them. */
  closeQueue() {
    this.queueOpen = false;
    if (!this.miniFull && !this.fullScreen) this.setNowPlaying(false);
  }

  setLyricsHidden(hidden: boolean) {
    this.lyricsHidden = hidden;
    this.#save();
  }

  #sync() {
    this.miniFull = false;
    this.canBack = this.#back.length > 0;
    this.canForward = this.#forward.length > 0;
    this.#save();
  }

  #save() {
    const saved: Saved = {
      screen: this.screen ?? undefined,
      panelWidth: this.panelWidth ?? undefined,
      panelHidden: this.panelHidden || undefined,
      panelRail: this.panelRail || undefined,
      libraryExpanded: this.libraryExpanded || undefined,
      rightWidth: this.rightWidth ?? undefined,
      nowPlaying: this.nowPlaying,
      query: this.query || undefined,
      source: this.source,
      page: this.page ?? undefined,
      playlist: this.playlist ?? undefined,
      folder: this.folder ?? undefined,
      auto: this.auto ?? undefined,
      battle: this.battle ?? undefined,
      openFolders: this.openFolders.length ? this.openFolders : undefined,
      wideWaveform: this.wideWaveform,
      libraryTab: this.libraryTab === "playlists" ? undefined : this.libraryTab,
      libraryStyle: this.libraryStyle === "list" ? undefined : this.libraryStyle,
      playlistSort: this.playlistSort === "name" ? undefined : this.playlistSort,
      albumSort: this.albumSort === "added" ? undefined : this.albumSort,
      albumShow: this.albumShow === "albums" ? undefined : this.albumShow,
      artistSort: this.artistSort === "name" ? undefined : this.artistSort,
      featuredArtists: this.featuredArtists || undefined,
      waveComments: this.waveComments || undefined,
      corners: this.corners === "rounded" ? undefined : this.corners,
      theme: this.theme === "dark" ? undefined : this.theme,
      surface: this.surface === "solid" ? undefined : this.surface,
      tuning: Object.keys(this.tuning).length ? this.tuning : undefined,
      customMain: this.customMain === CUSTOM_MAIN ? undefined : this.customMain,
      customAccent: this.customAccent === CUSTOM_ACCENT ? undefined : this.customAccent,
      coverLook: this.coverLook === "fade" ? undefined : this.coverLook,
      waveMeasure: this.waveMeasure === "level" ? undefined : this.waveMeasure,
      allTabs: this.#allTabs,
      bassStrip: this.bassStrip || undefined,
      bassOnly: this.bassOnly || undefined,
      idleFade: this.idleFade,
      commentsHidden: this.commentsHidden || undefined,
      lyricsHidden: this.lyricsHidden || undefined,
      recommendedOff: this.recommendedOff || undefined,
      recommendedFolded: this.recommendedFolded || undefined,
      descriptionHidden: this.descriptionHidden || undefined,
      sorts: Object.keys(this.sorts).length ? this.sorts : undefined,
      hiddenColumns: Object.keys(this.hiddenColumns).length ? this.hiddenColumns : undefined,
      columnWidths: Object.keys(this.columnWidths).length ? this.columnWidths : undefined,
      columnOrder: Object.keys(this.columnOrder).length ? this.columnOrder : undefined,
      cardSites: this.cardSites.length === 2 ? undefined : this.cardSites,
      songSites: this.songSites.length === 1 && this.songSites[0] === "songs" ? undefined : this.songSites,
    };
    try {
      localStorage.setItem(KEY, JSON.stringify(saved));
    } catch {
      /* storage full or blocked: view state is a nicety */
    }
  }
}
