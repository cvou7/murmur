// What the command palette can find and do. Everything here is
// something the app already does elsewhere; a module that is off passes
// null, and its entries don't exist.

import { isTauri } from "@tauri-apps/api/core";
import { tick } from "svelte";
import type { MenuEntry } from "../components/RowMenu.svelte";
import { get } from "./api";
import { sendFeedback } from "./feedback";
import { nameKey, type Artists } from "./artists.svelte";
import type { AutoPlaylists } from "./autoplaylists.svelte";
import type { Battles } from "./battle.svelte";
import type { DiscordPresence } from "./discordpresence.svelte";
import { libraryGo } from "./goto";
import { isCard, PIECE_NAMES, READY_LAYOUTS, stacks } from "./layout";
import type { LayoutStore } from "./layout.svelte";
import type { Later } from "./later.svelte";
import type { Library } from "./library.svelte";
import { linkIntent } from "./linkintent.svelte";
import type { IconName, ScreenDef } from "./modules";
import { localAlbum, localAlbumId, rowSpec } from "./pages";
import type { Kind, Searchable } from "./palette";
import { nextRepeat, type Player } from "./player.svelte";
import { startTour } from "./tour.svelte";
import type { Playlists } from "./playlists.svelte";
import type { Privacy } from "./privacy.svelte";
import type { Ratings } from "./ratings.svelte";
import type { SongCreditsStore } from "./songcredits.svelte";
import type { Reactor } from "./react.svelte";
import type { Scrobbling } from "./scrobbling.svelte";
import { addQueueItem, playlistItems, queueIds, songMenu, trackSong } from "./songmenu";
import { hasFile } from "./track";
import type { ItemSpec, OnAdd, PlaylistRef, QueueItem, SitePlaylist, Track } from "./types";
import type { Undo } from "./undo.svelte";
import type { View } from "./view.svelte";
import type { ComponentProps } from "svelte";
import type Icon from "../components/Icon.svelte";

export interface PaletteContext {
  view: View;
  library: Library;
  undo: Undo;
  player: Player | null;
  playlists: Playlists | null;
  autos: AutoPlaylists | null;
  later: Later | null;
  ratings: Ratings | null;
  privacy: Privacy | null;
  battles: Battles | null;
  artists: Artists | null;
  /** Null (or left out) with the song credits module off. */
  songCredits?: SongCreditsStore | null;
  /** Null with the layout module off. */
  layout?: LayoutStore | null;
  /** The queue, wherever the layout has it. */
  queue?: { open: boolean; toggle: () => void };
  reactor: Reactor | null;
  scrobbling: Scrobbling | null;
  discordPresence: DiscordPresence | null;
  modules: readonly string[];
  screens: readonly ScreenDef[];
  /** Searches online; absent when the search module is off. */
  search?: (query: string) => void;
  locate: () => void;
  /** The playing song's own page; absent when no module has pages. */
  openSong?: (item: QueueItem) => void;
  createPlaylist: () => void;
  createFolder: () => void;
  playFromPanel: (what: { playlist: number } | { folder: number }) => void;
  playSite?: (p: SitePlaylist) => void;
}

export interface PaletteItem extends Searchable {
  id: string;
  kind: Kind;
  icon: ComponentProps<typeof Icon>["name"];
  /** A library song to show the cover of. */
  trackId?: number;
  /** An on/off setting: shown with the switch. */
  on?: boolean;
  /** The key that does the same without the palette. */
  keys?: string;
  /** The words for what Enter does, when "Open" or "Run" wouldn't say it. */
  verb?: string;
  run: () => void;
  /** Shift+Enter: add to the queue. */
  queue?: () => void;
  /** Ctrl+Enter: play. */
  play?: () => void;
  /** Tab: the app's own menu for it. */
  menu?: () => Promise<MenuEntry[]>;
  /** The menu's heading, when the item's own name doesn't fit. */
  menuTitle?: string;
}

