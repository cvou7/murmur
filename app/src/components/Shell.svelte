<script lang="ts">
  import RowMenu, { checklists } from "./RowMenu.svelte";
  import { EntityMenus, provideMenus } from "../lib/entitymenu.svelte";
  import { rawOf } from "../lib/plainerror";
  import { restoreScroll, scrollerOf } from "../lib/scrollback";
  import AdvancedPanel from "./AdvancedPanel.svelte";
  import { linkIntent, isPlaylistLink } from "../lib/linkintent.svelte";
  // The Spotify-classic shell: top bar, "Your library" panel, main content,
  // and with the playback module on, the now-playing panel (or the queue) on
  // the right and the player bar across the bottom. With playback off none
  // of those are drawn at all.
  import { onMount, tick, untrack } from "svelte";
  import { isTauri } from "@tauri-apps/api/core";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { availableScreens, isOn, panelScreens } from "../lib/modules";
  import { shownOrder } from "../lib/shownorder";
  import { hasFile } from "../lib/track";
  import { Library, provideLibrary } from "../lib/library.svelte";
  import { Playlists, providePlaylists } from "../lib/playlists.svelte";
  import { Undo } from "../lib/undo.svelte";
  import { Later, provideLater } from "../lib/later.svelte";
  import { Player, itemCover, providePlayer } from "../lib/player.svelte";
  import { Ratings, provideRatings } from "../lib/ratings.svelte";
  import { Highlights, provideHighlights } from "../lib/highlights.svelte";
  import { Privacy, providePrivacy } from "../lib/privacy.svelte";
  import { Scrobbling, provideScrobbling } from "../lib/scrobbling.svelte";
  import { DiscordPresence, provideDiscordPresence } from "../lib/discordpresence.svelte";
  import { Reactor, provideReact } from "../lib/react.svelte";
  import { SoundStore, provideSound } from "../lib/sound.svelte";
  import { keyAction, SEEK_STEP } from "../lib/keys";
  import { listenMediaKeys, mediaInfo, updateMedia } from "../lib/media";
  import type { View } from "../lib/view.svelte";
  import TopBar from "./TopBar.svelte";
  import Tour from "./Tour.svelte";
  import { offerTour, tour } from "../lib/tour.svelte";
  import LibraryExpanded from "./LibraryExpanded.svelte";
  import TopTabs from "./TopTabs.svelte";
  import LibraryPanel from "./LibraryPanel.svelte";
  import PlayerBar from "./PlayerBar.svelte";
  import NowPlaying from "./NowPlaying.svelte";
  import FullScreen from "./FullScreen.svelte";
  import { provideGlass } from "../lib/glass";
  import { useAppearance } from "../lib/appearance.svelte";
  import { isGlass, tuned } from "../lib/theme";
  import { watchSheets, type Sheet } from "../lib/backdrop";
  import GlassBackdrop from "./GlassBackdrop.svelte";
  import StickyGlass from "./StickyGlass.svelte";
  import { LyricsStore, provideLyrics } from "../lib/lyrics.svelte";
  import { VideoStore, provideVideos } from "../lib/videos.svelte";
  import { SongCreditsStore, provideSongCredits } from "../lib/songcredits.svelte";
  import QueuePanel from "./QueuePanel.svelte";
  import Waveform from "./Waveform.svelte";
  import { typing } from "../lib/selection.svelte";
  import ShortcutsSheet from "./ShortcutsSheet.svelte";
  import BassStrip from "./BassStrip.svelte";
  import Songs from "../screens/Songs.svelte";
  import Downloads from "../screens/Downloads.svelte";
  import Search from "../screens/Search.svelte";
  import Settings from "../screens/Settings.svelte";
  import Artist from "../screens/Artist.svelte";
  import Release from "../screens/Release.svelte";
  import WebPlaylist from "../screens/WebPlaylist.svelte";
  import Playlist from "../screens/Playlist.svelte";
  import Folder from "../screens/Folder.svelte";
  import AutoPlaylistScreen from "../screens/AutoPlaylist.svelte";
  import { AutoPlaylists, provideAutoPlaylists } from "../lib/autoplaylists.svelte";
  import LaterScreen from "../screens/Later.svelte";
  import HistoryScreen from "../screens/History.svelte";
  import StatsScreen from "../screens/Stats.svelte";
  import DiscoverScreen from "../screens/Discover.svelte";
  import { startMix } from "../lib/discovery.svelte";
  import ResolveScreen from "../screens/Resolve.svelte";
  import { Resolve } from "../lib/resolve.svelte";
  import { Duplicates } from "../lib/duplicates.svelte";
  import ImportScreen from "../screens/Import.svelte";
  import { Credits, provideCredits } from "../lib/credits.svelte";
  import { Artists, provideArtists } from "../lib/artists.svelte";
  import { get } from "../lib/api";
  import { BrowserAdds } from "../lib/browseradds";
  import { carriesFiles, importFiles, importedMessage, musicFiles } from "../lib/filedrop";
  import PlayerError from "./PlayerError.svelte";
  import { looksLikeLink, songSpec, soundcloudAlbum, soundcloudOwner, soundcloudSong } from "../lib/pages";
  import { copySitePlaylist, playThrough, readAll, sitePlaylistOf } from "../lib/sitecopy";
  import { siteKey, type SiteDetails } from "../lib/playlists.svelte";
  import type { ArtistKey, LinkedPage, PlaylistSummary, QueueItem, SitePlaylist, Track, WebPlaylist as WebPlaylistData } from "../lib/types";
  import { songPage } from "../lib/songpage";
  import DownloadPrompt from "./DownloadPrompt.svelte";
  import SameSongPrompt from "./SameSongPrompt.svelte";
  import SongInfo from "./SongInfo.svelte";
  import AddProducer from "./AddProducer.svelte";
  import LookUpMetadata from "./LookUpMetadata.svelte";
  import FindCopy from "./FindCopy.svelte";
  import { Metadata, provideMetadata } from "../lib/metadata.svelte";
  import EditLyrics from "./EditLyrics.svelte";
  import SharePlaylist from "./SharePlaylist.svelte";
  import JoinPlaylist from "./JoinPlaylist.svelte";
  import { provideShared, Shared } from "../lib/shared.svelte";
  import ShareLyrics from "./ShareLyrics.svelte";
  import LookUpLyrics from "./LookUpLyrics.svelte";
  import TranslationDownload from "./TranslationDownload.svelte";
  import EditTags from "./EditTags.svelte";
  import { TagEditor } from "../lib/tageditor.svelte";
  import DownloadActivity from "./DownloadActivity.svelte";
  import TimingActivity from "./TimingActivity.svelte";
  import Toast from "./Toast.svelte";
  import RatePopover from "./RatePopover.svelte";
  import BattleStart from "./BattleStart.svelte";
  import CommandPalette from "./CommandPalette.svelte";
  import { Palette } from "../lib/palettestore.svelte";
  import Battle from "../screens/Battle.svelte";
  import { Battles, provideBattles } from "../lib/battle.svelte";
  import { locateTarget, revealPlaying } from "../lib/locate";
  import { libraryGo } from "../lib/goto";
  import { fitBox, isOut, isCard, piecesIn, stacks, type Box, type CardId, type FloatId, type PieceId } from "../lib/layout";
  import { cardExists } from "../lib/cards";
  import { fitting, grid, type Split } from "../lib/panelgrid";
  import OwnPanel from "./OwnPanel.svelte";
  import { rows as rowSizes } from "../lib/reorder.svelte";
  import { LayoutStore, provideLayout } from "../lib/layout.svelte";
  import { FLOAT_MIN, floating, OWN_WIDTH } from "../lib/layoutdrag";
  import LayoutEditor from "./LayoutEditor.svelte";
  import PanelGrip from "./PanelGrip.svelte";

  let { view, modules }: { view: View; modules: readonly string[] } = $props();

  const screens = $derived(availableScreens(modules));
  // Clean up shows in the panel only while there's something on it (or it's open).
  const inPanel = $derived(
    panelScreens(modules).filter(
      (s) => s.id !== "resolve" || (credits?.pending.length ?? 0) > 0 || (resolve?.count.songs ?? 0) > 0 || (view.screen === "resolve" && (credits != null || resolve != null)),
    ),
  );
  const searchOn = $derived(isOn(modules, "search"));
  const linkImportOn = $derived(isOn(modules, "playlist_import") && isOn(modules, "playlists"));
  const settingsOn = $derived(screens.some((s) => s.id === "settings"));
  // Only the list of screens settles the view again. Settling saves it, which reads
  // every saved setting: tracked, any resize or panel toggle would settle too, and
  // that closes the mini full view.
  $effect(() => {
    const ids = screens.map((s) => s.id);
    untrack(() => view.settle(ids));
  });

  // Edits that can be taken back (Ctrl+Z, or Undo on the toast) are remembered here.
  const undo = new Undo();
  // Where everything sits. With the module off it stays at the default.
  // svelte-ignore state_referenced_locally
  const layoutOn = isOn(modules, "layout");
  // svelte-ignore state_referenced_locally
  const layout = layoutOn ? new LayoutStore(view, undo) : new LayoutStore();
  provideLayout(layout);
  // Modules don't change while the app runs; the shell is rebuilt on reconnect.
  // svelte-ignore state_referenced_locally
  let dismissedError = $state<string | null>(null);
  // A dismissed failure comes back if the same song fails again later.
  $effect(() => {
    if (!player?.view?.error) dismissedError = null;
  });
  const player = isOn(modules, "playback") ? new Player() : null;
  let sheets = $state.raw<Sheet[]>([]);
  // The panels' corners are part of the bend too.
  $effect(() => {
    void view.corners;
    if (view.surface === "liquid") return watchSheets(document, (s) => (sheets = s));
  });
  const appearance = useAppearance();
  const glass = provideGlass({
    get on() {
      return isGlass(view.surface);
    },
    get art() {
      return player ? itemCover(player.current) : null;
    },
    get look() {
      return appearance?.look;
    },
    get bend() {
      return view.surface === "liquid" ? tuned(view.tuning, "liquid", "bend") : null;
    },
    get sheets() {
      return sheets;
    },
  });
  $effect.pre(() => {
    if (appearance) appearance.cover = player?.accent ?? null;
  });
  if (player) {
    providePlayer(player);
    player.undo = undo;
  }
  if (player) {
    player.coverLook = () => view.coverLook;
    player.waveMeasure = () => view.waveMeasure;
  }
  // Each play remembers the screen it started from, for "Locate playing
  // song". Battles and Settings aren't lists to go back to.
  if (player)
    player.playingFrom = () => {
      const here = view.here();
      return here && !["battle", "settings", "resolve", "import"].includes(here.screen) ? here : null;
    };
  const downloadsOn = $derived(isOn(modules, "downloads"));
  // svelte-ignore state_referenced_locally
  const library = new Library(isOn(modules, "downloads"));
  provideLibrary(library);
  // svelte-ignore state_referenced_locally
  if (isOn(modules, "organize")) library.organize = (ids) => {
    // Chosen from the full view's menu, it opens a screen underneath.
    view.setFullScreen(false);
    view.openOrganize(ids);
  };
  undo.onError = (e) => library.say(e);
  library.undo = undo;
  // svelte-ignore state_referenced_locally
  library.listsLeftovers = isOn(modules, "library");
  // A playing file can't go to the Recycle Bin (the player has it open), so
  // the player moves on first and gets a moment to let go of it.
  if (player)
    library.releaseFiles = async (ids) => {
      const now = player.current;
      if (now?.kind !== "track" || !ids.includes(now.track_id)) return;
      await player.next();
      for (let i = 0; i < 15; i++) {
        await new Promise((r) => setTimeout(r, 100));
        const c = player.current;
        if (c?.uid !== now.uid) break;
      }
      await new Promise((r) => setTimeout(r, 300));
    };
  // svelte-ignore state_referenced_locally
  const metadata = isOn(modules, "metadata") ? new Metadata(library, undo) : null;
  if (metadata) {
    provideMetadata(metadata);
    library.lookUp = (ids) => metadata.open(ids);
    library.watchesSources = true;
  }
  const resolve = metadata ? new Resolve(library, undo) : null;
  if (resolve) library.findCopy = (song) => (resolve.finding = song);
  // svelte-ignore state_referenced_locally
  const playlists = isOn(modules, "playlists") ? new Playlists(library, undo) : null;
  if (playlists) providePlaylists(playlists);
  // svelte-ignore state_referenced_locally
  const friendLists = playlists && isOn(modules, "shared") ? new Shared(library, playlists) : null;
  if (friendLists) provideShared(friendLists);
  // svelte-ignore state_referenced_locally
  const autos = isOn(modules, "autoplaylists") ? new AutoPlaylists(library, undo) : null;
  if (autos) provideAutoPlaylists(autos);
  // svelte-ignore state_referenced_locally
  const later = isOn(modules, "later") ? new Later(library, undo) : null;
  if (later) provideLater(later);
  // svelte-ignore state_referenced_locally
  const credits = isOn(modules, "credits") ? new Credits(library) : null;
  let win = $state({ w: window.innerWidth, h: window.innerHeight });
  /** How much waits on a page, for its icon in the top bar. */
  const tabCounts = $derived({
    ...(later ? { later: later.items.length } : {}),
    ...(credits || resolve ? { resolve: (credits?.pending.length ?? 0) + (resolve?.count.ready ?? 0) } : {}),
  });
  // The library panel holds playlists and the download card; with none
  // there's no panel, and no button for it.
  if (credits) provideCredits(credits);
  // svelte-ignore state_referenced_locally
  const tagEditor = isOn(modules, "tag_editor") ? new TagEditor(library, undo) : null;
  if (tagEditor) {
    library.editTags = (ids) => tagEditor.open(ids);
    // Artists the user wrote themselves need no review any more.
    tagEditor.onArtists = (ids) => ids.filter((id) => credits?.marked.has(id)).forEach((id) => void credits?.dismiss(id));
  }
  const duplicates = isOn(modules, "duplicates") ? new Duplicates(library) : null;
  // svelte-ignore state_referenced_locally
  const artists = isOn(modules, "artists") ? new Artists(library, undo) : null;
  const panelOn = $derived(playlists != null || autos != null || downloadsOn || artists != null);
  // The expanded library shows until anything else is opened.
  const expanded = $derived(view.libraryExpanded && artists != null && !view.panelHidden);
  if (artists) provideArtists(artists);
  // With the mini full view beside the expanded library, a window narrower than
  // this has no room for the side panel too.
  const ROOM_FOR_THREE = 1200;
  const crowded = $derived(expanded && view.miniFull && win.w < ROOM_FOR_THREE);

  // svelte-ignore state_referenced_locally
  const ratings = isOn(modules, "ratings") ? new Ratings(library, undo) : null;
  // A removed song brought back by Undo has its rating, listen-later mark and play counts again.
  library.onRestored(() => {
    void ratings?.load();
    void later?.load();
    void player?.loadPlays();
  });
  if (ratings) provideRatings(ratings);
  // Keeping songs out of scrobbles only means something with a scrobbling module on,
  // and keeping them off Discord with the Discord module on: two lists of their own.
  // svelte-ignore state_referenced_locally
  const scrobblePrivacy = isOn(modules, "lastfm") || isOn(modules, "listenbrainz") ? new Privacy(library) : null;
  // svelte-ignore state_referenced_locally
  const discordPrivacy = isOn(modules, "discord") ? new Privacy(library, "discord") : null;
  if (scrobblePrivacy) scrobblePrivacy.also = discordPrivacy;
  const privacy = scrobblePrivacy ?? discordPrivacy;
  if (privacy) providePrivacy(privacy);
  // The player bar's scrobbling switch, for whichever services are on.
  const scrobbleServices = (["lastfm", "listenbrainz"] as const).filter((m) => isOn(modules, m));
  // svelte-ignore state_referenced_locally
  const scrobbling = scrobbleServices.length ? new Scrobbling([...scrobbleServices], library) : null;
  if (scrobbling) provideScrobbling(scrobbling);
  // svelte-ignore state_referenced_locally
  const discordPresence = isOn(modules, "discord") ? new DiscordPresence(library) : null;
  if (discordPresence) provideDiscordPresence(discordPresence);
  // svelte-ignore state_referenced_locally
  const reactor = isOn(modules, "react") && player ? new Reactor(player) : null;
  if (reactor) provideReact(reactor);
  // svelte-ignore state_referenced_locally
  const sound = isOn(modules, "sound") && player ? new SoundStore() : null;
  /** The player bar's Sound popup is up. */
  let soundPopup = $state(false);
  if (sound) provideSound(sound);
  // svelte-ignore state_referenced_locally
  const highlights = isOn(modules, "highlights") && player ? new Highlights(library, undo) : null;
  // svelte-ignore state_referenced_locally
  if (highlights) provideHighlights(highlights);
  $effect(() => {
    if (reactor) reactor.others = !view.bassOnly;
  });
  /** Full screen left alone: the player bar and the pointer are out of sight. */
  let fullIdle = $state(false);
  // svelte-ignore state_referenced_locally
  const battles = isOn(modules, "battle") ? new Battles(library, view) : null;
  if (battles) provideBattles(battles);
  const menus = new EntityMenus({
    player,
    library,
    playlists,
    later,
    ratings,
    privacy,
    battles,
    artists,
    onArtist: (a, name) => (artistLinks ? openArtist(a, name) : undefined),
    onRelease: (k, name) => (searchOn ? openRelease(k, name) : undefined),
    onPlaylist: (p, at) => (view.setFullScreen(false), view.openPlaylist(p, at)),
    onLocate: () => void locatePlaying(),
    libraryGo: (t) => {
      const go = libraryGo(t, view, artists);
      const leaving = (open: (() => void) | null) => open && (() => (view.setFullScreen(false), open()));
      return { artist: leaving(go.artist), album: leaving(go.album) };
    },
  });
  provideMenus(menus);
  // svelte-ignore state_referenced_locally
  if (isOn(modules, "discovery")) {
    library.startMix = (seed) =>
      void startMix(seed).then(
        () => view.goTo({ screen: "discover" }),
        (e) => library.say(e),
      );
  }
  // svelte-ignore state_referenced_locally
  const lyrics = isOn(modules, "lyrics") ? new LyricsStore(isOn(modules, "search")) : null;
  if (isOn(modules, "videos") && player) provideVideos(new VideoStore());
  if (lyrics) {
    provideLyrics(lyrics);
    lyrics.undo = undo;
    library.editLyrics = (song) => (lyrics.editing = song);
    library.lookUpLyrics = (song) => (lyrics.lookingUp = song);
    library.findLyrics = (ids) => void lyrics.findNew(ids);
  }
  // svelte-ignore state_referenced_locally
  const songCredits = isOn(modules, "song_credits") ? new SongCreditsStore(library, undo) : null;
  if (songCredits) {
    provideSongCredits(songCredits);
    void songCredits.load().then(() => songCredits.loadProducers());
    // Offered while credits are shown at all.
    $effect(() => {
      library.addProducer = songCredits.enabled ? (ids) => songCredits.askProducer(ids) : null;
    });
  }

  // svelte-ignore state_referenced_locally
  const palette = isOn(modules, "palette") ? new Palette() : null;

  onMount(() => palette?.listen());

  // Songs added from the browser show up when you come back to Murmur.
  const browserAdds = isOn(modules, "extension")
    ? new BrowserAdds(() => {
        library.changed();
        void later?.load();
      })
    : null;
  // A new install gets the tour once the welcome is closed.
  onMount(() => void offerTour());
  // It points at the normal layout, so whatever covers that steps aside.
  $effect(() => {
    if (!tour.open) return;
    untrack(() => {
      if (view.fullScreen) view.setFullScreen(false);
      if (view.miniFull) view.setMiniFull(false);
      if (view.libraryExpanded) view.setLibraryExpanded(false);
      if (layout.editing) layout.done();
    });
  });
  /** What the tour can't point at, because the user hid it. */
  const tourGone = $derived(
    [
      layout.isHidden("top.search") && "search",
      layout.isHidden("top.panel") && "library-toggle",
      view.panelHidden && "library",
      layout.isHidden("bar.nowplaying") && "nowplaying-button",
      !view.nowPlaying && "nowplaying",
      layout.isHidden("bar.fullscreen") && "fullscreen-button",
    ].filter((name) => name !== false),
  );

  onMount(() => {
    library.start();
    browserAdds?.start();
    void playlists?.load().then(() => setTimeout(() => void syncSites(), 5000));
    friendLists?.start();
    autos?.load();
    later?.load();
    ratings?.load();
    artists?.load();
    privacy?.all.forEach((p) => void p.load());
    void scrobbling?.load();
    discordPresence?.start();
    reactor?.start();
    // A slow speed left over from timing lyrics ends with the window that set it.
    void sound?.practice(null).then(() => sound.load());
    credits?.start();
    resolve?.start();
    void layout.load();
    return () => {
      layout.stop();
      library.stop();
      browserAdds?.stop();
      friendLists?.stop();
      credits?.stop();
      resolve?.stop();
      discordPresence?.stop();
      reactor?.stop();
    };
  });

  // Nothing says when a folder scan adds songs, so a playing one the artists
  // don't know yet has them read again: its names link and its About card shows.
  $effect(() => {
    const c = player?.current;
    if (c?.kind === "track") untrack(() => artists?.want(c.track_id));
  });

  // Song counts in the panel follow the library (a streaming song removed
  // from the library leaves its playlists too).
  let seenLibrary = library.version;
  $effect(() => {
    const v = library.version;
    if (v === seenLibrary) return;
    seenLibrary = v;
    resolve?.libraryChanged();
    playlists?.load();
    artists?.load();
    void songCredits?.loadProducers();
    // A removed song takes its plays with it, and one added again gets its rating and plays back.
    void ratings?.load();
    void player?.loadPlays();
  });

  // Auto playlists' song counts follow whatever their rules look at.
  let seenAuto = `${library.version}:${playlists?.version}:${ratings?.version}:${songCredits?.version}`;
  $effect(() => {
    const v = `${library.version}:${playlists?.version}:${ratings?.version}:${songCredits?.version}`;
    if (v === seenAuto) return;
    seenAuto = v;
    autos?.load();
  });

  /** The open auto playlist is gone (deleted): leave it. */
  function leaveAuto() {
    const id = view.auto?.id;
    if (id == null) return;
    const first = inPanel[0]?.id ?? screens[0]?.id;
    if (first) view.forgetAuto(id, first);
    autos?.load();
  }

  /**
   * A playlist or folder double-clicked in the panel plays from its start,
   * in the order its page shows: its sort, if one is set (a folder: all its
   * songs, each once). With shuffle on it starts anywhere, as shuffle would.
   */
  async function playFromPanel(what: { playlist: number } | { folder: number } | { auto: number }) {
    if ("auto" in what) return playAuto(what.auto);
    if (!player || !playlists) return;
    const wanted = player.picking();
    try {
      const entries = await playlists.playableEntries(what);
      const sort = view.sortOf("playlist" in what ? `playlist:${what.playlist}` : `folder:${what.folder}`);
      const ordered = await shownOrder(entries, sort, { player, ratings, artists, library }, (e) => e.track, (e) => e.added);
      const ids = ordered.map((e) => e.track.id);
      if (!ids.length || !wanted()) return;
      const start = player.view?.shuffle ? Math.floor(Math.random() * ids.length) : 0;
      // Played from the panel: the list itself is where it's from.
      const from =
        "playlist" in what
          ? { screen: "playlist", playlist: { id: what.playlist, name: playlists.list.find((p) => p.id === what.playlist)?.name ?? null } }
          : { screen: "folder", folder: { id: what.folder, name: playlists.folders.find((f) => f.id === what.folder)?.name ?? null } };
      await player.playTracks(ids, start, from);
    } catch (e) {
      library.say(e);
    }
  }

  /** The same for an auto playlist. */
  async function playAuto(id: number) {
    if (!player) return;
    const wanted = player.picking();
    try {
      const { tracks } = await get<{ tracks: Track[] }>(`/api/autoplaylists/${id}`);
      const sorted = await shownOrder(tracks, view.sortOf(`auto:${id}`), { player, ratings, artists, library }, (t) => t, (t) => t.added_at);
      const ids = sorted.filter((t) => (hasFile(t) || t.source_url != null) && !library.isGone(t)).map((t) => t.id);
      if (!ids.length || !wanted()) return;
      const start = player.view?.shuffle ? Math.floor(Math.random() * ids.length) : 0;
      await player.playTracks(ids, start, { screen: "autoplaylist", auto: { id, name: autos?.list.find((a) => a.id === id)?.name ?? null } });
    } catch (e) {
      library.say(e);
    }
  }

  // Saved YouTube Music and SoundCloud playlists: read from
  // the site (search module), kept by the playlists module.
  const sitesOn = $derived(searchOn && playlists != null);

  /** Once after start: each saved site playlist's name, cover and count as
   * the site has them now, one at a time, quietly. */
  async function syncSites() {
    if (!sitesOn || !playlists) return;
    for (const p of [...playlists.sites]) {
      try {
        const d = await get<WebPlaylistData>(
          `/api/search/playlist?site=${p.site}&id=${encodeURIComponent(p.site_id)}&offset=0`,
        );
        await playlists.refreshSite(p.id, d);
      } catch {
        /* offline or the site said no: try again next start */
      }
    }
  }

  /** The user's own copy of a site playlist, opened when it's made. */
  async function copySite(d: Pick<SiteDetails, "site" | "site_id" | "title">, folder: number | null) {
    if (!playlists) return;
    const made = await copySitePlaylist(playlists, { site: d.site, id: d.site_id, title: d.title }, { folder, recordImport: linkImportOn });
    if (made) view.openPlaylist({ id: made.id, name: made.name });
  }

  /** A site playlist dropped on one of the user's playlists: all its songs join it. */
  async function addSiteTo(d: SiteDetails, to: PlaylistSummary) {
    if (!playlists) return;
    try {
      playlists.tell(`Reading ${d.title}…`);
      const { tracks } = await readAll({ site: d.site, id: d.site_id });
      await playlists.addSongs(to, tracks);
    } catch (e) {
      library.say(e);
    }
  }

  /** A saved site playlist double-clicked in the panel plays from its start. */
  async function playSite(p: SitePlaylist) {
    if (!player) return;
    const from = { screen: "webplaylist", page: { site: p.site, id: p.site_id, name: p.title } };
    try {
      await playThrough(player, { site: p.site, id: p.site_id }, { shuffle: player.view?.shuffle, from });
    } catch (e) {
      library.say(e);
    }
  }

  /** Makes a playlist from the panel and opens it with its name ready to type. */
  async function createPlaylist() {
    if (!playlists) return;
    const p = await playlists.create();
    if (!p) return;
    playlists.naming = p.id;
    view.openPlaylist({ id: p.id, name: p.name });
  }

  /** The open playlist is gone (deleted): leave it. */
  function leavePlaylist() {
    const id = view.playlist?.id;
    if (id == null) return;
    const first = inPanel[0]?.id ?? screens[0]?.id;
    if (first) view.forgetPlaylist(id, first);
    playlists?.load();
  }

  /** A playlist picked in the expanded library's list opens beside it; from
   *  the panel or the collapsed bar it opens as its own screen. */
  function openFrom(as: "panel" | "bar" | "list" | "add", how: () => void) {
    if (as === "list" || as === "add") {
      if (as === "add") view.setLibraryTab("playlists");
      view.stayExpanded(how);
    }
    else how();
  }
  async function createFrom(as: "panel" | "bar" | "list" | "add", how: () => Promise<void>) {
    // What's made shows on the playlists' tab, whichever was up.
    view.setLibraryTab("playlists");
    await how();
    if (as === "list" || as === "add") view.setLibraryExpanded(true);
  }

  /** Makes a folder from the panel and opens it with its name ready to type. */
  async function createFolder() {
    if (!playlists) return;
    const f = await playlists.createFolder();
    if (!f) return;
    playlists.namingFolder = f.id;
    view.setFolderOpen(f.id, true);
    view.openFolder({ id: f.id, name: f.name });
  }

  /** The open folder is gone (deleted): leave it. Its playlists stay. */
  function leaveFolder() {
    const id = view.folder?.id;
    if (id == null) return;
    const first = inPanel[0]?.id ?? screens[0]?.id;
    if (first) view.forgetFolder(id, first);
    playlists?.load();
  }

  /** Leaves the battle screen, back to where it was started from. */
  function leaveBattle() {
    const first = inPanel[0]?.id ?? screens[0]?.id;
    if (first) view.leaveBattle(first);
  }

  async function search(q: string) {
    // A pasted YouTube Music or SoundCloud playlist link opens its page, where
    // it can be played, saved or copied.
    const site = searchOn ? sitePlaylistOf(q) : null;
    if (site) return view.openWebPlaylist({ site: site.site, id: site.id });
    // Other playlist links (Spotify, Apple Music) open the import review.
    if (linkImportOn && isPlaylistLink(q)) {
      linkIntent.open(q);
      return view.go("import");
    }
    // A pasted artist or album link opens its page instead of searching.
    if (looksLikeLink(q)) {
      try {
        const r = await get<{ page: LinkedPage | null }>(`/api/search/link?url=${encodeURIComponent(q.trim())}`);
        if (r.page?.kind === "artist") return view.openArtist({ site: r.page.site, id: r.page.id });
        if (r.page?.kind === "release") return view.openRelease({ site: r.page.site, id: r.page.id });
        if (r.page?.kind === "playlist") return view.openWebPlaylist({ site: r.page.site, id: r.page.id });
      } catch {
        /* not a page: search for the text */
      }
    }
    view.search(q, { replace: view.screen === "search" });
  }

  onMount(() => {
    if (!player) return;
    player.start();
    const stopKeys = listenMediaKeys(player);
    let unlistenClose: (() => void) | undefined;
    if (isTauri()) {
      // Closing the window stops the music; the backend keeps the queue.
      getCurrentWindow()
        .onCloseRequested(async () => {
          await Promise.race([player.pause(), new Promise((r) => setTimeout(r, 800))]);
        })
        .then((f) => (unlistenClose = f));
    }
    return () => {
      player.stop();
      stopKeys();
      unlistenClose?.();
    };
  });

  $effect(() => {
    if (player) updateMedia(mediaInfo(player));
  });

  // Music files dragged in from the computer (needs the library module): on
  // the window they play right away, on a playlist they join it. Anywhere
  // else the web view would open the file, so the drag is always caught.
  const filesOn = isOn(modules, "library");
  function onFileOver(e: DragEvent) {
    if (!carriesFiles(e)) return;
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = filesOn ? "copy" : "none";
  }
  async function dropFiles(files: File[], playlistId: number | null) {
    if (!filesOn) return;
    if (!musicFiles(files).length) {
      library.notice = "Those aren't music files Murmur plays (mp3, flac, wav, ogg, opus, m4a).";
      return;
    }
    const r = await importFiles(files);
    if (!r.ids.length) {
      library.notice = importedMessage(r);
      return;
    }
    library.changed();
    const list = playlistId != null ? playlists?.list.find((p) => p.id === playlistId) : undefined;
    if (list && playlists) {
      await playlists.addTracks(list, r.ids);
      library.notice = importedMessage(r, list.name);
    } else {
      player?.playTracks(r.ids);
      library.notice = importedMessage(r);
    }
  }
  function onFileDrop(e: DragEvent) {
    if (!carriesFiles(e)) return;
    e.preventDefault();
    if (e.dataTransfer) void dropFiles([...e.dataTransfer.files], null);
  }

  let shortcutsOpen = $state(false);
  /** Whether Escape should shrink the expanded library: nothing on top of it
   *  (a menu, a dialog, full screen or the mini view) and nothing of its own
   *  to back out of first (typing, or picked songs). */
  function escapeShrinks(e: KeyboardEvent): boolean {
    if (e.key !== "Escape" || !expanded || e.defaultPrevented || view.fullScreen) return false;
    if ((view as { miniFull?: boolean }).miniFull) return false;
    if ((e.target as Element | null)?.closest?.("input, textarea, select, [contenteditable]")) return false;
    return !document.querySelector('[role="menu"], [role="dialog"], [role="alertdialog"], [aria-modal="true"], .expanded .row.selected');
  }

  function onKey(e: KeyboardEvent) {
    if (escapeShrinks(e)) {
      e.preventDefault();
      view.setLibraryExpanded(false);
      return;
    }
    if (e.key === "?" && !e.ctrlKey && !e.metaKey && !e.altKey && !e.defaultPrevented && !typing(e)) {
      e.preventDefault();
      shortcutsOpen = true;
      return;
    }
    // Ctrl+Z takes back the latest edit, unless a text box is being typed in.
    if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "z" && !e.defaultPrevented) {
      const t = e.target as HTMLElement | null;
      const typing = t != null && (t.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(t.tagName));
      if (!typing && undo.canUndo) {
        e.preventDefault();
        void undo.undo();
        return;
      }
    }
    // Ctrl+K opens the command palette; without it, the search box.
    if (palette && (e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "k") {
      e.preventDefault();
      // Not on top of a dialog that's waiting for an answer, or an open menu.
      if (!e.repeat && !document.querySelector('[aria-modal="true"], [role="menu"]')) palette.show();
      return;
    }
    if (searchOn && (e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "k") {
      e.preventDefault();
      const input = document.getElementById("search-input") as HTMLInputElement | null;
      input?.focus();
      input?.select();
      return;
    }
    // Alt+Left and Alt+Right are Back and Forward, as in a browser. Not from
    // under a dialog or menu that's waiting for an answer.
    if (e.altKey && !e.ctrlKey && !e.metaKey && !e.shiftKey && (e.key === "ArrowLeft" || e.key === "ArrowRight")) {
      e.preventDefault();
      if (document.querySelector('[aria-modal="true"], [role="menu"]')) return;
      if (e.key === "ArrowLeft") view.back();
      else view.forward();
      return;
    }
    if (!player) return;
    // The battle screen uses the arrow keys to pick.
    if (view.screen === "battle" && e.key.startsWith("Arrow")) return;
    const action = keyAction(e);
    if (!action) return;
    e.preventDefault();
    if (action === "toggle") player.toggle();
    else if (action === "seek-back") player.seekBy(-SEEK_STEP);
    else if (action === "seek-forward") player.seekBy(SEEK_STEP);
    else if (action === "previous") player.previous();
    else if (action === "next") player.next();
    else if (action === "rate" && ratings && player.current) ratings.rateNow++;
    else if (action === "locate") void locatePlaying();
  }

  /**
   * "Locate playing song": opens the list the song plays from
   * (or its album, or Songs), scrolls to it and lights it up.
   */
  let main: HTMLElement | undefined = $state();
  async function locatePlaying() {
    if (!player?.current) return;
    const place = locateTarget(player.view?.from, player.current, screens.map((s) => s.id), {
      playlist: playlists ? (id) => playlists.list.some((p) => p.id === id) : undefined,
      folder: playlists ? (id) => playlists.folders.some((f) => f.id === id) : undefined,
      auto: autos ? (id) => autos.list.some((x) => x.id === id) : undefined,
    });
    if (!place) {
      player.say("There's no list to find this song in.");
      return;
    }
    view.goTo(place);
    await tick();
    view.locating++;
    if (main && !(await revealPlaying(main))) player.say("The playing song isn't in this list now.");
  }

  // Panel widths, dragged by the handle between a panel and the page. A panel
  // can sit on either side, so its width is measured from its own
  // outer edge.
  let resizing: { side: "left" | "right"; edge: number } | null = null;
  // After a real drag the button release also counts as a click on the handle; that click must not undo the drag
  // (a panel dragged out of sight would pop straight back).
  let dragMoved = false;
  let dragFromX = 0;
  function startResize(e: PointerEvent, panel: FloatId) {
    // No text selection or native drag may start under the pointer: that cancels the drag half-way.
    e.preventDefault();
    dragMoved = false;
    dragFromX = e.clientX;
    const handle = e.currentTarget as HTMLElement;
    const side = sideOf(panel);
    const box = (document.querySelector(`[data-column="${panel}"]`) ?? handle).getBoundingClientRect();
    resizing = { side, edge: side === "left" ? box.left : box.right };
    handle.setPointerCapture(e.pointerId);
  }
  /** How wide the drag makes the panel, or null when nothing is dragged. */
  function draggedWidth(e: PointerEvent): number | null {
    if (!resizing) return null;
    // The button was let go somewhere we didn't hear about: the drag is over, don't follow the hover.
    if (e.buttons === 0) {
      resizing = null;
      return null;
    }
    if (Math.abs(e.clientX - dragFromX) > 3) dragMoved = true;
    return resizing.side === "left" ? e.clientX - resizing.edge : resizing.edge - e.clientX;
  }
  const cssPx = (name: string) => parseFloat(getComputedStyle(document.documentElement).getPropertyValue(name));
  function resizeLibrary(e: PointerEvent) {
    const width = draggedWidth(e);
    if (width == null) return;
    // Dragged narrower than the snap point, the panel clicks into the icon
    // rail, and narrower still it hides; dragged back out, it comes back.
    if (width < cssPx("--library-panel-hide")) {
      if (!view.panelHidden) view.setPanelHidden(true);
      return;
    }
    if (view.panelHidden) view.setPanelHidden(false);
    if (width < cssPx("--library-panel-snap")) {
      if (!view.panelRail) view.setPanelRail(true);
      return;
    }
    if (view.panelRail) view.setPanelRail(false);
    view.setPanelWidth(Math.min(cssPx("--library-panel-max"), Math.max(cssPx("--library-panel-min"), width)));
  }
  function stopResize() {
    resizing = null;
  }

  // The Now Playing panel (or the queue): dragged narrower than its minimum, it hides.
  const rightOpen = $derived(view.queueOpen || view.nowPlaying);
  function resizePlaying(e: PointerEvent) {
    const width = draggedWidth(e);
    if (width == null) return;
    const min = cssPx("--now-playing-min");
    // Hidden: dragging out far enough brings it back.
    if (!rightOpen) {
      if (width >= min) view.setNowPlaying(true);
      else return;
    }
    if (width < min - cssPx("--now-playing-hide-slack")) {
      resizing = null;
      if (view.queueOpen) view.toggleQueue();
      view.setNowPlaying(false);
      return;
    }
    view.setRightWidth(Math.min(cssPx("--now-playing-max"), Math.max(min, width)));
  }

  // The window's layout: the panels' order, and which float. The
  // pieces are placed with CSS order, so moving one never restarts it.
  const editing = $derived(layout.editing);
  /** More icons than this beside the search, and the sides need more room. */
  const FEW_TABS = 4;
  const manyTabs = $derived(editing || layout.show("pages", (p) => inPanel.some((s) => p === `page.${s.id}`)).length > FEW_TABS);
  // How much of the window is below the panels, so a message can sit above it
  // and never over the waveform.
  let rowHeights = $state({ bass: 0, wave: 0, bar: 0 });
  const below = $derived.by(() => {
    const after = rows.slice(rows.indexOf("row.body") + 1);
    return (after.includes("row.bass") ? rowHeights.bass : 0) + (after.includes("row.wave") ? rowHeights.wave : 0) + (after.includes("row.bar") ? rowHeights.bar : 0);
  });
  const libraryFloat = $derived(layout.float("panel.library"));
  const playingFloat = $derived(layout.float("panel.playing"));
  const columns = $derived(stacks(layout.current));
  const rows = $derived(piecesIn(layout.current, "rows"));
  const row = (id: PieceId) => rows.indexOf(id) + 1;
  /** The side of the page a docked panel is on; its handle faces the page. */
  function sideOf(id: FloatId): "left" | "right" {
    return columnOf(id) < columnOf("panel.page") ? "left" : "right";
  }
  const columnOf = (id: string) => columns.findIndex((c) => c.includes(id as PieceId));
  const libraryShown = $derived(!view.panelHidden || editing);
  // The parts of Now Playing that have a panel of their own.
  const cardModules = $derived({ lyrics: lyrics != null, search: searchOn, credits: songCredits?.enabled ?? false, artists: artists != null });
  const ownPanels = $derived(
    player
      ? columns.flat().filter(
          (p): p is CardId =>
            isCard(p) &&
            cardExists(p, cardModules) &&
            (editing || !layout.isHidden(p)) &&
            // The mini full view has the lyrics.
            !(p === "card.lyrics" && view.miniFull),
        )
      : [],
  );
  const playingShown = $derived(player != null && (view.queueOpen || editing || view.nowPlaying));
  /** What's docked and on screen, in its columns. */
  const drawn = $derived(columnsWith());
  /** Own panels a narrow window has no room for: they're back in Now Playing meanwhile. */
  const squeezed = $derived(ownPanels.filter((p) => !layout.float(p) && drawnIn(p) < 0));
  function columnsWith(also?: CardId): string[][] {
    const on = (p: PieceId) => {
      if (p === "panel.page") return true;
      if (layout.float(p as FloatId) || crowded) return p === "panel.library" && !libraryFloat && !expanded && panelOn && libraryShown;
      if (p === "panel.library") return panelOn && libraryShown && !expanded;
      if (p === "panel.playing") return playingShown;
      return p === also || ownPanels.includes(p as CardId);
    };
    const all: string[][] = columns.map((c) => c.filter(on) as string[]).filter((c) => c.length);
    // The expanded library takes the page's place, or sits beside the mini full view.
    if (expanded) {
      const at = all.findIndex((c) => c.includes("panel.page"));
      if (view.miniFull) all.splice(at, 0, ["expanded"]);
      else all[at] = all[at].map((p) => (p === "panel.page" ? "expanded" : p));
    }
    return editing ? all : fitting(all, win.w, leastWidth, isPage);
  }
  const isPage = (c: readonly string[]) => c.includes("panel.page") || c.includes("expanded");
  /** About the narrowest a column can be drawn, in pixels, as the tokens have it. */
  const leastWidth = (c: readonly string[]) => (isPage(c) ? 400 : c.includes("panel.playing") ? 260 : 220);
  const railed = (c: readonly string[]) => c.length === 1 && c[0] === "panel.library" && view.panelRail && !editing;
  function trackOf(c: readonly string[]): string {
    if (isPage(c)) return editing ? "minmax(var(--edit-page-min-width), 1fr)" : "minmax(var(--content-min-width), 1fr)";
    if (railed(c)) return "var(--library-rail-width)";
    const [width, least] = c.includes("panel.library")
      ? [view.panelWidth != null ? `${view.panelWidth}px` : "var(--library-panel-width)", "var(--library-panel-min)"]
      : c.includes("panel.playing")
        ? [view.rightWidth != null ? `${view.rightWidth}px` : "var(--now-playing-width)", "var(--now-playing-min)"]
        : [`${layout.current.widths[c[0] as PieceId] ?? OWN_WIDTH}px`, "var(--library-panel-min)"];
    // Gives way to the page in a narrow window, never below its minimum.
    return `minmax(${editing ? "0px" : `min(${width}, ${least})`}, ${width})`;
  }
  const share = (id: string) => layout.current.heights[id as PieceId] ?? (id === "panel.page" || id === "expanded" ? 2 : 1);
  const places = $derived(grid(drawn, trackOf, share));
  /** A docked panel's place, as a style. */
  function spot(id: string): string | undefined {
    const at = places.at[id];
    return at && `grid-column:${at.column};grid-row:${at.rows}${at.under ? ";margin-top:var(--panel-gap)" : ""}`;
  }
  /** The gap on the page's side of the column a panel is in. */
  function gapOf(c: number): string {
    return `grid-column:${c * 2 + (c < drawn.findIndex(isPage) ? 2 : 0)};grid-row:1 / -1`;
  }
  const drawnIn = (id: string) => drawn.findIndex((c) => c.includes(id));
  const handleAt = (id: FloatId) => (drawnIn(id) < 0 ? undefined : gapOf(drawnIn(id)));
  /** Columns with neither the library nor Now Playing, which have handles of their own. */
  const ownColumns = $derived(drawn.filter((c) => c.every((p) => isCard(p))) as CardId[][]);
  // One handle for a column: the library's, when it shares one with Now Playing.
  const playingHandle = $derived(!drawn.some((c) => c.includes("panel.playing") && (c.includes("panel.library") || isPage(c))));
  const libraryHandle = $derived(!drawn.some((c) => c.includes("panel.library") && isPage(c)));
  /** Panels sharing a column aren't folded or hidden by dragging it narrow. */
  const shared = (id: string) => (drawn[drawnIn(id)]?.length ?? 1) > 1;
  /** A hidden panel is pulled back out from the window's edge: of those on one
   *  side, only the outermost has an edge to be pulled from. */
  function atEdge(id: FloatId): boolean {
    const side = sideOf(id);
    const at = columnOf(id);
    if (at === columnOf("panel.page")) return false;
    const beyond = side === "left" ? columns.slice(0, at) : columns.slice(at + 1);
    return ![...beyond, columns[at]]
      .flat()
      .some((p) => p !== id && !layout.float(p as FloatId) && (isCard(p) ? drawnIn(p) >= 0 : p === "panel.library" ? panelOn && beyond.flat().includes(p) : p === "panel.playing" && player != null && beyond.flat().includes(p)));
  }
  function resizeOwn(e: PointerEvent, c: CardId[]) {
    const width = draggedWidth(e);
    if (width != null) layout.size("widths", { [c[0]]: Math.round(Math.min(cssPx("--now-playing-max"), Math.max(cssPx("--library-panel-min"), width))) });
  }
  /** Drags the line between two panels in a column. */
  function split(e: PointerEvent, s: Split) {
    if (e.buttons === 0) return;
    const box = (id: string) => document.querySelector(`[data-column="${id}"]`)!.getBoundingClientRect();
    const [top, foot] = [box(s.above).top, box(s.below).bottom];
    const least = Math.min(PANEL_LEAST, (foot - top) / 3);
    const part = (Math.min(foot - least, Math.max(top + least, e.clientY)) - top) / (foot - top);
    const both = share(s.above) + share(s.below);
    const id = (p: string) => (p === "expanded" ? "panel.page" : p);
    layout.size("heights", { [id(s.above)]: both * part, [id(s.below)]: both * (1 - part) });
  }
  /** The least height a panel is dragged to. */
  const PANEL_LEAST = 96;
  // With the queue in a panel of its own, its button shows and hides that,
  // unless the window has no room for it.
  const ownQueue = $derived(player != null && isOut(layout.current, "card.next") && !view.fullScreen && (layout.float("card.next") != null || columnsWith("card.next").flat().includes("card.next")));
  const queueShown = $derived(ownQueue ? !layout.isHidden("card.next") : view.queueOpen);
  const toggleQueue = () => (ownQueue ? layout.showOwn("card.next", !queueShown) : view.toggleQueue());
  /** A floating panel's place, kept inside a window that got smaller. */
  function floatStyle(box: Box | null): string | undefined {
    if (!box) return undefined;
    const b = fitBox(box, win, FLOAT_MIN);
    return `left:${b.x}px;top:${b.y}px;width:${b.w}px;height:${b.h}px`;
  }
  // How much room lists and panels take: the tokens for it hang on the page itself.
  $effect(() => {
    document.documentElement.dataset.density = layout.current.density;
    untrack(() => rowSizes.sized++);
    return () => delete document.documentElement.dataset.density;
  });
  // Going anywhere ends editing, so the page asked for is seen.
  let editedAt = "";
  $effect(() => {
    const at = JSON.stringify(view.here());
    const away = view.fullScreen || view.miniFull || view.queueOpen || view.libraryExpanded;
    if (!editing) editedAt = at;
    else if (away || at !== editedAt) layout.done();
  });
  /** Escape finishes editing, unless something over the page takes it. */
  function endEditing(e: KeyboardEvent) {
    // A held piece is let go first.
    if (!layout.editing || e.key !== "Escape" || layout.drag) return;
    if ((e.target as Element | null)?.closest?.("input, textarea")) return;
    if (document.querySelector('[role="menu"], [role="dialog"], [aria-modal="true"]')) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    layout.done();
  }

  // Library artists' pages come with the artists module; site pages with search.
  const artistLinks = $derived(searchOn || artists != null);
  function openArtist(a: ArtistKey, name: string | null) {
    const fromLibrary = a.site === "local" || a.site === "musicbrainz" || a.site === "discogs";
    if (fromLibrary ? !artists : !searchOn) return;
    view.openArtist({ site: a.site, id: a.id, name });
  }

  function openRelease(k: ArtistKey, name: string | null) {
    view.openRelease({ site: k.site, id: k.id, name });
  }

  // The playing song's title: its site album page when the queue kept one;
  // else the library's album (or single) page for the song, a library file
  // or a stream that's saved; else its artist's page. Every kind of song
  // gets the same link as "Go to album" in a list.
  const titleLinks = $derived(searchOn || artists != null);
  async function openSong(item: QueueItem) {
    const rel = item.pages?.release;
    if (rel && searchOn) return openRelease(rel, null);
    if (artists || searchOn) {
      const path = item.kind === "track" ? `/api/tracks/${item.track_id}` : `/api/tracks/lookup?url=${encodeURIComponent(item.url)}`;
      const track = await get<Track>(path).catch(() => null);
      // Its SoundCloud page, or its album or single in the library (lib/songpage.ts).
      const go = songPage(track, view, artists);
      if (go) return go();
    }
    // A SoundCloud song on no saved album: the album SoundCloud lists it on, if it lists one.
    const own = item.kind === "stream" && searchOn ? soundcloudSong(item.url) : null;
    if (own) {
      const to = await soundcloudAlbum(own);
      if (to) return openRelease(to.key, to.name);
    }
    const a =
      item.pages?.artist ??
      (item.kind === "track" ? artists?.firstPage({ id: item.track_id }) : soundcloudOwner(item.url));
    if (a) openArtist(a, item.artist);
  }
  // Back and forward return to where a page was scrolled to.
  $effect(() => {
    view.measure = () => scrollerOf(main)?.scrollTop ?? 0;
  });
  $effect(() => {
    const at = view.arrived;
    if (at) return untrack(() => (main ? restoreScroll(main, at.top) : undefined));
  });
</script>

{#snippet advanced()}
  <AdvancedPanel {view} lyricsOn={lyrics != null} />
{/snippet}

{#if shortcutsOpen}
  <ShortcutsSheet playerOn={player != null} {searchOn} ratingsOn={ratings != null} paletteOn={palette != null} partsOn={isOn(modules, "highlights") && player != null} onClose={() => (shortcutsOpen = false)} />
{/if}

<svelte:window bind:innerWidth={win.w} bind:innerHeight={win.h} onkeydowncapture={endEditing} onkeydown={onKey} onpointerdowncapture={(e) => (ratings?.trackPointer(e), songCredits?.trackPointer(e))} ondragover={onFileOver} ondrop={onFileDrop} />

<div class="shell" class:full={player != null && view.fullScreen} class:punchall={reactor?.punchAll} class:idle={view.fullScreen && fullIdle && !soundPopup} style:--accent={appearance ? appearance.accent : (player?.accent ?? null)}>
  {#if glass.on}
    <!-- Kept under the full view too, so leaving it doesn't flash. -->
    <GlassBackdrop art={glass.art} />
  {/if}
  {#if reactor?.enabled}
    <!-- The React module's glow: the cover's colour rising from the player bar on each hit. -->
    <div class="react-bloom" aria-hidden="true"></div>
    <!-- And an edge light that follows the highs. -->
    <div class="react-edge" aria-hidden="true"></div>
  {/if}
  {#if player && view.fullScreen}
    <FullScreen {player} onClose={() => view.setFullScreen(false)} onArtist={artistLinks ? openArtist : undefined} onTitle={titleLinks ? openSong : undefined} onRelease={searchOn ? openRelease : undefined} onLocate={locatePlaying} queueOpen={view.queueOpen} onCloseQueue={() => view.toggleQueue()} onIdle={(idle) => (fullIdle = idle)} idleFade={view.idleFade} onIdleFade={(on) => view.setIdleFade(on)} />
  {:else}
  <TopBar
    canBack={view.canBack}
    canForward={view.canForward}
    onBack={() => view.back()}
    onForward={() => view.forward()}
    query={view.screen === "search" ? view.query : ""}
    onSearch={searchOn ? search : undefined}
    onSpecific={searchOn ? () => view.toggleAdvanced() : undefined}
    specificActive={view.advancedOpen}
    {advanced}
    onSettings={settingsOn
      ? () => {
          // Pressed again from Settings, the button goes back to where it was opened.
          if (view.screen === "settings" && !editing && !view.miniFull && !expanded && view.canBack) return view.back();
          layout.done();
          view.go("settings");
        }
      : undefined}
    settingsActive={view.screen === "settings" && !editing}
    panelHidden={view.panelHidden}
    wideTabs={manyTabs}
    onTogglePanel={panelOn ? () => view.setPanelHidden(!view.panelHidden) : undefined}
  >
    {#snippet tabs()}
      <!-- While the layout is edited, also a page that shows only when it has something. -->
      <TopTabs screens={editing ? panelScreens(modules) : inPanel} active={view.screen} counts={tabCounts} onSelect={(id) => view.go(id)} />
    {/snippet}
  </TopBar>
  <div class="body" class:editing class:crowded data-row="row.body" style:order={row("row.body")} style:grid-template-columns={places.columns} style:grid-template-rows={places.rows}>
<!-- The library panel: as the left panel, as the collapsed bar beside the
     expanded library, or as that library's list of playlists. -->
{#snippet libraryPanel(as: "panel" | "bar" | "list" | "add", narrow: boolean)}
      <LibraryPanel
        screens={[]}
        active={view.screen}
        onSelect={(id) => view.go(id)}
        {playlists}
        {autos}
        activeAuto={view.screen === "autoplaylist" ? (view.auto?.id ?? null) : null}
        onOpenAuto={(id, name) => openFrom(as, () => view.openAuto({ id, name }))}
        onFiles={filesOn ? (f, id) => void dropFiles(f, id) : undefined}
        activePlaylist={view.playlist?.id ?? null}
        onOpenPlaylist={(id, name) => openFrom(as, () => view.openPlaylist({ id, name }))}
        onCreatePlaylist={() => void createFrom(as, createPlaylist)}
        activeFolder={view.folder?.id ?? null}
        openFolders={view.openFolders}
        onOpenFolder={(id, name) => openFrom(as, () => view.openFolder({ id, name }))}
        onCreateFolder={() => void createFrom(as, createFolder)}
        onImport={screens.some((s) => s.id === "import") ? () => view.go("import") : undefined}
        onImportLink={linkImportOn
          ? () => {
              linkIntent.open();
              view.go("import");
            }
          : undefined}
        onToggleFolder={(id, open) => view.setFolderOpen(id, open)}
        onPlay={player ? playFromPanel : undefined}
        activeSite={view.screen === "webplaylist" && view.page ? siteKey(view.page.site as "youtube" | "soundcloud", view.page.id) : null}
        onOpenSite={sitesOn ? (p) => openFrom(as, () => view.openWebPlaylist({ site: p.site, id: p.site_id, name: p.title })) : undefined}
        onPlaySite={sitesOn && player ? (p) => void playSite(p) : undefined}
        onCopySite={sitesOn ? (d, f) => void copySite(d, f) : undefined}
        onAddSiteTo={sitesOn ? (d, to) => void addSiteTo(d, to) : undefined}
        compact={as === "panel" ? view.panelRail && !editing && !libraryFloat && !shared("panel.library") : as === "bar" || narrow}
        browse={artists && as !== "list" && as !== "add" ? view : null}
        styles={view}
        listOnly={as === "list"}
        screensOnly={as === "bar"}
        addOnly={as === "add"}
      />
{/snippet}
{#snippet collapsedBar()}
  <div class="left bar">
    {@render libraryPanel("bar", true)}
    {#if downloadsOn}
      <DownloadActivity
        {library}
        onOpen={screens.some((s) => s.id === "downloads") ? () => view.go("downloads") : undefined}
      />
    {/if}
  </div>
{/snippet}
{#snippet expandedList(narrow: boolean)}{@render libraryPanel("list", narrow)}{/snippet}
{#snippet expandedAdder()}{@render libraryPanel("add", false)}{/snippet}
{#snippet expandedArtist()}
  <Artist {view} {searchOn} />
{/snippet}
{#snippet expandedPage()}
  {#if view.screen === "playlist"}
    {#key view.playlist?.id}
      <Playlist {view} {searchOn} fallback={leavePlaylist} />
    {/key}
  {:else if view.screen === "folder"}
    {#key view.folder?.id}
      <Folder {view} fallback={leaveFolder} />
    {/key}
  {:else if view.screen === "autoplaylist" && autos}
    {#key view.auto?.id}
      <AutoPlaylistScreen {view} fallback={leaveAuto} />
    {/key}
  {:else if view.screen === "webplaylist"}
    <WebPlaylist {view} canImport={linkImportOn} />
  {/if}
{/snippet}

    {#if expanded}
      <!-- In place of the panel and the page, so the layout can be swapped on its own.
           An open mini full view stays, beside it. -->
      <div class="expanded" data-column="expanded" style={spot("expanded")}>
      <LibraryExpanded
        {view}
        bar={collapsedBar}
        playlistList={playlists || autos ? expandedList : undefined}
        adder={playlists || autos ? expandedAdder : undefined}
        artistPage={view.screen === "artist" ? expandedArtist : undefined}
        playlistPage={["playlist", "folder", "autoplaylist", "webplaylist"].includes(view.screen ?? "") ? expandedPage : undefined}
      />
      </div>
    {:else}
    {#if panelOn && libraryShown}
    <div class="left" data-tour="library" class:float={libraryFloat} class:off={view.panelHidden} data-column="panel.library" style={floatStyle(libraryFloat) ?? spot("panel.library")} use:floating={{ store: layout, id: "panel.library" }}>
      {#if editing}<PanelGrip id="panel.library" />{/if}
      {@render libraryPanel("panel", false)}
      {#if downloadsOn}
        <DownloadActivity
          {library}
          onOpen={screens.some((s) => s.id === "downloads") ? () => view.go("downloads") : undefined}
        />
      {/if}
      {#if lyrics}
        <TimingActivity {lyrics} compact={view.panelRail && !editing && !libraryFloat && !shared("panel.library")} />
      {/if}
      {#if libraryFloat}<div class="float-corner" aria-hidden="true"></div><StickyGlass floating />{/if}
    </div>
    {/if}
    <!-- There whenever the panel can be, so a hidden one can be dragged back out from the edge. -->
    {#if panelOn && !libraryFloat && libraryHandle && (libraryShown || atEdge("panel.library"))}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
    <div
      class="handle"
      class:edge={!libraryShown}
      class:right-handle={sideOf("panel.library") === "right"}
      style={handleAt("panel.library")}
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize library panel (drag narrow for icons, narrower to hide; double-click to switch)"
      onpointerdown={(e) => startResize(e, "panel.library")}
      onpointermove={resizeLibrary}
      onpointerup={stopResize}
      onpointercancel={stopResize}
      onlostpointercapture={stopResize}
      onclick={() => {
        if (dragMoved) return (dragMoved = false);
        if (view.panelHidden) view.setPanelHidden(false);
      }}
      ondblclick={() => (view.panelHidden ? (view.setPanelHidden(false), view.setPanelRail(false)) : view.setPanelRail(!view.panelRail))}
    ></div>
    {/if}
    {/if}
    {#if !expanded || (player && view.miniFull)}
    <main class="content sheet" bind:this={main} data-column="panel.page" style={spot("panel.page")}>
      {#if editing}
        <LayoutEditor playerOn={player != null} />
      {:else if player && view.miniFull}
        <FullScreen mini {player} onLocate={locatePlaying} onClose={() => view.setMiniFull(false)} onArtist={artistLinks ? openArtist : undefined} onTitle={titleLinks ? openSong : undefined} onRelease={searchOn ? openRelease : undefined} />
      {:else if !screens.some((s) => s.id === view.screen)}
        <!-- A screen whose module is off is never drawn, not even for a moment. -->
      {:else if view.screen === "songs"}
        <Songs {view} onPlaylist={playlists ? (p, at) => view.openPlaylist(p, at) : undefined} />
      {:else if view.screen === "downloads"}
        <Downloads />
      {:else if view.screen === "search"}
        <Search {view} canImport={linkImportOn} />
      {:else if view.screen === "artist"}
        <Artist {view} {searchOn} />
      {:else if view.screen === "release"}
        <Release {view} />
      {:else if view.screen === "webplaylist"}
        <WebPlaylist {view} canImport={linkImportOn} />
      {:else if view.screen === "playlist"}
        {#key view.playlist?.id}
          <Playlist {view} {searchOn} fallback={leavePlaylist} />
        {/key}
      {:else if view.screen === "folder"}
        {#key view.folder?.id}
          <Folder {view} fallback={leaveFolder} />
        {/key}
      {:else if view.screen === "autoplaylist" && autos}
        {#key view.auto?.id}
          <AutoPlaylistScreen {view} fallback={leaveAuto} />
        {/key}
      {:else if view.screen === "later" && later}
        <LaterScreen {view} {later} {searchOn} />
      {:else if view.screen === "discover"}
        <DiscoverScreen {view} />
      {:else if view.screen === "history" && player}
        <HistoryScreen {view} {searchOn} />
      {:else if view.screen === "stats"}
        <StatsScreen {view} {searchOn} artistsOn={artists != null} />
      {:else if view.screen === "resolve" && (credits || resolve || duplicates || isOn(modules, "library"))}
        <ResolveScreen {view} filesOn={isOn(modules, "library")} {credits} {resolve} {duplicates} {player} {ratings} {playlists} />
      {:else if view.screen === "battle" && battles}
        {#key view.battle?.id}
          <Battle {view} {battles} fallback={leaveBattle} />
        {/key}
      {:else if view.screen === "import"}
        <ImportScreen
          {view}
          {searchOn}
          sources={[...(linkImportOn ? ["link" as const] : []), ...(isOn(modules, "playlists") ? ["murmur" as const] : []), ...(isOn(modules, "musicbee") ? ["musicbee" as const] : []), ...(isOn(modules, "lastfm") ? ["lastfm" as const] : []), ...(isOn(modules, "listenbrainz") ? ["listenbrainz" as const] : [])]}
        />
      {:else if view.screen === "settings"}
        <Settings {view} playbackOn={player != null} searchOn={isOn(modules, "search")} libraryOn={isOn(modules, "library")} organizeOn={isOn(modules, "organize")} lastfmOn={isOn(modules, "lastfm")} listenbrainzOn={isOn(modules, "listenbrainz")} lyricsOn={isOn(modules, "lyrics")} songCreditsOn={songCredits != null} discordOn={isOn(modules, "discord")} extensionOn={isOn(modules, "extension")} subsonicOn={isOn(modules, "subsonic")} backupOn={isOn(modules, "backup")} reactOn={isOn(modules, "react") && player != null} duplicatesOn={duplicates != null} onLayout={layoutOn ? () => layout.start() : undefined} />
      {/if}
    </main>
    {/if}
    {#if player && !playingFloat && !crowded && playingHandle && (rightOpen || editing || atEdge("panel.playing"))}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
      <!-- Always there: it resizes the panel, brings a hidden one back, and a double-click resets the width. -->
      <div
        class="handle"
        class:edge={!rightOpen && !editing}
        class:right-handle={sideOf("panel.playing") === "right"}
        style={handleAt("panel.playing")}
        role="separator"
        aria-orientation="vertical"
        aria-label="Resize side panel (drag narrow to hide, double-click to reset)"
        onpointerdown={(e) => startResize(e, "panel.playing")}
        onpointermove={resizePlaying}
        onpointerup={stopResize}
        onpointercancel={stopResize}
        onlostpointercapture={stopResize}
        onclick={() => {
          if (dragMoved) return (dragMoved = false);
          if (!rightOpen) view.setNowPlaying(true);
        }}
        ondblclick={() => (rightOpen ? view.setRightWidth(null) : view.setNowPlaying(true))}
      ></div>
    {/if}
    {#if player && playingShown && (playingFloat || !crowded)}
      <div class="right" data-tour={view.queueOpen ? undefined : "nowplaying"} class:float={playingFloat} class:off={!view.nowPlaying && editing} data-column="panel.playing" style={floatStyle(playingFloat) ?? spot("panel.playing")} use:floating={{ store: layout, id: "panel.playing" }}>
        {#if editing}<PanelGrip id="panel.playing" />{/if}
        {#if view.queueOpen}
          <QueuePanel {player} onClose={() => view.closeQueue()} onBack={view.miniFull ? undefined : () => view.setNowPlaying(true)} />
        {:else}
          <NowPlaying
            {player}
            onClose={() => view.setNowPlaying(false)}
            onOpenQueue={() => view.toggleQueue()}
            onArtist={artistLinks ? openArtist : undefined}
            onTitle={titleLinks ? openSong : undefined}
            {view}
            {searchOn}
            onFullScreen={() => view.setFullScreen(true)}
            onMiniFull={() => view.setMiniFull(!view.miniFull)}
            mini={view.miniFull}
            also={squeezed}
          />
        {/if}
        {#if playingFloat}<div class="float-corner" aria-hidden="true"></div><StickyGlass floating />{/if}
      </div>
    {/if}
    {#if player}
      {#each ownPanels.filter((p) => layout.float(p) || drawnIn(p) >= 0) as id (id)}
        {@const box = layout.float(id)}
        <div class="right own" class:float={box} class:off={editing && layout.isHidden(id)} data-column={id} style={floatStyle(box) ?? spot(id)} use:floating={{ store: layout, id }}>
          {#if editing}<PanelGrip {id} />{/if}
          {#if id === "card.next"}
            <QueuePanel {player} onClose={() => layout.showOwn(id, false)} />
          {:else}
            <OwnPanel
              {id}
              cur={player.current}
              {player}
              {view}
              {searchOn}
              onClose={() => layout.showOwn(id, false, true)}
              onArtist={artistLinks ? openArtist : undefined}
              onTitle={titleLinks ? openSong : undefined}
              onFullScreen={() => view.setFullScreen(true)}
            />
          {/if}
          {#if box}<div class="mover" aria-hidden="true"></div><div class="float-corner" aria-hidden="true"></div><StickyGlass floating />{/if}
        </div>
      {/each}
      {#each ownColumns as c (c[0])}
        <div
          class="handle"
          style={gapOf(drawn.indexOf(c))}
          role="separator"
          aria-orientation="vertical"
          aria-label="Resize column (double-click to reset)"
          onpointerdown={(e) => startResize(e, c[0])}
          onpointermove={(e) => resizeOwn(e, c)}
          onpointerup={stopResize}
          onpointercancel={stopResize}
          onlostpointercapture={stopResize}
          ondblclick={() => layout.size("widths", { [c[0]]: OWN_WIDTH })}
        ></div>
      {/each}
      {#each places.splits as s (`${s.above} ${s.below}`)}
        <div
          class="split"
          style={`grid-column:${s.column};grid-row:${s.row}`}
          role="separator"
          aria-orientation="horizontal"
          aria-label="Resize panels"
          onpointerdown={(e) => (e.preventDefault(), e.currentTarget.setPointerCapture(e.pointerId))}
          onpointermove={(e) => split(e, s)}
        ></div>
      {/each}
    {/if}
  </div>
  {/if}
  {#if player && (view.bassStrip || editing)}
    <!-- The bass visualizer; it steps back with the waveform in full screen. -->
    <div class="wave-strip bass-strip" bind:clientHeight={rowHeights.bass} data-row="row.bass" style:order={row("row.bass")}>{#if editing}<PanelGrip id="row.bass" />{/if}{#if view.bassStrip}<BassStrip {player} offsetMs={reactor?.enabled ? reactor.offsetMs : 0} />{/if}</div>
  {/if}
  {#if player && (view.wideWaveform || editing)}
    <div class="wave-strip" bind:clientHeight={rowHeights.wave} data-row="row.wave" style:order={row("row.wave")}>{#if editing}<PanelGrip id="row.wave" />{/if}{#if view.wideWaveform}<Waveform {player} variant="wide" comments={searchOn && view.waveComments} />{/if}</div>
  {/if}
  {#if player}
    <div class="bar-row" bind:clientHeight={rowHeights.bar} data-row="row.bar" style:order={row("row.bar")}>
    {#if editing}<div class="bar-grip"><PanelGrip id="row.bar" /></div>{/if}
    <PlayerBar
      onSound={sound ? () => view.openSound() : undefined}
      onSoundPopup={(open) => (soundPopup = open)}
      {player}
      {downloadsOn}
      queueOpen={queueShown}
      nowPlayingOpen={view.nowPlaying && !view.queueOpen}
      onToggleQueue={toggleQueue}
      onToggleNowPlaying={() => view.setNowPlaying(!(view.nowPlaying && !view.queueOpen))}
      fullScreen={view.fullScreen}
      onToggleFullScreen={() => view.setFullScreen(!view.fullScreen)}
      bassStrip={view.bassStrip}
      onToggleBass={() => view.setBassStrip(!view.bassStrip)}
      wideWaveform={view.wideWaveform}
      onToggleWaveform={() => view.setWideWaveform(!view.wideWaveform)}
      onArtist={artistLinks ? openArtist : undefined}
      onTitle={titleLinks ? openSong : undefined}
    />
    </div>
  {/if}
  {#if layout.drag}
    <!-- Where the held piece would go, and its name at the pointer. -->
    {@const d = layout.drag}
    {#if d.target}
      <div class="drop-mark" class:panel={d.panel} style={`left:${d.target.x}px;top:${d.target.y}px;width:${d.target.width}px;height:${d.target.height}px`}></div>
    {/if}
    <div class="held-name" style={`left:${d.x}px;top:${d.y}px`}>{d.name}</div>
  {/if}
</div>

{#if tour.open}
  <Tour
    {modules}
    song={player?.current?.kind ?? null}
    sounding={!!player?.current && player.playing && !player.view?.starting && !player.view?.loading && player.view?.sounding !== false}
    pages={inPanel.filter((s) => ["songs", "later", "discover"].includes(s.id) && layout.show("pages", (p) => p === `page.${s.id}` && !layout.isHidden(p)).length).map((s) => s.label)}
    gone={tourGone}
    hidden={view.fullScreen || editing}
  />
{/if}
{#if palette?.open}
  <CommandPalette
    {palette}
    context={{
      view,
      library,
      undo,
      player,
      playlists,
      autos,
      later,
      ratings,
      privacy,
      battles,
      artists,
      songCredits,
      layout: layoutOn ? layout : null,
      reactor,
      scrobbling,
      discordPresence,
      modules,
      screens,
      search: searchOn ? search : undefined,
      locate: () => void locatePlaying(),
      queue: { open: queueShown, toggle: toggleQueue },
      openSong: titleLinks ? (item) => void openSong(item) : undefined,
      createPlaylist: () => void createPlaylist(),
      createFolder: () => void createFolder(),
      playFromPanel: (what) => void playFromPanel(what),
      playSite: sitesOn && player ? (p) => void playSite(p) : undefined,
    }}
  />
{/if}
{#if library.sameAsks.length > 0}
  <SameSongPrompt {library} />
{:else if library.prompts.length > 0}
  <DownloadPrompt {library} />
{/if}
{#if metadata?.asking}
  {#key metadata.asking}
    <LookUpMetadata {metadata} />
  {/key}
{/if}
{#if resolve?.finding}
  {#key resolve.finding}
    <FindCopy {resolve} song={resolve.finding} />
  {/key}
{/if}
{#if tagEditor?.asking}
  {#key tagEditor.asking}
    <EditTags editor={tagEditor} {library} {metadata} review={credits?.marked ?? new Set()} />
  {/key}
{/if}
{#if lyrics?.asking}
  {#key lyrics.asking}
    <TranslationDownload {lyrics} ask={lyrics.asking} />
  {/key}
{/if}
{#if lyrics?.editing}
  {#key lyrics.editing}
    <EditLyrics {lyrics} {player} song={lyrics.editing} />
  {/key}
{/if}
{#if lyrics?.lookingUp}
  {#key lyrics.lookingUp}
    <LookUpLyrics {lyrics} song={lyrics.lookingUp} />
  {/key}
{/if}
{#if friendLists?.sharing}
  {#key friendLists.sharing.id}
    <SharePlaylist shared={friendLists} playlist={friendLists.sharing} />
  {/key}
{/if}
{#if friendLists?.joining}
  <JoinPlaylist shared={friendLists} onOpen={(id, name) => view.openPlaylist({ id, name })} />
{/if}
{#if lyrics?.sharing}
  {#key lyrics.sharing}
    <ShareLyrics {lyrics} song={lyrics.sharing} />
  {/key}
{/if}
{#if library.infoFor != null}
  <SongInfo
    trackId={library.infoFor}
    {player}
    onClose={() => (library.infoFor = null)}
    onArtist={artistLinks
      ? (a, name) => {
          library.infoFor = null;
          openArtist(a, name);
        }
      : undefined}
  />
{/if}
{#if songCredits?.adding}
  {#key songCredits.adding}
    <AddProducer store={songCredits} />
  {/key}
{/if}
{#if ratings?.asking}
  <RatePopover {ratings} />
{/if}
{#if battles?.asking}
  <BattleStart {battles} />
{/if}
{#if menus.open}
  <RowMenu x={menus.open.x} y={menus.open.y} items={menus.open.items} title={menus.open.title} onClose={() => (menus.open = null)} />
{/if}
{#if player && player.view?.error && dismissedError !== player.view.error}
  <PlayerError
    {below}
    error={player.view.error}
    onRetry={() => {
      const uid = player.current?.uid;
      if (uid != null) void player.jump(uid);
    }}
    onSkip={() => void player.next()}
    onDismiss={() => (dismissedError = player.view?.error ?? null)}
  />
{/if}
{#if highlights?.marking}
  <Toast {below} text="Drag to mark a part, or pull an end" stay onDone={() => highlights.stopMarking()} action={{ label: "Done", run: () => highlights.stopMarking() }} />
{:else if undo.toast && !checklists.open}
  {#key undo.toast.id}
    <Toast {below} text={undo.toast.text} onDone={() => undo.dismiss()} action={{ label: "Undo", run: () => void undo.undo() }} />
  {/key}
{:else if player?.notice && rawOf(player.notice)}
  <Toast {below} text={player.notice} onDone={() => player && (player.notice = null)} />
{:else if library.notice}
  <Toast {below} text={library.notice} onDone={() => (library.notice = null)} />
{/if}

<style>
  .react-edge {
    position: fixed;
    inset: 0;
    z-index: 1;
    pointer-events: none;
    background: radial-gradient(ellipse 75% 75% at 50% 50%, transparent 60%, var(--accent, var(--color-accent-fallback)) 135%);
    mix-blend-mode: var(--glow-blend);
    opacity: min(0.7, calc(var(--react-hi, 0) * 0.45));
  }
  .react-bloom {
    position: fixed;
    inset: 0;
    z-index: 1;
    pointer-events: none;
    background: radial-gradient(ellipse 80% 55% at 50% 100%, var(--accent, var(--color-accent-fallback)), transparent 70%);
    mix-blend-mode: var(--glow-blend);
    opacity: min(0.85, calc(var(--react-glow, 0) * 0.12));
  }
  /* Outside full view they also lie over the column heads that stay put while
     a list scrolls (1 and 2), so those are lit like everything around them.
     Menus, dialogs and tips stay above. */
  .shell:not(.full) > .react-edge,
  .shell:not(.full) > .react-bloom {
    z-index: 4;
  }
  .shell {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  /* Full screen paints the song's art behind everything, the player bar too. */
  .shell.full {
    isolation: isolate;
  }
  .shell.full > .bar-row,
  .shell.full > .wave-strip {
    transition: opacity var(--duration-slow) var(--ease);
  }
  .shell.idle > .bar-row {
    opacity: 0;
  }
  /* The waveform is part of the show: it only steps back a little. */
  .shell.idle > .wave-strip {
    opacity: 0.7;
  }
  .shell.idle,
  .shell.idle :global(*) {
    cursor: none;
  }
  /* In full screen, menus and panels are frosted: a hint of the song's colour
     shows through, and the text stays easy to read. */
  .shell.full :global(.full .panel) {
    background: var(--color-frost);
    backdrop-filter: blur(var(--space-6));
  }
  .shell.full :global(.menu) {
    --color-float: var(--color-frost);
    --float-filter: blur(var(--space-6));
  }
  /* Intense and Feel it: a small jolt on the hardest kicks (React module): in full screen, or everywhere if the user asks. */
  .shell.full,
  .shell.punchall {
    transform: translate(calc(var(--react-shake-x, 0) * var(--space-1)), calc(var(--react-shake-y, 0) * var(--space-1)));
  }
  .body {
    position: relative;
    flex: 1;
    min-height: 0;
    /* lib/panelgrid.ts gives each panel its place. */
    display: grid;
    padding: 0 var(--panel-gap) var(--panel-gap);
  }
  .left {
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .left.bar {
    flex: none;
    width: var(--library-rail-width);
  }
  .left > :global(.panel) {
    flex: 1;
    min-height: 0;
  }
  .expanded {
    min-width: 0;
    min-height: 0;
    display: flex;
  }
  /* A panel lifted off the window's edge: over the page, under
     menus and dialogs. Its heading moves it and its corner resizes it. */
  .float {
    position: fixed;
    z-index: 8;
    min-width: 0;
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-float);
  }
  .float :global(.panel header),
  .float :global(.panel .head) {
    cursor: move;
    touch-action: none;
  }
  .float-corner {
    position: absolute;
    right: 0;
    bottom: 0;
    width: var(--space-5);
    height: var(--space-5);
    cursor: nwse-resize;
    touch-action: none;
  }
  /* While the layout is edited, each panel has its handle above it. */
  .left > :global(.grip),
  .right > :global(.grip) {
    margin-bottom: var(--space-3);
  }
  .off > :global(.panel) {
    opacity: 0.35;
  }
  .editing :global(.panel > header),
  .editing :global(.panel > .head) {
    display: none;
  }
  .bar-row {
    flex: none;
  }
  .bar-grip {
    padding: 0 var(--space-5) var(--space-3);
  }
  .drop-mark {
    position: fixed;
    z-index: 12;
    border-radius: var(--radius-pill);
    background: var(--accent, var(--color-accent-fallback));
    pointer-events: none;
  }
  .drop-mark.panel {
    border: var(--drop-line) solid var(--accent, var(--color-accent-fallback));
    border-radius: var(--radius-lg);
    background: color-mix(in srgb, var(--accent, var(--color-accent-fallback)) 18%, transparent);
  }
  .held-name {
    position: fixed;
    z-index: 12;
    margin: var(--space-4) 0 0 var(--space-4);
    padding: var(--space-2) var(--space-4);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-sm);
    background: var(--color-float, var(--color-surface-raised));
    backdrop-filter: var(--float-filter, none);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    white-space: nowrap;
    pointer-events: none;
  }
  /* With no screens to list, the bar beside the expanded library is only its
     download card, and nothing at all while that has nothing to say. */
  .left.bar > :global(:first-child:not(aside)) {
    flex: none;
    margin-top: auto;
  }
  .left.bar:not(:has(> *)) {
    display: none;
  }
  /* The strip above a floating part's own heading moves it too. */
  .mover {
    position: absolute;
    inset: 0 0 auto;
    height: var(--space-5);
    cursor: move;
    touch-action: none;
  }
  .editing .own > :global(.panel) {
    pointer-events: none;
  }
  .split {
    z-index: 2;
    height: var(--panel-gap);
    cursor: row-resize;
    touch-action: none;
    user-select: none;
  }
  .handle {
    cursor: col-resize;
    touch-action: none;
    user-select: none;
  }
  /* With a panel hidden its edge is wider, so it can be found, and hovering it
     pops a short accent line out of the window edge: click or drag to bring the panel back. */
  .handle.edge {
    position: absolute;
    z-index: 2;
    inset: 0 auto var(--panel-gap) 0;
    width: var(--space-5);
  }
  .handle.edge.right-handle {
    inset: 0 0 var(--panel-gap) auto;
  }
  /* A short rounded accent line that pops out from the very edge of the window
     into the gap beside the main panel while the edge is hovered. */
  .handle.edge::before {
    --pill: calc(var(--space-1) * 2);
    content: "";
    position: absolute;
    top: 50%;
    left: calc((var(--panel-gap) - var(--pill)) / 2);
    width: var(--pill);
    height: calc(var(--control-size) * 2);
    border-radius: var(--radius-pill);
    background: var(--accent, var(--color-accent-fallback));
    opacity: 0;
    transform: translate(calc(-1 * var(--panel-gap)), -50%);
    pointer-events: none;
    transition:
      opacity var(--duration-normal) var(--ease),
      transform var(--duration-normal) var(--ease);
  }
  .handle.edge.right-handle::before {
    left: auto;
    right: calc((var(--panel-gap) - var(--pill)) / 2);
    transform: translate(var(--panel-gap), -50%);
  }
  .handle.edge:hover::before {
    opacity: 1;
    transform: translate(0, -50%);
  }
  .handle.edge {
    cursor: pointer;
  }
  .content {
    min-width: 0;
    min-height: 0;
    overflow: clip;
    display: flex;
    flex-direction: column;
  }
  .wave-strip {
    flex: none;
    padding: 0 var(--space-5) var(--space-2);
  }
  .right {
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .right > :global(.panel) {
    flex: 1;
    min-height: 0;
  }
</style>
