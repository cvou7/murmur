<script lang="ts">
  import RowMenu from "./RowMenu.svelte";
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
  import { availableScreens, isOn, panelScreens, type ScreenId } from "../lib/modules";
  import { Library, provideLibrary } from "../lib/library.svelte";
  import { Playlists, providePlaylists } from "../lib/playlists.svelte";
  import { Undo } from "../lib/undo.svelte";
  import { Later, provideLater } from "../lib/later.svelte";
  import { Player, providePlayer } from "../lib/player.svelte";
  import { Ratings, provideRatings } from "../lib/ratings.svelte";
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
  import LibraryCheck from "../screens/LibraryCheck.svelte";
  import { Duplicates } from "../lib/duplicates.svelte";
  import ImportScreen from "../screens/Import.svelte";
  import OrganizeScreen from "../screens/Organize.svelte";
  import { Credits, provideCredits } from "../lib/credits.svelte";
  import { Artists, provideArtists } from "../lib/artists.svelte";
  import { get } from "../lib/api";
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
  import LookUpMetadata from "./LookUpMetadata.svelte";
  import { Metadata, provideMetadata } from "../lib/metadata.svelte";
  import EditLyrics from "./EditLyrics.svelte";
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

  let { view, modules }: { view: View; modules: readonly string[] } = $props();

  const screens = $derived(availableScreens(modules));
  // Resolve metadata shows in the panel only while there's something on it (or it's open).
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
  // Modules don't change while the app runs; the shell is rebuilt on reconnect.
  // svelte-ignore state_referenced_locally
  let dismissedError = $state<string | null>(null);
  // A dismissed failure comes back if the same song fails again later.
  $effect(() => {
    if (!player?.view?.error) dismissedError = null;
  });
  const player = isOn(modules, "playback") ? new Player() : null;
  if (player) {
    providePlayer(player);
    player.undo = undo;
  }
  // Each play remembers the screen it started from, for "Locate playing
  // song". Battles and Settings aren't lists to go back to.
  if (player)
    player.playingFrom = () => {
      const here = view.here();
      return here && !["battle", "settings", "check", "resolve", "import", "organize"].includes(here.screen) ? here : null;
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
  // svelte-ignore state_referenced_locally
  const playlists = isOn(modules, "playlists") ? new Playlists(library, undo) : null;
  if (playlists) providePlaylists(playlists);
  // svelte-ignore state_referenced_locally
  const autos = isOn(modules, "autoplaylists") ? new AutoPlaylists(library, undo) : null;
  if (autos) provideAutoPlaylists(autos);
  // svelte-ignore state_referenced_locally
  const later = isOn(modules, "later") ? new Later(library, undo) : null;
  if (later) provideLater(later);
  // svelte-ignore state_referenced_locally
  const credits = isOn(modules, "credits") ? new Credits(library) : null;
  // The screens with an icon of their own in the top bar; null gives all of
  // them one (Settings, Appearance), where there's room beside the search.
  let windowWidth = $state(0);
  const ALL_TABS_FROM = 1120;
  const allTabs = $derived(view.allTabs && windowWidth >= ALL_TABS_FROM);
  const favoriteTabs = $derived<readonly ScreenId[] | null>(allTabs ? null : ["songs", "later", "discover"]);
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
  const crowded = $derived(expanded && view.miniFull && windowWidth > 0 && windowWidth < ROOM_FOR_THREE);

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
  if (sound) provideSound(sound);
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
  }
  // svelte-ignore state_referenced_locally
  const songCredits = isOn(modules, "song_credits") ? new SongCreditsStore() : null;
  if (songCredits) {
    provideSongCredits(songCredits);
    void songCredits.load();
  }

  // svelte-ignore state_referenced_locally
  const palette = isOn(modules, "palette") ? new Palette() : null;

  onMount(() => palette?.listen());

  // A new install gets the tour once the welcome is closed.
  onMount(() => void offerTour());
  // It points at the normal layout, so whatever covers that steps aside.
  $effect(() => {
    if (!tour.open) return;
    untrack(() => {
      if (view.fullScreen) view.setFullScreen(false);
      if (view.miniFull) view.setMiniFull(false);
      if (view.libraryExpanded) view.setLibraryExpanded(false);
    });
  });

  onMount(() => {
    library.start();
    void playlists?.load().then(() => setTimeout(() => void syncSites(), 5000));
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
    return () => {
      library.stop();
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
    // A removed song takes its plays with it, and one added again gets its rating and plays back.
    void ratings?.load();
    void player?.loadPlays();
  });

  // Auto playlists' song counts follow whatever their rules look at.
  let seenAuto = `${library.version}:${playlists?.version}:${ratings?.version}`;
  $effect(() => {
    const v = `${library.version}:${playlists?.version}:${ratings?.version}`;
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
   * in its own order (a folder: all its songs, each once). With shuffle on
   * it starts anywhere, as shuffle would.
   */
  async function playFromPanel(what: { playlist: number } | { folder: number }) {
    if (!player || !playlists) return;
    const wanted = player.picking();
    try {
      const ids = await playlists.playable(what);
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

  // Panel width, dragged by the handle between the panel and the content.
  let dragging = false;
  // After a real drag the button release also counts as a click on the handle; that click must not undo the drag
  // (a panel dragged out of sight would pop straight back).
  let dragMoved = false;
  let dragFromX = 0;
  function startResize(e: PointerEvent) {
    // No text selection or native drag may start under the pointer: that cancels the drag half-way.
    e.preventDefault();
    dragging = true;
    dragMoved = false;
    dragFromX = e.clientX;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function resize(e: PointerEvent) {
    if (!dragging) return;
    // The button was let go somewhere we didn't hear about: the drag is over, don't follow the hover.
    if (e.buttons === 0) {
      dragging = false;
      return;
    }
    if (Math.abs(e.clientX - dragFromX) > 3) dragMoved = true;
    const css = getComputedStyle(document.documentElement);
    const min = parseFloat(css.getPropertyValue("--library-panel-min"));
    const max = parseFloat(css.getPropertyValue("--library-panel-max"));
    const snap = parseFloat(css.getPropertyValue("--library-panel-snap"));
    const hide = parseFloat(css.getPropertyValue("--library-panel-hide"));
    // Dragged narrower than the snap point, the panel clicks into the icon
    // rail, and narrower still it hides; dragged back out, it comes back.
    if (e.clientX < hide) {
      if (!view.panelHidden) view.setPanelHidden(true);
      return;
    }
    if (view.panelHidden) view.setPanelHidden(false);
    if (e.clientX < snap) {
      if (!view.panelRail) view.setPanelRail(true);
      return;
    }
    if (view.panelRail) view.setPanelRail(false);
    view.setPanelWidth(Math.min(max, Math.max(min, e.clientX)));
  }
  function stopResize() {
    dragging = false;
  }

  // The right-hand panel (Now Playing or the queue): drag its left edge to
  // resize; dragged narrower than its minimum, it hides.
  let draggingRight = false;
  function startResizeRight(e: PointerEvent) {
    e.preventDefault();
    draggingRight = true;
    dragMoved = false;
    dragFromX = e.clientX;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  const rightOpen = $derived(view.queueOpen || view.nowPlaying);
  function resizeRight(e: PointerEvent) {
    if (!draggingRight) return;
    if (e.buttons === 0) {
      draggingRight = false;
      return;
    }
    if (Math.abs(e.clientX - dragFromX) > 3) dragMoved = true;
    const css = getComputedStyle(document.documentElement);
    const min = parseFloat(css.getPropertyValue("--now-playing-min"));
    const max = parseFloat(css.getPropertyValue("--now-playing-max"));
    const width = window.innerWidth - e.clientX;
    // Hidden: dragging out far enough brings it back.
    if (!rightOpen) {
      if (width >= min) view.setNowPlaying(true);
      else return;
    }
    if (width < min - parseFloat(css.getPropertyValue("--now-playing-hide-slack"))) {
      draggingRight = false;
      if (view.queueOpen) view.toggleQueue();
      view.setNowPlaying(false);
      return;
    }
    view.setRightWidth(Math.min(max, Math.max(min, width)));
  }
  function stopResizeRight() {
    draggingRight = false;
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
  <ShortcutsSheet playerOn={player != null} {searchOn} ratingsOn={ratings != null} paletteOn={palette != null} onClose={() => (shortcutsOpen = false)} />
{/if}

<svelte:window bind:innerWidth={windowWidth} onkeydown={onKey} onpointerdowncapture={(e) => ratings?.trackPointer(e)} ondragover={onFileOver} ondrop={onFileDrop} />

<div class="shell" class:full={player != null && view.fullScreen} class:punchall={reactor?.punchAll} class:idle={view.fullScreen && fullIdle} style:--accent={player?.accent ?? null}>
  {#if reactor?.enabled}
    <!-- The React module's glow: the cover's colour rising from the player bar on each hit. -->
    <div class="react-bloom" aria-hidden="true"></div>
    <!-- And an edge light that follows the highs. -->
    <div class="react-edge" aria-hidden="true"></div>
  {/if}
  {#if player && view.fullScreen}
    <FullScreen {player} onClose={() => view.setFullScreen(false)} onArtist={artistLinks ? openArtist : undefined} onTitle={titleLinks ? openSong : undefined} onRelease={searchOn ? openRelease : undefined} queueOpen={view.queueOpen} onCloseQueue={() => view.toggleQueue()} onIdle={(idle) => (fullIdle = idle)} idleFade={view.idleFade} onIdleFade={(on) => view.setIdleFade(on)} />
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
    onSettings={settingsOn ? () => view.go("settings") : undefined}
    settingsActive={view.screen === "settings"}
    panelHidden={view.panelHidden}
    wideTabs={allTabs}
    onTogglePanel={panelOn ? () => view.setPanelHidden(!view.panelHidden) : undefined}
  >
    {#snippet tabs()}
      <TopTabs screens={inPanel} favorites={favoriteTabs} active={view.screen} counts={tabCounts} onSelect={(id) => view.go(id)} />
    {/snippet}
  </TopBar>
  <div class="body" class:crowded style:--panel-width={view.panelRail ? "var(--library-rail-width)" : view.panelWidth != null ? `${view.panelWidth}px` : null}>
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
        onPlay={player && playlists ? playFromPanel : undefined}
        activeSite={view.screen === "webplaylist" && view.page ? siteKey(view.page.site as "youtube" | "soundcloud", view.page.id) : null}
        onOpenSite={sitesOn ? (p) => openFrom(as, () => view.openWebPlaylist({ site: p.site, id: p.site_id, name: p.title })) : undefined}
        onPlaySite={sitesOn && player ? (p) => void playSite(p) : undefined}
        onCopySite={sitesOn ? (d, f) => void copySite(d, f) : undefined}
        onAddSiteTo={sitesOn ? (d, to) => void addSiteTo(d, to) : undefined}
        compact={as === "panel" ? view.panelRail : as === "bar" || narrow}
        browse={artists && as !== "list" && as !== "add" ? view : null}
        styles={view}
        listOnly={as === "list"}
        screensOnly={as === "bar"}
        addOnly={as === "add"}
      />
{/snippet}
{#snippet collapsedBar()}
  <div class="left bar" style:--panel-width="var(--library-rail-width)">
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
      <LibraryExpanded
        {view}
        bar={collapsedBar}
        playlistList={playlists || autos ? expandedList : undefined}
        adder={playlists || autos ? expandedAdder : undefined}
        artistPage={view.screen === "artist" ? expandedArtist : undefined}
        playlistPage={["playlist", "folder", "autoplaylist", "webplaylist"].includes(view.screen ?? "") ? expandedPage : undefined}
      />
      {#if view.miniFull}<div class="between"></div>{/if}
    {:else}
    {#if panelOn && !view.panelHidden}
    <div class="left" data-tour="library">
      {@render libraryPanel("panel", false)}
      {#if downloadsOn}
        <DownloadActivity
          {library}
          onOpen={screens.some((s) => s.id === "downloads") ? () => view.go("downloads") : undefined}
        />
      {/if}
      {#if lyrics}
        <TimingActivity {lyrics} compact={view.panelRail} />
      {/if}
    </div>
    {/if}
    <!-- There whenever the panel can be, so a hidden one can be dragged back out from the edge. -->
    {#if panelOn}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
    <div
      class="handle"
      class:edge={view.panelHidden}
      role="separator"
      aria-orientation="vertical"
      aria-label="Resize library panel (drag narrow for icons, narrower to hide; double-click to switch)"
      onpointerdown={startResize}
      onpointermove={resize}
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
    <main class="content" bind:this={main}>
      {#if player && view.miniFull}
        <FullScreen mini {player} onClose={() => view.setMiniFull(false)} onArtist={artistLinks ? openArtist : undefined} onTitle={titleLinks ? openSong : undefined} onRelease={searchOn ? openRelease : undefined} />
      {:else if !screens.some((s) => s.id === view.screen)}
        <!-- A screen whose module is off is never drawn, not even for a moment. -->
      {:else if view.screen === "songs"}
        <Songs {view} onPlaylist={playlists ? (p) => view.openPlaylist(p) : undefined} />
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
      {:else if view.screen === "resolve" && (credits || resolve || duplicates)}
        <ResolveScreen {view} {credits} {resolve} {duplicates} {player} {ratings} {playlists} />
      {:else if view.screen === "battle" && battles}
        {#key view.battle?.id}
          <Battle {view} {battles} fallback={leaveBattle} />
        {/key}
      {:else if view.screen === "check"}
        <LibraryCheck />
      {:else if view.screen === "organize"}
        {#key view.organizeSongs}
          <OrganizeScreen {view} />
        {/key}
      {:else if view.screen === "import"}
        <ImportScreen
          {view}
          {searchOn}
          sources={[...(linkImportOn ? ["link" as const] : []), ...(isOn(modules, "playlists") ? ["murmur" as const] : []), ...(isOn(modules, "musicbee") ? ["musicbee" as const] : []), ...(isOn(modules, "lastfm") ? ["lastfm" as const] : []), ...(isOn(modules, "listenbrainz") ? ["listenbrainz" as const] : [])]}
        />
      {:else if view.screen === "settings"}
        <Settings {view} playbackOn={player != null} searchOn={isOn(modules, "search")} libraryOn={isOn(modules, "library")} organizeOn={isOn(modules, "organize")} musicbeeOn={isOn(modules, "musicbee")} lastfmOn={isOn(modules, "lastfm")} listenbrainzOn={isOn(modules, "listenbrainz")} lyricsOn={isOn(modules, "lyrics")} songCreditsOn={songCredits != null} discordOn={isOn(modules, "discord")} backupOn={isOn(modules, "backup")} reactOn={isOn(modules, "react") && player != null} duplicatesOn={duplicates != null} />
      {/if}
    </main>
    {/if}
    {#if player}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
      <!-- Always there: it resizes the panel, brings a hidden one back, and a double-click resets the width. -->
      <div
        class="handle right-handle"
        class:edge={!rightOpen}
        role="separator"
        aria-orientation="vertical"
        aria-label="Resize side panel (drag narrow to hide, double-click to reset)"
        onpointerdown={startResizeRight}
        onpointermove={resizeRight}
        onpointerup={stopResizeRight}
        onpointercancel={stopResizeRight}
        onlostpointercapture={stopResizeRight}
        onclick={() => {
          if (dragMoved) return (dragMoved = false);
          if (!rightOpen) view.setNowPlaying(true);
        }}
        ondblclick={() => (rightOpen ? view.setRightWidth(null) : view.setNowPlaying(true))}
      ></div>
    {/if}
    {#if player && view.queueOpen}
      <div class="right" style:--right-width={view.rightWidth != null ? `${view.rightWidth}px` : null}>
        <QueuePanel {player} onClose={() => view.closeQueue()} onBack={view.miniFull ? undefined : () => view.setNowPlaying(true)} />
      </div>
    {:else if player && view.nowPlaying}
      <div class="right" data-tour="nowplaying" style:--right-width={view.rightWidth != null ? `${view.rightWidth}px` : null}>
        <NowPlaying
          {player}
          onClose={() => view.setNowPlaying(false)}
          onOpenQueue={() => view.toggleQueue()}
          onArtist={artistLinks ? openArtist : undefined}
          onRelease={searchOn ? openRelease : undefined}
          onTitle={titleLinks ? openSong : undefined}
          {view}
          {searchOn}
          onFullScreen={() => view.setFullScreen(true)}
          onMiniFull={() => view.setMiniFull(!view.miniFull)}
          mini={view.miniFull}
        />
      </div>
    {/if}
  </div>
  {/if}
  {#if player && view.bassStrip}
    <!-- The bass visualizer; it steps back with the waveform in full screen. -->
    <div class="wave-strip bass-strip"><BassStrip {player} offsetMs={reactor?.enabled ? reactor.offsetMs : 0} /></div>
  {/if}
  {#if player && view.wideWaveform}
    <div class="wave-strip"><Waveform {player} variant="wide" comments={searchOn && view.waveComments} /></div>
  {/if}
  {#if player}
    <PlayerBar
      onSound={sound ? () => view.openSound() : undefined}
      {player}
      {downloadsOn}
      queueOpen={view.queueOpen}
      nowPlayingOpen={view.nowPlaying && !view.queueOpen}
      onToggleQueue={() => view.toggleQueue()}
      onToggleNowPlaying={() => view.setNowPlaying(!(view.nowPlaying && !view.queueOpen))}
      fullScreen={view.fullScreen}
      onToggleFullScreen={() => view.setFullScreen(!view.fullScreen)}
      bassStrip={view.bassStrip}
      onToggleBass={() => view.setBassStrip(!view.bassStrip)}
      wideWaveform={view.wideWaveform}
      onToggleWaveform={() => view.setWideWaveform(!view.wideWaveform)}
      onArtist={artistLinks ? openArtist : undefined}
      onRelease={searchOn ? openRelease : undefined}
      onTitle={titleLinks ? openSong : undefined}
      onLocate={locatePlaying}
    />
  {/if}
</div>

{#if tour.open}
  <Tour
    {modules}
    song={player?.current?.kind ?? null}
    sounding={!!player?.current && player.playing && !player.view?.starting && !player.view?.loading && player.view?.sounding !== false}
    pages={inPanel.filter((s) => ["songs", "later", "discover"].includes(s.id)).map((s) => s.label)}
    hidden={view.fullScreen}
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
      reactor,
      scrobbling,
      discordPresence,
      modules,
      screens,
      search: searchOn ? search : undefined,
      locate: () => void locatePlaying(),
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
{#if tagEditor?.asking}
  {#key tagEditor.asking}
    <EditTags editor={tagEditor} {library} {metadata} review={credits?.marked ?? new Set()} />
  {/key}
{/if}
{#if lyrics?.asking}
  {#key lyrics.asking}
    <TranslationDownload {lyrics} lang={lyrics.asking} />
  {/key}
{/if}
{#if lyrics?.editing}
  {#key lyrics.editing}
    <EditLyrics {lyrics} {player} song={lyrics.editing} />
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
{#if ratings?.asking}
  <RatePopover {ratings} />
{/if}
{#if battles?.asking}
  <BattleStart {battles} />
{/if}
{#if menus.open}
  <RowMenu x={menus.open.x} y={menus.open.y} items={menus.open.items} onClose={() => (menus.open = null)} />
{/if}
{#if player && player.view?.error && dismissedError !== player.view.error}
  <PlayerError
    error={player.view.error}
    onRetry={() => {
      const uid = player.current?.uid;
      if (uid != null) void player.jump(uid);
    }}
    onSkip={() => void player.next()}
    onDismiss={() => (dismissedError = player.view?.error ?? null)}
  />
{/if}
{#if undo.toast}
  {#key undo.toast.id}
    <Toast text={undo.toast.text} onDone={() => undo.dismiss()} action={{ label: "Undo", run: () => void undo.undo() }} />
  {/key}
{:else if player?.notice && rawOf(player.notice)}
  <Toast text={player.notice} onDone={() => player && (player.notice = null)} />
{:else if library.notice}
  <Toast text={library.notice} onDone={() => (library.notice = null)} />
{/if}

<style>
  .react-edge {
    position: fixed;
    inset: 0;
    z-index: 1;
    pointer-events: none;
    background: radial-gradient(ellipse 75% 75% at 50% 50%, transparent 60%, var(--accent, var(--color-accent-fallback)) 135%);
    mix-blend-mode: screen;
    opacity: min(0.7, calc(var(--react-hi, 0) * 0.45));
  }
  .react-bloom {
    position: fixed;
    inset: 0;
    z-index: 1;
    pointer-events: none;
    background: radial-gradient(ellipse 80% 55% at 50% 100%, var(--accent, var(--color-accent-fallback)), transparent 70%);
    mix-blend-mode: screen;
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
  .shell.full > :global(footer),
  .shell.full > .wave-strip {
    transition: opacity var(--duration-slow) var(--ease);
  }
  .shell.idle > :global(footer) {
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
  /* A menu takes it on a layer behind: on the menu itself the blur would pin
     the lists that open beside it to the menu. */
  .shell.full :global(.menu) {
    background: transparent;
  }
  .shell.full :global(.menu)::before {
    content: "";
    position: absolute;
    inset: 0;
    z-index: -1;
    border-radius: inherit;
    background: var(--color-frost);
    backdrop-filter: blur(var(--space-6));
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
    display: flex;
    padding: 0 var(--panel-gap) var(--panel-gap);
  }
  /* The mini full view beside the expanded library. */
  .between {
    flex: none;
    width: var(--panel-gap);
  }
  /* With no room for all three, the side panel waits until the library shrinks. */
  .body.crowded :is(.right, .right-handle) {
    display: none;
  }
  .left {
    flex: 0 1 auto;
    width: var(--panel-width, var(--library-panel-width));
    /* Gives way to the main panel in a narrow window, never below its minimum
       (or below the icon rail's own width). */
    min-width: min(var(--panel-width, var(--library-panel-width)), var(--library-panel-min));
    display: flex;
    flex-direction: column;
  }
  .left > :global(:first-child) {
    flex: 1;
    min-height: 0;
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
  .handle {
    flex: none;
    width: var(--panel-gap);
    cursor: col-resize;
    touch-action: none;
    user-select: none;
  }
  /* With a panel hidden its edge is wider, so it can be found, and hovering it
     pops a short accent line out of the window edge: click or drag to bring the panel back. */
  .handle.edge {
    position: relative;
    z-index: 2;
    width: var(--space-5);
    /* The body keeps a gap at the window's edges; the handle reaches back over
       it so the glow starts flush at the window edge. Net width stays zero. */
    margin-left: calc(-1 * var(--panel-gap));
    margin-right: calc(var(--panel-gap) - var(--space-5));
  }
  .handle.edge.right-handle {
    margin-left: calc(var(--panel-gap) - var(--space-5));
    margin-right: calc(-1 * var(--panel-gap));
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
    flex: 1;
    min-width: var(--content-min-width);
    overflow: clip;
    display: flex;
    flex-direction: column;
    background: var(--color-surface);
    border: var(--border-width) solid var(--color-border);
    border-radius: var(--radius-lg);
  }
  .wave-strip {
    flex: none;
    padding: 0 var(--space-5) var(--space-2);
  }
  .right {
    flex: 0 1 auto;
    width: var(--right-width, var(--now-playing-width));
    min-width: min(var(--right-width, var(--now-playing-width)), var(--now-playing-min));
  }
</style>