// Controls that newer features give the view, the player and the library.
// They're looked for while the app runs, so each gets its command as soon as
// its feature is in, and there's nothing to see before.
interface NewerView {
  setMiniFull?: (on: boolean) => void;
  miniFull?: boolean;
  setLibraryExpanded?: (on: boolean) => void;
  libraryExpanded?: boolean;
  setLibraryTab?: (tab: "albums" | "artists") => void;
  setBassStrip?: (on: boolean) => void;
  bassStrip?: boolean;
  setWaveComments?: (on: boolean) => void;
  waveComments?: boolean;
  setCorners?: unknown;
}
interface NewerPlayer {
  setSleep?: (minutes: number | null) => unknown;
  view: { sleep_ends_at?: number | null } | null;
}
interface NewerLibrary {
  startMix?: (seed: { kind: "song"; track_id: number } | { kind: "song"; url: string; title: string | null; artist: string | null; cover_url: string | null }) => void;
}
const newer = (view: View) => view as unknown as NewerView;

/** The minutes the player bar's sleep timer offers. */
const SLEEP_MINUTES = [15, 30, 45, 60, 90];

const playable = (t: Track, library: Library) => (hasFile(t) || t.source_url != null) && !library.isGone(t);

/** Gets out of what covers the pages: full screen and the like. */
function leave(c: PaletteContext) {
  c.view.setFullScreen(false);
  newer(c.view).setMiniFull?.(false);
  newer(c.view).setLibraryExpanded?.(false);
}

/** Leaves full screen first, so the page that opens can be seen. */
function shows(c: PaletteContext, open: () => void): () => void {
  return () => {
    leave(c);
    open();
  };
}

/** Opens Settings and scrolls to one of its headings. */
async function openSettings(c: PaletteContext, heading: string) {
  leave(c);
  c.view.go("settings");
  // Settings reads from the backend as it opens: sections appear and grow for
  // a moment, so the heading is brought back to the top until they've settled.
  let touched = false;
  const stop = () => (touched = true);
  window.addEventListener("wheel", stop, { once: true, passive: true });
  window.addEventListener("pointerdown", stop, { once: true });
  for (let i = 0; i < 16 && !touched && c.view.screen === "settings"; i++) {
    await tick();
    const found = document.getElementById(heading);
    const section = found?.closest<HTMLElement>("[data-section]")?.dataset.section;
    if (section) c.view.settingsSection = section;
    for (let fold = found?.closest("details"); fold; fold = fold.parentElement?.closest("details") ?? null) fold.open = true;
    await tick();
    found?.scrollIntoView?.({ block: "start" });
    await new Promise((r) => setTimeout(r, 50));
  }
  window.removeEventListener("wheel", stop);
  window.removeEventListener("pointerdown", stop);
}

