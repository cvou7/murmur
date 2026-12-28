// Shapes of the backend's JSON. The backend owns all of this data.

export type JobStatus = "queued" | "downloading" | "done" | "failed";

export interface Job {
  id: number;
  url: string;
  status: JobStatus;
  stage: string | null;
  /** 0 to 1, or null while the size isn't known. */
  progress: number | null;
  downloaded_bytes: number | null;
  total_bytes: number | null;
  /** Bytes per second. */
  speed: number | null;
  /** Seconds left. */
  eta: number | null;
  title: string | null;
  source: string | null;
  source_id: string | null;
  track_id: number | null;
  duplicate: boolean;
  error: string | null;
  attempts: number;
  created_at: string;
  updated_at: string;
  finished_at: string | null;
  /** What cleaning did to the song's names. */
  names?: NameChanges | null;
  /** Age-restricted on YouTube: the site the downloaded copy came from. */
  copy_from?: string | null;
}

export interface SongNames {
  title: string;
  artists: string[];
}

export interface NameChanges {
  original: { title: string | null; artist: string | null };
  cleaned: SongNames;
  suggestion: SongNames | null;
  suggestion_state: "pending" | "dismissed" | null;
  current: "cleaned" | "original" | "suggestion";
}

export interface Track {
  id: number;
  source: string;
  source_id: string | null;
  source_url: string | null;
  title: string;
  artist: string | null;
  file_path: string | null;
  format: string | null;
  added_at: string;
  album: string | null;
  /** Seconds. */
  duration: number | null;
  /** The cover on the source site, for songs that aren't downloaded. */
  cover_url: string | null;
  /**
   * `file_path` is set but nothing is there anymore (deleted, moved, drive
   * unplugged). Use `hasFile` from `lib/track` rather than `file_path`.
   */
  file_missing?: boolean;
  /** Its source doesn't have it any more, and there's no file here. Use
   * `library.isGone`, which knows whether sources are looked at. */
  source_gone?: boolean;
  /**
   * The type of release the song is on, as its site says (YouTube Music's
   * album page, SoundCloud's album). Null when no site says; never guessed.
   */
  release_kind?: ReleaseKind | null;
  /** That release's page on its site, when known. */
  release_page?: ArtistKey | null;
}

export interface ModuleHealth {
  ok: boolean;
  details: { problems?: string[] } & Record<string, unknown>;
}

export interface Health {
  status: "ok" | "degraded";
  version: string;
  modules: Record<string, ModuleHealth>;
}

export type SubmitResult =
  | { result: "queued"; job: Job }
  | { result: "already_queued"; job: Job }
  | { result: "already_downloaded"; track: Track };

// ----- Playback -----------------------------------------------------------

export type Repeat = "off" | "all" | "one";

/** A queue item: a library track or a stream. */
export type QueueItem = {
  uid: number;
  title: string | null;
  artist: string | null;
  duration: number | null;
  /** A stream's thumbnail; library tracks use their embedded cover. */
  cover_url: string | null;
  /** Where the title and artists link to, when the song was queued from search. */
  pages?: ItemPages;
  /** Added by Autoplay: waits after the user's own songs. */
  autoplay?: boolean;
  /** A similar song mixed into a shuffled playlist; not in the playlist. */
  suggested?: boolean;
} & ({ kind: "track"; track_id: number } | { kind: "stream"; url: string });

/** Everything about the player except the queue's items. */
export interface PlayerView {
  current: QueueItem | null;
  index: number | null;
  position: number;
  duration: number | null;
  playing: boolean;
  loading: boolean;
  /** The current song hasn't started yet; its position isn't known. */
  starting: boolean;
  /** Sound is really coming out (not paused, starting, seeking or stalled). */
  sounding?: boolean;
  volume: number;
  muted: boolean;
  shuffle: boolean;
  /** Shuffle mixes similar songs into a playlist, and this queue can take them. */
  similar?: boolean;
  can_similar?: boolean;
  repeat: Repeat;
  has_next: boolean;
  queue_length: number;
  queue_version: number;
  error: string | null;
  /** Playback stops when this song ends. */
  stop_after?: boolean;
  /** Only highlights are played. */
  highlights_only?: boolean;
  /** Playback speed; 1 is normal. */
  speed?: number;
  /** While one song fades into the next, how many seconds that takes. */
  fade?: number | null;
  /** The sleep timer: when playback will pause, in seconds since 1970. */
  sleep_ends_at?: number | null;
  /** Where the queue was played from: a place in the app, as the UI sent it. */
  from?: unknown;
  /** The song is age-restricted on YouTube: where the copy that plays is from. */
  other_copy?: string | null;
}

