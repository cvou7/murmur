// Which screens exist depends on which backend modules are on. A module that
// is off leaves no trace: its screens, panel entries and buttons don't exist.

export type ScreenId =
  | "songs"
  | "downloads"
  | "search"
  | "artist"
  | "release"
  | "webplaylist"
  | "playlist"
  | "folder"
  | "autoplaylist"
  | "later"
  | "history"
  | "stats"
  | "discover"
  | "battle"
  | "resolve"
  | "check"
  | "import"
  | "organize"
  | "settings";

export interface ScreenDef {
  id: ScreenId;
  label: string;
  icon: IconName;
  /** The backend modules the screen belongs to (any one of them is enough),
   *  or null for the core. */
  modules: readonly string[] | null;
  /** Listed in the "Your library" panel. Search opens from the top bar and
   *  Settings from its gear. */
  inPanel: boolean;
}

export type IconName = "songs" | "download" | "back" | "forward" | "search" | "settings" | "playlist" | "folder" | "later" | "history" | "stats" | "artist" | "resolve" | "discover";

/** In the order they appear in the "Your library" panel. */
export const SCREENS: readonly ScreenDef[] = [
  { id: "songs", label: "Songs", icon: "songs", modules: null, inPanel: true },
  { id: "downloads", label: "Downloads", icon: "download", modules: ["downloads"], inPanel: true },
  { id: "later", label: "Listen later", icon: "later", modules: ["later"], inPanel: true },
  // New artists, mixes and new releases (the discovery module). The backend
  // runs it only with search on.
  { id: "discover", label: "Discover", icon: "discover", modules: ["discovery"], inPanel: true },
  // Everything that started playing, newest first (History).
  { id: "history", label: "History", icon: "history", modules: ["playback"], inPanel: true },
  // What was played over a week, month, year or ever, and Wrapped.
  { id: "stats", label: "Stats", icon: "stats", modules: ["stats"], inPanel: true },
  // What's wrong with songs' details, with fixes, the artists the
  // credits module found, and copies of the same song. Listed only
  // while there's something on it; Settings opens it for duplicates too.
  { id: "resolve", label: "Resolve metadata", icon: "resolve", modules: ["metadata", "credits", "duplicates"], inPanel: true },
  { id: "search", label: "Search", icon: "search", modules: ["search"], inPanel: false },
  // Artist and release pages: from the sites (search) and from the library (artists).
  { id: "artist", label: "Artist", icon: "search", modules: ["search", "artists"], inPanel: false },
  { id: "release", label: "Release", icon: "search", modules: ["search", "artists"], inPanel: false },
  // A community playlist from YouTube Music or SoundCloud.
  { id: "webplaylist", label: "Playlist", icon: "playlist", modules: ["search"], inPanel: false },
  // One playlist; the playlists themselves are listed under the screens.
  { id: "playlist", label: "Playlist", icon: "playlist", modules: ["playlists"], inPanel: false },
  // A folder of playlists, listed with them.
  { id: "folder", label: "Folder", icon: "folder", modules: ["playlists"], inPanel: false },
  // An auto playlist, listed with the playlists.
  { id: "autoplaylist", label: "Auto playlist", icon: "playlist", modules: ["autoplaylists"], inPanel: false },
  // A battle, opened from a "Battle" menu item.
  { id: "battle", label: "Battle", icon: "songs", modules: ["battle"], inPanel: false },
  // Missing files, opened from Settings.
  { id: "check", label: "Library check", icon: "songs", modules: ["library"], inPanel: false },
  // Import: playlist links, MusicBee, Last.fm and
  // ListenBrainz. Opened from the library panel's + menu and from Settings.
  { id: "import", label: "Import", icon: "songs", modules: ["playlist_import", "playlists", "musicbee", "lastfm", "listenbrainz"], inPanel: false },
  // Organize files, opened from Settings and the song menu.
  { id: "organize", label: "Organize files", icon: "folder", modules: ["organize"], inPanel: false },
  // Only modules with settings of their own give the Settings screen a reason to exist.
  { id: "settings", label: "Settings", icon: "settings", modules: ["downloads", "playback", "library", "musicbee", "lastfm", "listenbrainz", "lyrics", "discord", "backup", "react", "duplicates", "extension", "subsonic"], inPanel: false },
];

export function availableScreens(modulesOn: readonly string[]): ScreenDef[] {
  return SCREENS.filter((s) => s.modules === null || s.modules.some((m) => modulesOn.includes(m)));
}

export function panelScreens(modulesOn: readonly string[]): ScreenDef[] {
  return availableScreens(modulesOn).filter((s) => s.inPanel);
}

export function isOn(modulesOn: readonly string[], name: string): boolean {
  return modulesOn.includes(name);
}