/** The queued song that's playing, as commands. */
function currentCommands(c: PaletteContext, out: PaletteItem[]) {
  const { player, playlists } = c;
  const now = player?.current;
  if (!player || !now) return;
  const sub = [now.title, now.artist].filter(Boolean).join(" · ");
  const add = (id: string, title: string, icon: PaletteItem["icon"], run: () => void, more: Partial<PaletteItem> = {}) =>
    out.push({ id: `now:${id}`, kind: "command", title, sub, icon, run, ...more });
  if (playlists) {
    const items = async () => playlistItems(playlists, (p: PlaylistRef) => addQueueItem(playlists, now, p), queueIds(now));
    add("playlist", "Add playing song to a playlist", "playlist-add", () => {}, { menu: items, verb: "Choose", menuTitle: "Add to playlist" });
  }
  const sleeper = player as unknown as NewerPlayer;
  if (sleeper.setSleep) {
    const running = !!sleeper.view?.sleep_ends_at;
    const offLabel = "Sleep timer off";
    const times = async (): Promise<MenuEntry[]> => [
      ...(running ? [{ label: offLabel, run: () => void sleeper.setSleep!(null) }] : []),
      ...SLEEP_MINUTES.map((m) => ({ label: `In ${m} minutes`, run: () => void sleeper.setSleep!(m) })),
    ];
    out.push({ id: "now:sleep", kind: "command", title: "Sleep timer", sub: running ? "On" : "Pause after a while", keywords: "stop pause later minutes night", icon: "history", run: () => {}, menu: times, verb: "Choose" });
  }
  const mix = (c.library as unknown as NewerLibrary).startMix;
  if (mix) {
    const seed =
      now.kind === "track"
        ? ({ kind: "song", track_id: now.track_id } as const)
        : ({ kind: "song", url: now.url, title: now.title, artist: now.artist, cover_url: now.cover_url } as const);
    add("mix", "Start a mix from the playing song", "shuffle", shows(c, () => mix(seed)), { keywords: "radio similar discover" });
  }
  const openSong = c.openSong;
  if (openSong) add("page", "Go to the playing song", "forward", shows(c, () => openSong(now)), { keywords: "album artist page" });
  if (c.library.editLyrics) {
    const { title, artist, duration } = now;
    const song = now.kind === "track" ? { kind: "track" as const, track_id: now.track_id } : { kind: "stream" as const, url: now.url };
    add("lyrics", "Edit lyrics of playing song", "lyrics", () => c.library.editLyrics!({ title: title ?? "", artist, duration, ...song }), { keywords: "write words time" });
  }
  if (c.ratings) add("rate", "Rate playing song", "star", () => c.ratings!.rateNow++, { keywords: "rating score", keys: "R" });
  if (now.kind === "track") {
    const id = now.track_id;
    add("info", "Song info for playing song", "info", () => (c.library.infoFor = id), { keywords: "details file" });
    if (c.library.lookUp) add("lookup", "Look up metadata for playing song", "tag", () => c.library.lookUp!([id]), { keywords: "fix details" });
    if (c.library.editTags) add("tags", "Edit tags of playing song", "edit", () => c.library.editTags!([id]));
  }
  add("locate", "Locate playing song", "locate", shows(c, c.locate), { keywords: "find show where current", keys: "Ctrl+L" });
}