/** An output device, as mpv names and describes it. */
export interface OutputDevice {
  name: string;
  description: string;
}

export interface OutputDevices {
  devices: OutputDevice[];
  /** null follows the system's default. */
  chosen: string | null;
  /** The chosen device isn't connected, so the default plays. */
  missing: boolean;
}

export interface PlayerState extends PlayerView {
  queue: QueueItem[];
}

export interface QueueView {
  version: number;
  index: number | null;
  items: QueueItem[];
}

export interface Waveform {
  track_id: number;
  duration: number;
  loudness: number | null;
  /** 0–255 each. */
  peaks: number[];
  /** The low end in 20 ms steps, 0–255 (empty for a song measured before this existed). */
  bass?: number[];
}

/** What the UI already knows about a stream, shown before yt-dlp reads it. */
export interface StreamHints {
  title?: string | null;
  artist?: string | null;
  duration?: number | null;
  cover_url?: string | null;
  pages?: ItemPages;
}

/** The artist and release pages a queued song links to. Playback keeps them
 * for the player; only the search module shows those pages. */
export interface ItemPages {
  artist?: ArtistKey | null;
  release?: ArtistKey | null;
  artists?: Credit[];
}

/** One song to queue, as the backend takes it. */
export type ItemSpec = ({ track_id: number } | ({ url: string } & StreamHints)) & {
  /** Puts one of Autoplay's songs back among Autoplay's (undo). */
  autoplay?: boolean;
  suggested?: boolean;
};

// ----- Search -------------------------------------------------------------

export type SearchSource =
  | "top"
  | "songs"
  | "videos"
  | "soundcloud"
  | "artists"
  | "albums"
  | "playlists"
  | "lyrics"
  | "library"
  | "specific";

export interface SearchResult {
  url: string;
  /** Empty for SoundCloud songs read from a page that doesn't carry the ID. */
  source_id: string;
  title: string;
  artist: string | null;
  album: string | null;
  duration: number | null;
  cover_url: string | null;
  library: { track_id: number; downloaded: boolean } | null;
  /** A library song with the same names and length, when `library` is
   * empty. Not in the library until the user says it's the same song. */
  possible?: PossibleMatch | null;
  /** The artist's page, when the site says who the artist is. */
  artist_page: ArtistKey | null;
  /** The artist line piece by piece ("JID", " & ", "Kenny Mason"), each
   * linked name with its page. Empty when there's only one name. */
  artists?: Credit[];
  /** The release the song is on, when the site says. */
  release_page?: ArtistKey | null;
  /** "59M plays", where the site shows it. */
  plays: string | null;
  /** The position on a release's track list. */
  track_number: number | null;
  /** A library song shown in a site-style list (a library artist's page):
   * it plays from the library, and its `url` is `strata:track/<id>` when it
   * has no link on a site. */
  local?: boolean;
  /** The year it came out, when the site says (SoundCloud); YouTube Music
   * songs take their album's year (lib/years). */
  year?: number | null;
  /** The release date, when the site says more than the year: "2024-05-16". */
  released?: string | null;
  /** A playlist song the site shows grayed out (removed or not playable):
   * shown quietly, never played or added. */
  unavailable?: boolean;
  /** A library row whose source removed it (`Track.source_gone`). */
  gone?: boolean;
  /** Where the song comes from, when the list knows it from its own records
   * ("youtube", "soundcloud", "local", or "" for unknown). The Source mark
   * then shows this, as the Songs list does. */
  source?: string;
}