function commands(c: PaletteContext): PaletteItem[] {
  const { view, library, player, playlists, autos } = c;
  const on = (m: string) => c.modules.includes(m);
  const out: PaletteItem[] = [];
  const add = (id: string, title: string, icon: PaletteItem["icon"], run: () => void, more: Partial<PaletteItem> = {}) =>
    out.push({ id: `cmd:${id}`, kind: "command", title, icon, run, ...more });

  if (player) {
    const v = player.view;
    if (player.current) {
      add("toggle", v?.playing ? "Pause" : "Play", v?.playing ? "pause" : "play", () => void player.toggle(), { keywords: "resume pause play stop music", keys: "Space" });
      add("next", "Next song", "next", () => void player.next(), { keywords: "skip forward", keys: "Ctrl+→" });
      add("previous", "Previous song", "previous", () => void player.previous(), { keywords: "back last", keys: "Ctrl+←" });
      add("stopafter", "Stop after this song", "stop", () => void player.setStopAfter(!v?.stop_after), { on: !!v?.stop_after });
    }
    if (player.current && on("highlights")) {
      add("highlights", "Highlights only", "waveform", () => void player.setHighlightsOnly(!v?.highlights_only), {
        on: !!v?.highlights_only,
        keywords: "favorite parts skip",
      });
    }
    add("shuffle", "Shuffle", "shuffle", () => void player.setShuffle(!v?.shuffle), { on: !!v?.shuffle, keywords: "random order" });
    const repeat = v?.repeat ?? "off";
    const names = { off: "off", all: "all", one: "one song" };
    add("repeat", `Repeat: ${names[nextRepeat(repeat)]}`, "repeat", () => void player.cycleRepeat(), { sub: `Now ${names[repeat]}`, keywords: "loop" });
    add("mute", "Mute", v?.muted ? "mute" : "volume", () => void player.setMuted(!v?.muted), { on: !!v?.muted, keywords: "unmute silence volume sound" });
    const step = (by: number) => void player.setVolume(Math.min(100, Math.max(0, (player.view?.volume ?? 0) + by)));
    add("louder", "Volume up", "volume", () => step(10), { keywords: "louder" });
    add("quieter", "Volume down", "volume", () => step(-10), { keywords: "quieter softer" });
    add("queue", "Queue", "queue", c.queue?.toggle ?? (() => view.toggleQueue()), { on: c.queue?.open ?? view.queueOpen, keywords: "up next show hide" });
    // The mini full view takes the panel's place, as the player bar's button knows.
    const mini = !!newer(view).miniFull;
    const panel = view.nowPlaying && !view.queueOpen && !mini;
    add("nowplaying", "Now Playing panel", "panel", shows(c, () => view.setNowPlaying(mini || !panel)), {
      on: panel,
      keywords: "lyrics show hide right",
    });
    add("full", "Full screen", view.fullScreen ? "fullscreen-exit" : "fullscreen", () => view.setFullScreen(!view.fullScreen), { on: view.fullScreen });
    add("wave", "Wide waveform", "waveform", () => view.setWideWaveform(!view.wideWaveform), { on: view.wideWaveform, keywords: "show hide strip" });
    add("fade", "Fade controls in full screen", "fullscreen", () => view.setIdleFade(!view.idleFade), { on: view.idleFade, keywords: "idle hide" });
  }
  currentCommands(c, out);
  const extra = newer(view);
  if (player && extra.setMiniFull) {
    add("mini", "Mini full view", "panel", () => (view.setFullScreen(false), extra.setMiniFull!(!extra.miniFull)), { on: !!extra.miniFull, keywords: "now playing middle big cover" });
  }
  if (player && extra.setBassStrip) {
    add("bass", "Bass visualizer", "waveform", () => extra.setBassStrip!(!extra.bassStrip), { on: !!extra.bassStrip, keywords: "strip show hide" });
  }
  if (player && extra.setWaveComments && c.search) {
    add("wavecomments", "Comments on the waveform", "waveform", () => extra.setWaveComments!(!extra.waveComments), { on: !!extra.waveComments, keywords: "soundcloud timed" });
  }
  if (c.artists && extra.setLibraryExpanded) {
    add("expand", "Expanded library", "sidebar", () => {
      const to = !extra.libraryExpanded;
      leave(c);
      if (to) view.setPanelHidden(false);
      extra.setLibraryExpanded!(to);
    }, { on: !!extra.libraryExpanded, keywords: "big albums artists" });
  }
  if (c.artists && extra.setLibraryTab) {
    for (const [tab, title] of [["albums", "Albums in your library"], ["artists", "Artists in your library"]] as const) {
      add(tab, title, tab === "albums" ? "disc" : "artist", shows(c, () => {
        view.setPanelHidden(false);
        view.setPanelRail(false);
        extra.setLibraryTab!(tab);
      }), { keywords: "list show" });
    }
  }
  // The "?" sheet of shortcuts opens the way its key opens it.
  if (extra.setCorners) {
    add("shortcuts", "Keyboard shortcuts", "info", () => setTimeout(() => document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "?", bubbles: true }))), { keywords: "keys help hotkeys", keys: "?" });
  }

  // Only the desktop app knows its version, which goes into the report.
  if (isTauri()) {
    add("feedback", "Send feedback", "external", () => void sendFeedback().then((said) => said && library.say(said), (e) => library.say(e)), { sub: "Opens GitHub in your browser", keywords: "bug idea report problem issue help" });
  }
  add("tour", "Show the tour", "info", shows(c, startTour), { keywords: "guide help walkthrough how to start" });
  add("panel", "Your library panel", "sidebar", shows(c, () => view.setPanelHidden(!view.panelHidden)), { on: !view.panelHidden, keywords: "sidebar show hide left" });
  const layout = c.layout;
  if (layout) {
    add("layout", "Edit layout", "layout", () => layout.start(), { keywords: "customize arrange move hide panels buttons float dock top bar views icons" });
    // Switching between layouts matters once there's one to switch to.
    if (layout.saved.length || !layout.isCurrent(null)) add("layout:default", "Layout: Default", "layout", () => layout.use(null), { keywords: "reset switch" });
    for (const s of READY_LAYOUTS) add(`layout:${s.name}`, `Layout: ${s.name}`, "layout", () => layout.use(s), { keywords: "switch ready-made" });
    // The way back for a part of Now Playing whose panel was closed.
    if (player) {
      for (const p of stacks(layout.current).flat()) {
        // "Queue" does it for the queue.
        if (isCard(p) && p !== "card.next") add(`own:${p}`, `${PIECE_NAMES[p]} panel`, "panel", shows(c, () => layout.showOwn(p, layout.isHidden(p))), { on: !layout.isHidden(p), keywords: "show hide" });
      }
    }
    if (layout.saved.length) {
      for (const s of layout.saved) add(`layout:${s.id}`, `Layout: ${s.name}`, "layout", () => layout.use(s), { keywords: "switch" });
    }
  }
  if (view.canBack) add("back", "Back", "back", shows(c, () => view.back()), { keywords: "previous page" });
  if (view.canForward) add("forward", "Forward", "forward", shows(c, () => view.forward()), { keywords: "next page" });
  if (c.undo.canUndo) add("undo", "Undo last change", "undo", () => void c.undo.undo(), { keys: "Ctrl+Z" });

  if (playlists) {
    add("newplaylist", "New playlist", "playlist-add", shows(c, c.createPlaylist), { keywords: "create make add" });
    add("newfolder", "New folder", "folder-add", shows(c, c.createFolder), { keywords: "create make playlist folder" });
  }
  if (autos) {
    add("newauto", "New auto playlist", "playlist-add", shows(c, () => void autos.createBlank().then((a) => a && view.openAuto({ id: a.id, name: a.name }))), {
      keywords: "create smart rules",
    });
  }
  if (on("playlist_import") && playlists) {
    add("importlink", "Import playlist from link", "link", shows(c, () => (linkIntent.open(), view.go("import"))), {
      keywords: "spotify youtube soundcloud apple url add",
    });
  }
  if (c.screens.some((s) => s.id === "import")) {
    add("import", "Import", "import", shows(c, () => view.go("import")), { keywords: "musicbee lastfm listenbrainz history playlist" });
  }
  if (on("organize")) add("organize", "Organize files", "organize", shows(c, () => view.openOrganize(null)), { keywords: "move rename folders" });
  if (on("duplicates")) add("duplicates", "Find duplicates", "disc", shows(c, () => view.openResolve("copies")), { keywords: "copies same song merge" });
  if (on("library")) add("check", "Library check", "warning", shows(c, () => view.go("check")), { keywords: "missing files" });

  if (c.reactor) {
    const r = c.reactor;
    add("react", "React to music", "effects", () => void r.set({ enabled: !r.enabled }), { on: r.enabled, keywords: "effects beat visual" });
  }
  if (c.scrobbling?.connected.length) {
    const s = c.scrobbling;
    add("scrobble", "Scrobbling", s.on ? "scrobble" : "scrobble-off", () => void s.toggle(), { on: s.on, keywords: "lastfm last.fm listenbrainz" });
  }
  if (c.discordPresence?.hasId) {
    const d = c.discordPresence;
    add("discord", "Show on Discord", d.enabled ? "discord" : "discord-off", () => void d.toggle(), { on: d.enabled, keywords: "presence status profile" });
  }
  if (library.downloadsOn) {
    const modes: [OnAdd, string][] = [["ask", "Ask before downloading added songs"], ["always", "Always download added songs"], ["never", "Never download added songs"]];
    for (const [mode, title] of modes) {
      if (library.settings.on_add === mode) continue;
      add(`onadd:${mode}`, title, "download", () => void library.setOnAdd(mode), { keywords: "setting keep local" });
    }
  }
  return out;
}

/** Settings sections, each with the module that brings it. */
const SECTIONS: [heading: string, name: string, module: string, keywords: string][] = [
  ["player-heading", "Player", "playback", "output device speakers headphones normalize volume autoplay similar songs"],
  ["sound-heading", "Sound", "sound", "equalizer eq speed loudness crossfade normalize bass treble"],
  ["parts-heading", "Highlights", "highlights", "favorite parts jump skip mark"],
  ["song-credits-heading", "Song credits", "song_credits", "producer writer"],
  ["library-heading", "Library folders", "library", "add folder music scan"],
  ["duplicates-heading", "Duplicates", "duplicates", "copies"],
  ["downloads-heading", "Downloads", "downloads", "ask always never"],
  ["lyrics-heading", "Lyrics", "lyrics", "word by word karaoke translate translation language romaji latin letters"],
  ["extension-heading", "Browser extension", "extension", "connect chrome firefox youtube soundcloud code"],
  ["phone-heading", "Phone apps", "subsonic", "subsonic android iphone mobile server password"],
  ["react-heading", "React to music", "react", "effects strength rumble shake"],
  ["lastfm-heading", "Last.fm", "lastfm", "scrobble account connect"],
  ["listenbrainz-heading", "ListenBrainz", "listenbrainz", "scrobble account connect token"],
  ["discord-heading", "Discord", "discord", "presence status"],
  ["backup-heading", "Backup", "backup", "restore save copy"],
];