export interface PossibleMatch {
  track_id: number;
  title: string;
  artist: string | null;
  duration: number | null;
  downloaded: boolean;
}

export interface SearchResults {
  source: SearchSource;
  query: string;
  results: SearchResult[];
  notice: string | null;
  /** Where these results start in the whole list. */
  offset: number;
  /** Whether the site has more after these. */
  more: boolean;
}

// ----- Download settings --------------------------------------------------

export type OnAdd = "ask" | "always" | "never";

export interface DownloadSettings {
  on_add: OnAdd;
}

// ----- Artist and release pages -------------------------------------------

export type Site = "youtube" | "soundcloud";

/** Where an artist page's content comes from: a site, the library (the id is
 * the artist's name there), or a MusicBrainz artist (an "also known as"
 * page, which opens on whichever source it has). */
export type PageSite = Site | "local" | "musicbrainz" | "discogs";

export interface ArtistKey {
  site: PageSite;
  id: string;
}

export interface Credit {
  text: string;
  page: ArtistKey | null;
}

export interface ArtistRef extends ArtistKey {
  name: string;
  image: string | null;
  subtitle: string | null;
}

export interface ArtistResults {
  site: Site;
  query: string;
  results: ArtistRef[];
  offset: number;
  more: boolean;
}

export type ReleaseKind = "album" | "ep" | "single";

export interface ReleaseRef extends ArtistKey {
  title: string;
  kind: ReleaseKind;
  year: number | null;
  cover_url: string | null;
  /** Who it's by, in album search. */
  artist?: string | null;
}

export interface AlbumResults {
  site: Site;
  query: string;
  results: ReleaseRef[];
  offset: number;
  more: boolean;
}

/** A community playlist on YouTube (Music) or SoundCloud, as a card. */
export interface WebPlaylistRef {
  site: Site;
  /** A YouTube playlist ID, or SoundCloud's `<name>/sets/<set>`. */
  id: string;
  title: string;
  /** Who made it. */
  owner: string | null;
  /** "96 songs", "1.2K views", as the site says. */
  subtitle: string | null;
  cover_url: string | null;
  /** YouTube Music's own playlist (an editorial one). */
  featured: boolean;
}

export interface PlaylistResults {
  site: Site;
  query: string;
  results: WebPlaylistRef[];
  offset: number;
  more: boolean;
}

/** A community playlist's page. */
export interface WebPlaylist {
  site: Site;
  id: string;
  title: string;
  owner: string | null;
  owner_page: ArtistKey | null;
  description: string | null;
  cover_url: string | null;
  /** Read so far, in the playlist's order. */
  tracks: SearchResult[];
  /** How many songs it has, which can be more than read so far. */
  track_count: number | null;
  /** Whether there are more songs to read (as you scroll). */
  more: boolean;
  /** The playlist on the site. */
  link: string;
}

export interface Artist extends ArtistKey {
  name: string;
  image: string | null;
  banner: string | null;
  audience: string | null;
  description: string | null;
  popular: SearchResult[];
  videos: SearchResult[];
  link: string;
}

export interface Discography {
  releases: ReleaseRef[];
  notice: string | null;
}

export interface Release extends ArtistKey {
  title: string;
  kind: ReleaseKind | null;
  year: number | null;
  artist: string | null;
  artist_page: ArtistKey | null;
  cover_url: string | null;
  tracks: SearchResult[];
  track_count: number;
  link: string;
  /** A SoundCloud song's page: "12K plays · 340 likes". */
  stats?: string | null;
  /** A SoundCloud song's description, as its uploader wrote it. */
  description?: string | null;
  /** A library album: the whole release on its site, when the songs' sites
   *  say which it is (the library page shows only the songs you have). */
  whole?: ArtistKey[] | null;
  /** Some songs are still listed by their music video: ask again without `quick`. */
  videos_pending?: boolean;
  /** A library album shown before the sites were asked who its artist is,
   *  which can add songs filed under an older name. */
  partial?: boolean;
}

export type LinkedPage = { kind: "artist" | "release" | "playlist"; site: Site; id: string };