const PAGE_WORDS: Partial<Record<string, string>> = {
  songs: "library all music tracks",
  later: "saved",
  history: "recently played",
  stats: "wrapped recap year most played top",
  discover: "new releases mixes recommendations radio artists",
  resolve: "fix details credits",
  settings: "preferences options",
};

function pages(c: PaletteContext): PaletteItem[] {
  const out: PaletteItem[] = c.screens
    .filter((s) => s.inPanel || s.id === "settings")
    .map((s) => ({
      id: `page:${s.id}`,
      kind: "page",
      title: s.label,
      icon: s.icon as IconName,
      keywords: PAGE_WORDS[s.id],
      run: shows(c, () => c.view.go(s.id)),
    }));
  if (c.screens.some((s) => s.id === "settings")) {
    for (const [heading, name, module, keywords] of SECTIONS) {
      if (!c.modules.includes(module)) continue;
      // With library folders on, duplicates has no section of its own.
      if (module === "duplicates" && c.modules.includes("library")) continue;
      out.push({ id: `page:${heading}`, kind: "page", title: `${name} settings`, icon: "settings", keywords, run: () => void openSettings(c, heading) });
    }
    if (newer(c.view).setCorners) {
      const sections = [
        ["theme-heading", "Theme", "appearance color colour light dark cocoa slate custom accent"],
        ["surface-heading", "Surface", "appearance glass blur transparency frosted liquid seamless outline"],
        ["corners-heading", "Corners", "appearance rounded sharp look"],
      ];
      if (c.player) {
        sections.push(["measure-heading", "Waveform", "appearance height average peaks loudness full-width"]);
        // It only shows during a crossfade.
        if (c.modules.includes("sound")) sections.push(["look-heading", "Cover change", "appearance crossfade fade onion skin pixels mosaic"]);
      }
      // Only the desktop app knows its version, so a browser has no About.
      if (isTauri()) sections.push(["about-heading", "About and updates", "version check update"]);
      for (const [heading, title, keywords] of sections) {
        out.push({ id: `page:${heading}`, kind: "page", title, icon: "settings", keywords, run: () => void openSettings(c, heading) });
      }
    }
  }
  return out;
}

function playlistEntries(c: PaletteContext): PaletteItem[] {
  const { view, playlists, autos, player } = c;
  const out: PaletteItem[] = [];
  if (playlists) {
    for (const p of playlists.list) {
      out.push({
        id: `playlist:${p.id}`,
        kind: "playlist",
        title: p.name,
        sub: "Playlist",
        icon: "playlist",
        run: shows(c, () => view.openPlaylist({ id: p.id, name: p.name })),
        play: player ? () => c.playFromPanel({ playlist: p.id }) : undefined,
      });
    }
    for (const f of playlists.folders) {
      out.push({
        id: `folder:${f.id}`,
        kind: "playlist",
        title: f.name,
        sub: "Folder",
        icon: "folder",
        run: shows(c, () => view.openFolder({ id: f.id, name: f.name })),
        play: player ? () => c.playFromPanel({ folder: f.id }) : undefined,
      });
    }
    // Saved YouTube Music and SoundCloud playlists need search to be read.
    if (c.search) {
      for (const p of playlists.sites) {
        out.push({
          id: `site:${p.id}`,
          kind: "playlist",
          title: p.title,
          sub: p.site === "soundcloud" ? "SoundCloud playlist" : "YouTube Music playlist",
          icon: "playlist",
          run: shows(c, () => view.openWebPlaylist({ site: p.site, id: p.site_id, name: p.title })),
          play: player && c.playSite ? () => c.playSite!(p) : undefined,
        });
      }
    }
  }
  for (const a of autos?.list ?? []) {
    out.push({
      id: `auto:${a.id}`,
      kind: "playlist",
      title: a.name,
      sub: "Auto playlist",
      icon: "playlist",
      run: shows(c, () => view.openAuto({ id: a.id, name: a.name })),
      play: player
        ? () =>
            void get<{ tracks: Track[] }>(`/api/autoplaylists/${a.id}`)
              .then(({ tracks }) => {
                const ids = tracks.filter((t) => playable(t, c.library)).map((t) => t.id);
                if (ids.length) return player.playTracks(ids, 0, { screen: "autoplaylist", auto: { id: a.id, name: a.name } });
              })
              .catch((e) => c.library.say(e))
        : undefined,
    });
  }
  return out;
}

/** Artists and albums of the library (the artists module's index). */
function artistEntries(c: PaletteContext, tracks: readonly Track[]): PaletteItem[] {
  const { view, artists, player } = c;
  if (!artists) return [];
  const out: PaletteItem[] = [];
  const names = new Map<string, string>();
  for (const t of tracks) for (const n of artists.credits[t.id] ?? []) if (!names.has(nameKey(n))) names.set(nameKey(n), n);
  for (const name of names.values()) {
    out.push({
      id: `artist:${name}`,
      kind: "artist",
      title: name,
      sub: "Artist",
      icon: "artist",
      run: shows(c, () => view.openArtist({ site: "local", id: name, name })),
      play: player ? () => void player.playTracks(artists.tracksBy([name]), 0, { screen: "artist", page: { site: "local", id: name, name } }) : undefined,
    });
  }
  return out;
}

/** Producers with a page of their own; one who's also a library artist is
 *  there already. */
function producerEntries(c: PaletteContext): PaletteItem[] {
  const { view, artists, player, songCredits } = c;
  if (!artists || !songCredits) return [];
  return songCredits.producers.flatMap((p) => {
    const page = songCredits.pageOf(p, artists);
    if (page.site === "local" && artists.known(page.id)) return [];
    const n = p.tracks.length;
    return {
      id: `producer:${p.mbid ?? nameKey(p.name)}`,
      kind: "artist" as const,
      title: p.name,
      sub: `Producer · ${n} ${n === 1 ? "song" : "songs"}`,
      icon: "artist" as const,
      run: shows(c, () => view.openArtist({ ...page, name: p.name })),
      play: player ? () => void player.playTracks(p.tracks, 0, { screen: "artist", page: { ...page, name: p.name } }) : undefined,
    };
  });
}