// ----- Playlists ----------------------------------------------------------

/** A song in a playlist's cover: its picture is the song's own (`trackArt`). */
export interface CoverTile {
  track_id: number;
  /** A picture the user chose for a playlist, drawn instead of the song's. */
  src?: string;
}

export interface PlaylistSummary {
  id: number;
  name: string;
  /** Shown under the name; null when there's none. */
  description: string | null;
  /** The folder it's in, or null at the top level. */
  folder_id: number | null;
  track_count: number;
  downloaded_count: number;
  /** Seconds, from the songs whose length is known. */
  duration: number;
  covers: CoverTile[];
  /** A picture the user chose, as a number that changes when it does (for
   * its address); null means the cover is built from the songs. */
  picture: number | null;
  created_at: string;
  updated_at: string;
}

export interface PlaylistEntry {
  entry_id: number;
  added_at: string;
  track: Track;
}

export interface Playlist extends PlaylistSummary {
  entries: PlaylistEntry[];
}

/** A folder of playlists and other folders, to any depth. */
export interface PlaylistFolder {
  id: number;
  name: string;
  /** The folder it's in, or null at the top level. */
  parent_id: number | null;
  created_at: string;
}

/** A folder with what's directly inside it, for the folder screen. */
export interface FolderView extends PlaylistFolder {
  folders: PlaylistFolder[];
  playlists: PlaylistSummary[];
  /** Songs the folder plays (everything inside it), a song in two playlists counted once. */
  track_count: number;
  duration: number;
}

/** A YouTube Music or SoundCloud playlist saved as the site has it: its
 * songs are read from the site when it's opened, so it's never edited here. */
export interface SitePlaylist {
  id: number;
  site: Site;
  /** Its ID on the site (`PL…`, or `<name>/sets/<set>`), as WebPlaylistRef.id. */
  site_id: string;
  title: string;
  owner: string | null;
  cover_url: string | null;
  /** How many songs the site said it had when last read. */
  track_count: number | null;
  folder_id: number | null;
  link: string;
  added_at: string;
  updated_at: string;
}

/** A playlist a song is in. */
export interface PlaylistRef {
  id: number;
  name: string;
}

export interface Added {
  added: number;
  already: number;
  /** The library songs that went in (not those already there), for undo. */
  added_ids?: number[];
  playlist: PlaylistSummary;
}

export interface Exported {
  path: string;
  written: number;
  left_out: number;
}

// ----- Listen later -------------------------------------------------------

export type LaterKind = "song" | "artist" | "release";

/** Something saved to come back to: a song from the sites, an artist or a release. */
export interface LaterItem {
  id: number;
  kind: LaterKind;
  site: Site;
  /** The song's video ID or link, or the page's ID. */
  key: string;
  /** The thing on its site. */
  url: string;
  /** The song's or release's title, or the artist's name. */
  title: string;
  artist: string | null;
  album: string | null;
  cover_url: string | null;
  duration: number | null;
  source_id: string | null;
  release_kind: ReleaseKind | null;
  /** A release's year, when the site says. */
  year?: number | null;
  /** The artist's page (the page itself for an artist). */
  artist_page: ArtistKey | null;
  /** The release's page (the page itself for a release; a song's album). */
  release_page: ArtistKey | null;
  added_at: string;
}

export interface LaterList {
  /** Newest first. */
  items: LaterItem[];
  /** The one thing to bring back now. */
  pick: LaterItem | null;
}

// ----- History ------------------------------------------------------------

/** Which History entries to delete. */
export type WhichHistory = { keys: string[] } | { between: { from: number; to: number } } | "all";

/** One song that started playing, as History lists it. */
export interface HistoryEntry {
  key: string;
  /** UTC, `2026-12-01T20:15:00Z`. */
  played_at: string;
  track_id: number | null;
  source: string;
  url: string | null;
  title: string;
  artist: string | null;
  album: string | null;
  duration: number | null;
  /** The service an imported play came from (`lastfm`, `listenbrainz`); null for Murmur's own. */
  imported: string | null;
}