function albumEntries(c: PaletteContext, tracks: readonly Track[]): PaletteItem[] {
  const { view, artists, player, library } = c;
  if (!artists) return [];
  const first = (t: Track) => artists.credits[t.id]?.[0] ?? null;
  // Every album, grouped the way library album pages group them.
  return allAlbums(tracks, first).map((a) => {
    const id = localAlbumId(a.artist, a.title);
    return {
      id: `album:${id}`,
      kind: "album",
      title: a.title,
      sub: a.artist,
      icon: "disc",
      trackId: a.trackId,
      run: shows(c, () => view.openRelease({ site: "local", id, name: a.title })),
      play: player
        ? () => {
            const wanted = player.picking();
            void localAlbum(artists, id)
              .then((r) => {
                if (wanted()) return player.playItems(r.tracks.map((t) => rowSpec(t)).filter((s): s is ItemSpec => s != null));
              })
              .catch((e) => library.say(e));
          }
        : undefined,
    };
  });
}

/** Every album of the library. */
function allAlbums(tracks: readonly Track[], first: (t: Track) => string | null) {
  const albums = new Map<string, { artist: string; title: string; trackId: number }>();
  for (const t of tracks) {
    const artist = t.album ? first(t) : null;
    if (!t.album || !artist) continue;
    const k = `${nameKey(artist)}\u001f${nameKey(t.album)}`;
    if (!albums.has(k)) albums.set(k, { artist, title: t.album, trackId: t.id });
  }
  return [...albums.values()];
}

function songEntries(c: PaletteContext, tracks: readonly Track[]): PaletteItem[] {
  const { view, library, player, playlists } = c;
  return tracks.map((t) => {
    // A song its site removed can still be asked for, as in Songs: the site
    // may have it again. It just isn't queued.
    const reachable = hasFile(t) || t.source_url != null;
    const can = player != null && reachable;
    const gone = library.isGone(t);
    const play = () => void player!.playTracks([t.id], 0, { screen: "songs" }, true);
    return {
      id: `song:${t.id}`,
      kind: "song",
      title: t.title,
      sub: [gone ? "Removed from its site" : reachable ? null : "File missing", t.artist, t.album].filter(Boolean).join(" · ") || null,
      icon: "songs",
      trackId: t.id,
      verb: can ? "Play" : "Song info",
      run: can ? play : () => (library.infoFor = t.id),
      queue: can && !gone ? () => void player!.addToQueue([{ track_id: t.id }]) : undefined,
      play: can ? play : undefined,
      menu: async () =>
        songMenu([trackSong(t, library)], {
          player,
          library,
          playlists,
          later: c.later,
          ratings: c.ratings,
          privacy: c.privacy,
          battles: c.battles,
          play: can ? play : undefined,
          ...libraryGo(t, view, c.artists),
          inPlaylists: playlists ? await playlists.inMenu(t.id, (p, at) => (view.setFullScreen(false), view.openPlaylist(p, at))) : null,
          end: [],
        }),
    };
  });
}

/** The actions and pages: these follow the player and the view. */
export function actionItems(c: PaletteContext): PaletteItem[] {
  return [...commands(c), ...pages(c)];
}

/** What's in the library: kept apart, so playing a song doesn't redo it. */
export function libraryItems(c: PaletteContext, tracks: readonly Track[]): PaletteItem[] {
  return [
    ...playlistEntries(c),
    ...artistEntries(c, tracks),
    ...producerEntries(c),
    ...albumEntries(c, tracks),
    ...songEntries(c, tracks),
  ];
}

/** What shows before anything is typed: the pages and the usual actions. */
export function startGroups(items: readonly PaletteItem[]): { heading: string; items: PaletteItem[] }[] {
  const by = (ids: string[]) => ids.map((id) => items.find((i) => i.id === id)).filter((i): i is PaletteItem => i != null);
  return [
    { heading: "Actions", items: by(["cmd:toggle", "cmd:next", "cmd:shuffle", "now:playlist", "now:rate", "cmd:newplaylist"]) },
    { heading: "Go to", items: items.filter((i) => i.kind === "page" && !i.id.endsWith("-heading")) },
  ].filter((g) => g.items.length);
}

