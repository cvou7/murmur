// Lyrics as the UI sees them. The backend's `lyrics` module finds
// a song's lyrics (its file, YouTube Music for its own video, LRCLIB,
// NetEase Cloud Music) and keeps them; this asks for the playing song's, and for a song with no video
// of its own, searches YouTube Music through the search module and hands
// the results back, so the backend can check for the exact same song.

import { getContext, setContext } from "svelte";
import { del, get, post, put } from "./api";
import { Asking, letGo } from "./asking";
import type { OwnLine } from "./lyricsedit";
import type { Undo } from "./undo.svelte";
import type { QueueItem, SearchResults } from "./types";

const KEY = Symbol("lyrics");

export function provideLyrics(l: LyricsStore) {
  setContext(KEY, l);
}

/** Lyrics, or null when the module is off: no lyrics anywhere then. */
export function useLyrics(): LyricsStore | null {
  return getContext<LyricsStore | undefined>(KEY) ?? null;
}

/** One timed word of a line (karaoke-style lyrics); its text keeps the space after it. */
export interface LyricWord {
  time: number;
  end: number;
  text: string;
}

export interface LyricLine {
  time: number;
  text: string;
  words?: LyricWord[];
  /** Timed automatically and not sure of this one: shown, never lit. */
  untimed?: boolean;
}

export interface FoundLyrics {
  synced: LyricLine[] | null;
  plain: string;
  instrumental: boolean;
  source: "yours" | "file" | "lrc_file" | "youtube_music" | "lrclib" | "netease" | string;
  note: string | null;
}

/** A NetEase song close to this one but not surely it: the user decides. */
export interface PossibleMatch {
  source: "netease" | string;
  id: number;
  title: string;
  artist: string;
  album: string | null;
  duration: number | null;
}

export interface LyricsAnswer {
  state: "found" | "none";
  lyrics: FoundLyrics | null;
  want_search: boolean;
  /** Close results to confirm; never used without the user's pick. */
  possible?: PossibleMatch[];
  /** Every site's version, the shown one marked; empty with nothing to switch to. */
  sources?: LyricsSource[];
  /** The lyrics are in another script than Latin letters. */
  romanized?: Romanized | null;
  /** The lyrics can be had in the user's language. */
  translation?: TranslationOffer | null;
  /** Lyrics that aren't synced, not checked for a while: ask again. */
  recheck?: boolean;
}

/** A language lyrics can be translated into. */
export interface Language {
  code: string;
  name: string;
  /** What its speakers call it. */
  native: string;
}

export interface TranslationOffer {
  into: Language;
  /** `lyrics`: the file or the user's lyrics hold it. */
  source: "lyrics" | "machine";
  on: boolean;
  /** For `lyrics`, while on: one per line, and the lines that are the translations. */
  lines: string[];
  hide: number[];
}

export interface TranslationModel {
  id: string;
  /** "Japanese to English". */
  name: string;
  /** Bytes to download. */
  size: number;
  installed: boolean;
  /** Bytes so far, while downloading. */
  downloaded: number | null;
  error: string | null;
}

/** How far a translation is. */
export interface TranslationProgress {
  id: number;
  state: "working" | "ready" | "failed";
  /** One per shown line, empty until it's done. */
  lines: string[];
  done: number;
  total: number;
  error: string | null;
}

export interface Translated {
  state: "ready" | "working" | "needs_model";
  lines: string[];
  from: Language;
  into: Language;
  /** The models it still needs: two when it goes through English. */
  needs: TranslationModel[];
  /** While it's `working`. */
  progress: TranslationProgress | null;
}

/** How the latest "Find new lyrics" run is going. */
export interface FindStatus {
  total: number;
  waiting: number;
  /** Now synced. */
  synced: number;
  /** Had none, now have words that aren't synced. */
  plain: number;
  same: number;
  /** Already synced, the user's own or picked: left alone. */
  kept: number;
  failed: number;
  /** The sites aren't answering; it tries again by itself. */
  offline: boolean;
  /** Songs whose file lyrics were dropped that now have none. */
  none: number;
  /** Songs, in all, whose file lyrics aren't used. */
  files_off: number;
  /** Something changed that Undo would put back. */
  undo: boolean;
}

/** One site's entry under the names looked up, to read and pick. */
export interface LyricsHit {
  source: string;
  id: string;
  title: string;
  artist: string;
  album: string | null;
  duration: number | null;
  kind: "word" | "line" | "plain" | "instrumental";
  lyrics: { synced: LyricLine[] | null; plain: string; instrumental: boolean };
}

/** What sharing the user's lyrics to LRCLIB would upload. */
export interface SharePreview {
  /** Why they can't be shared, in words for the user. */
  blocked: string | null;
  title: string;
  artist: string;
  album: string;
  duration: number | null;
  synced: boolean;
  auto: boolean;
  /** LRCLIB has lyrics for this song already. */
  replaces: boolean;
}

/** A download being asked about: from which language into which, and its models. */
export interface TranslationAsk {
  from: Language;
  into: Language;
  models: string[];
}

/** Several models as the one download they are to the user. */
export function downloadOf(models: TranslationModel[]) {
  const waiting = models.filter((m) => !m.installed);
  return {
    size: models.reduce((n, m) => n + m.size, 0),
    /** Bytes so far, while any is downloading. */
    downloaded: waiting.some((m) => m.downloaded != null)
      ? models.reduce((n, m) => n + (m.installed ? m.size : (m.downloaded ?? 0)), 0)
      : null,
    error: waiting.find((m) => m.error)?.error ?? null,
    installed: waiting.length === 0,
  };
}

export const megabytes = (bytes: number) => `${Math.round(bytes / 1e6)} MB`;

export interface Romanized {
  kind: "romaji" | "pinyin" | "korean" | "cyrillic";
  /** One per lyrics line ("" where a line needs none); none at all while off. */
  lines: string[];
}

/** What the switch for Latin letters is called, by what the song is written in. */
export const romanizeLabel = { romaji: "Romaji", pinyin: "Pinyin", korean: "Romanized", cyrillic: "Latin letters" } as const;

/** One site's version of a song's lyrics, for the source menu. */
export interface LyricsSource {
  source: string;
  kind: "word" | "line" | "plain";
  note: string | null;
  current: boolean;
}

export interface LyricHit {
  track_id: number | null;
  url: string | null;
  title: string;
  artist: string | null;
  duration: number | null;
  cover_url: string | null;
  line: string;
  next_line: string | null;
  time: number | null;
  source: string;
  typos: number;
}

/** What the settings page shows. */
export interface LyricsSettingsAnswer {
  settings: LyricsSettings;
  library: LyricsLibrary;
  /** What lyrics can be translated into. */
  languages?: Language[];
}

export interface LyricsLibrary {
  songs: number;
  with_lyrics: number;
  waiting: number;
}

export interface LyricsSettings {
  background: boolean;
  /** Word-timed lyrics light up word by word; off shows them line by line. */
  karaoke: boolean;
  /** Latin letters under Japanese, Russian, Korean and Chinese lines. */
  romanize: boolean;
  /** The user's language under lines in another one. */
  translate: boolean;
  /** That language's code. */
  translate_into: string;
}

/** A switch for something shown under the lines, for full screen's controls. */
export interface LyricsHelp {
  label: string;
  on: boolean;
  toggle: () => Promise<void>;
  /** The model still has to be downloaded (or is): shows without hovering. */
  needs?: boolean;
  /** Being worked on: shows without hovering, with the loading dots. */
  busy?: boolean;
  /** How much of it is done, once there's some. */
  percent?: number;
}

/** What auto-timing needs on this PC. */
export interface AutoFiles {
  supported: boolean;
  /** Bytes to download. */
  size: number;
  installed: boolean;
  /** Bytes so far, while downloading. */
  downloaded: number | null;
  error: string | null;
}

export interface AutoJob {
  state: "running" | "done" | "failed";
  /** 0 to 1. */
  progress: number;
  /** The words being timed. */
  lines: string[];
  /** One per line, null where it isn't sure. */
  times: (number | null)[];
  error: string | null;
}

export interface AutoStatus {
  files: AutoFiles;
  /** Another song is being timed. */
  busy: boolean;
  job: AutoJob | null;
}

/** The auto-timing run there is, whichever song it's for. */
export interface TimingRun {
  song: { track_id: number | null; title: string; artist: string | null; duration: number | null };
  state: "running" | "done" | "failed";
  progress: number;
}

/** The user's lyrics: written by them, or a site's that they changed or timed. */
const ownLabel = (note: string | null) =>
  note === "auto" ? "Timed automatically" : note === "edited" ? "Edited by you" : "Added by you";

/** A site's name, as the source menu lists it. */
export function siteName(source: string, note: string | null = null): string {
  switch (source) {
    case "yours":
      return ownLabel(note);
    case "file":
      return "The file";
    case "lrc_file":
      return "The .lrc file";
    case "youtube_music":
      return "YouTube Music";
    case "lrclib":
      return "LRCLIB";
    case "netease":
      return "NetEase Cloud Music";
    default:
      return source;
  }
}

/** How a version is timed, as the source menu says it. */
export const kindLabel = { word: "word by word", line: "synced", plain: "not synced" } as const;

/** Where lyrics came from, as the panel says it. */
export function sourceLabel(l: FoundLyrics): string {
  switch (l.source) {
    case "yours":
      return ownLabel(l.note);
    case "file":
      return "Source: the file";
    case "lrc_file":
      return "Source: the .lrc file";
    case "youtube_music":
      // YouTube Music words its own as "Source: Musixmatch".
      return l.note ?? "Source: YouTube Music";
    case "lrclib":
      return "Source: LRCLIB";
    case "netease":
      return l.note ? `Source: NetEase Cloud Music · ${l.note}` : "Source: NetEase Cloud Music";
    default:
      return "";
  }
}

/** The index of the line being sung at `position`, or -1 before the first. */
export function currentLine(lines: LyricLine[], position: number): number {
  let lo = 0;
  let hi = lines.length - 1;
  let found = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (lines[mid].time <= position) {
      found = mid;
      lo = mid + 1;
    } else hi = mid - 1;
  }
  // A line without a time of its own is never the one being sung.
  while (found >= 0 && lines[found].untimed) found--;
  return found;
}

/** A song lyrics can be asked for: queued, in the library or on a site. */
export type LyricsSong = { title: string | null; artist: string | null; duration: number | null } & (
  | { kind: "track"; track_id: number }
  | { kind: "stream"; url: string }
);

/** The song as a request's body has it, with `more`. */
function songBody(item: LyricsSong, more: Record<string, unknown>): Record<string, unknown> {
  const body = { ...more };
  for (const [k, v] of songQuery(item)) body[k] = k === "track_id" || k === "duration" ? Number(v) : v;
  return body;
}

function songQuery(item: LyricsSong): URLSearchParams {
  const q = new URLSearchParams();
  if (item.kind === "track") q.set("track_id", String(item.track_id));
  else {
    q.set("url", item.url);
    if (item.title) q.set("title", item.title);
    if (item.artist) q.set("artist", item.artist);
    if (item.duration != null) q.set("duration", String(item.duration));
  }
  return q;
}

/** A song's key while the app runs. */
export function itemKey(item: LyricsSong): string {
  return item.kind === "track" ? `t:${item.track_id}` : `u:${item.url}`;
}

/** Whether an answer leaves nothing to put on screen: no lyrics, or none to
 *  sing. Close matches waiting for the user's pick count as something, except
 *  in the full view (`big`), which has nowhere to pick them. */
export function nothingToShow(a: LyricsAnswer, big = false): boolean {
  return a.lyrics ? a.lyrics.instrumental : big || !a.possible?.length;
}

export class LyricsStore {
  /** Search is on: songs with no video of their own can be looked for on YouTube Music. */
  #searchOn: boolean;
  #asked = new Map<string, Asking<LyricsAnswer>>();
  /** Answers that have arrived, for layouts that must know before drawing. */
  #answered = new Map<string, LyricsAnswer>();
  /** Bumps when a lyric lookup changed what's known (for search results). */
  version = $state(0);
  /** Word-timed lyrics light up word by word (a setting, on by default). */
  karaoke = $state(false);
  #settingsAsked = false;
  /** The song whose lyrics are being edited; null while the editor is closed. */
  editing = $state<LyricsSong | null>(null);
  /** The song whose lyrics are being shared; null while that's closed. */
  sharing = $state<LyricsSong | null>(null);
  /** The song whose lyrics are being looked up by hand; null while that's closed. */
  lookingUp = $state<LyricsSong | null>(null);
  /** For the left bar while a song is being timed, and until it's looked at. */
  timing = $state<TimingRun | null>(null);
  #timingTimer: ReturnType<typeof setTimeout> | undefined;

  /** Asks how the run is going, and keeps asking while it runs. */
  async followTiming(): Promise<void> {
    clearTimeout(this.#timingTimer);
    const run = await get<{ run: TimingRun | null }>("/api/lyrics/autotime").then(
      (a) => a.run ?? null,
      () => this.timing,
    );
    this.timing = run;
    clearTimeout(this.#timingTimer);
    if (run?.state === "running") this.#timingTimer = setTimeout(() => void this.followTiming(), 1500);
  }

  /** Stops following (the app is closing, or a test is over). */
  unfollowTiming(): void {
    clearTimeout(this.#timingTimer);
    clearTimeout(this.#findTimer);
  }

  /** The editor opens on Time it rather than the words. */
  editingTimes = false;
  /** Bumps when the user's own lyrics changed, so shown lyrics are asked for again. */
  edited = $state(0);
  /** Bumps when what's shown under the lines was switched on or off. */
  helps = $state(0);
  /** The translation download being asked about. */
  asking = $state<TranslationAsk | null>(null);
  /** Bumps when a model's download starts, so lyrics waiting for it follow it. */
  fetching = $state(0);
  /** Where edits are remembered for Undo; set by the shell. */
  undo: Undo | null = null;

  constructor(searchOn: boolean) {
    this.#searchOn = searchOn;
  }

  /**
   * The song's lyrics. A stream still loading (no title yet) can't be looked
   * up by name; the caller asks again once it has one. `fresh` looks again.
   */
  lyrics(item: LyricsSong, fresh = false, leave?: AbortSignal): Promise<LyricsAnswer> {
    const key = itemKey(item);
    const had = this.#asked.get(key);
    if (had && !had.dropped && !fresh) return had.join(leave);
    const asking = new Asking((stop) => this.#lookUp(item, fresh, stop), leave);
    this.#asked.set(key, asking);
    asking.answer.then(
      (a) => this.#answered.set(key, a),
      () => this.#asked.get(key) === asking && this.#asked.delete(key),
    );
    return asking.join(leave);
  }

  /** Asks the sites whether the song's lyrics can be had synced by now. */
  async checkAgain(item: LyricsSong, leave?: AbortSignal): Promise<LyricsAnswer> {
    const q = songQuery(item);
    q.set("again", "1");
    const a = await get<LyricsAnswer>(`/api/lyrics/song?${q}`, leave);
    this.#asked.set(itemKey(item), new Asking(() => Promise.resolve(a)));
    this.#answered.set(itemKey(item), a);
    this.version++;
    return a;
  }

  /** The answer already in hand for a song, if any. Asks for nothing. */
  known(item: LyricsSong): LyricsAnswer | undefined {
    return this.#answered.get(itemKey(item));
  }

  async #lookUp(item: LyricsSong, fresh: boolean, leave?: AbortSignal): Promise<LyricsAnswer> {
    const q = songQuery(item);
    if (fresh) q.set("refresh", "1");
    let a = await get<LyricsAnswer>(`/api/lyrics/song?${q}`, leave);
    if (a.state === "none" && a.want_search && this.#searchOn && item.title) {
      a = await this.#bySearch(item, leave).catch(() => {
        // Dropped part way isn't the same as nothing found.
        if (leave?.aborted) throw letGo();
        return a;
      });
    }
    this.version++;
    return a;
  }

  /** YouTube Music's songs for the title and artist, checked by the backend. */
  async #bySearch(item: LyricsSong, leave?: AbortSignal): Promise<LyricsAnswer> {
    const words = [item.artist?.split(/[;,]/)[0]?.trim(), item.title].filter(Boolean).join(" ");
    const found = await get<SearchResults>(`/api/search?q=${encodeURIComponent(words)}&source=songs`, leave);
    const results = found.results.slice(0, 10).map((r) => ({
      url: r.url,
      title: r.title,
      artist: r.artist,
      duration: r.duration,
    }));
    const body: Record<string, unknown> = { results };
    for (const [k, v] of songQuery(item)) body[k] = k === "track_id" || k === "duration" ? Number(v) : v;
    return post<LyricsAnswer>("/api/lyrics/song/candidates", body, leave);
  }

  /**
   * The user's answer to the close matches offered: `id` is the one that's
   * this song, `null` says none is. The answer replaces what was known.
   */
  async choose(item: QueueItem, id: number | null): Promise<LyricsAnswer> {
    const body: Record<string, unknown> = { id };
    for (const [k, v] of songQuery(item)) body[k] = k === "track_id" || k === "duration" ? Number(v) : v;
    const a = await post<LyricsAnswer>("/api/lyrics/song/possible", body);
    this.#asked.set(itemKey(item), new Asking(() => Promise.resolve(a)));
    this.#answered.set(itemKey(item), a);
    this.version++;
    return a;
  }

  /** The user's own lyrics for a song, with the times they have so far. */
  async own(item: LyricsSong): Promise<OwnLine[] | null> {
    return (await get<{ own: { lines: OwnLine[] } | null }>(`/api/lyrics/song/own?${songQuery(item)}`)).own?.lines ?? null;
  }

  /** Saves the user's own lyrics, or removes them (null). Undo on the toast and Ctrl+Z. */
  async setOwn(item: LyricsSong, lines: OwnLine[] | null, auto = false) {
    const before = await this.#putOwn(item, lines, auto);
    const name = item.title ?? "the song";
    this.undo?.push(lines ? `Saved your lyrics for ${name}` : `Removed your lyrics for ${name}`, async () => {
      await this.#putOwn(item, before);
    });
  }

  async #putOwn(item: LyricsSong, lines: OwnLine[] | null, auto = false): Promise<OwnLine[] | null> {
    const q = songQuery(item);
    const body: Record<string, unknown> = auto ? { lines, auto } : { lines };
    for (const [k, v] of q) body[k] = k === "track_id" || k === "duration" ? Number(v) : v;
    const r = await (lines
      ? put<{ before: OwnLine[] | null }>("/api/lyrics/song/own", body)
      : del<{ before: OwnLine[] | null }>(`/api/lyrics/song/own?${q}`));
    // The same song can be known by its library entry and by its link.
    this.#asked.clear();
    this.#answered.clear();
    this.version++;
    this.edited++;
    return r.before;
  }

  /** What every site has under the song's names, or the typed ones. */
  lookUp(item: LyricsSong, names?: { title: string; artist: string }): Promise<{ results: LyricsHit[]; failed: string[] }> {
    return post("/api/lyrics/song/lookup", songBody(item, names ? { as: names } : {}));
  }

  /** Shows the picked entry's lyrics. Undo on the toast and Ctrl+Z. */
  async pick(item: LyricsSong, hit: LyricsHit) {
    const { undo } = await post<{ undo: number }>("/api/lyrics/song/pick", songBody(item, { pick: { source: hit.source, id: hit.id } }));
    this.#changed();
    this.undo?.push(`Changed the lyrics of ${item.title ?? "the song"}`, async () => {
      await post("/api/lyrics/song/pick/undo", songBody(item, { undo }));
      this.#changed();
    });
  }

  sharePreview(item: LyricsSong): Promise<SharePreview> {
    return get(`/api/lyrics/song/share?${songQuery(item)}`);
  }

  /** Publishes the user's own lyrics to LRCLIB, under these names. */
  share(item: LyricsSong, names: { title: string; artist: string; album: string }): Promise<unknown> {
    const body: Record<string, unknown> = { as: names };
    for (const [k, v] of songQuery(item)) body[k] = k === "track_id" || k === "duration" ? Number(v) : v;
    return post("/api/lyrics/song/share", body);
  }

  /** The latest run over many songs, once asked about. */
  finding = $state<FindStatus | null>(null);
  #findTimer: ReturnType<typeof setTimeout> | undefined;

  /** Asks how the run is going, and keeps asking while it runs. */
  async followFind(): Promise<void> {
    clearTimeout(this.#findTimer);
    const s = await get<FindStatus>("/api/lyrics/find").catch(() => this.finding);
    this.#found(s);
  }

  #found(s: FindStatus | null) {
    clearTimeout(this.#findTimer);
    const ran = (this.finding?.waiting ?? 0) > 0;
    this.finding = s;
    if (s && s.waiting > 0) this.#findTimer = setTimeout(() => void this.followFind(), 2000);
    else if (ran) this.#changed();
  }

  /** Lyrics on screen are asked for again. */
  #changed() {
    this.#asked.clear();
    this.#answered.clear();
    this.version++;
    this.edited++;
  }

  /** Looks for better lyrics for these songs, or the whole library (null). */
  async findNew(trackIds: number[] | null) {
    const s = await post<FindStatus>("/api/lyrics/find", { track_ids: trackIds });
    this.#found(s);
    if (trackIds) {
      this.undo?.push(`Looking for new lyrics for ${trackIds.length} songs. Settings shows how far it is`, () => this.undoFind());
    }
  }

  /** Stops using the lyrics saved with any song's file and searches online
   *  instead. The files aren't changed. */
  async dropFileLyrics() {
    this.#found(await post<FindStatus>("/api/lyrics/find", { track_ids: null, drop_files: true }));
    this.#changed();
  }

  async useFileLyrics() {
    this.#found(await post<FindStatus>("/api/lyrics/find/use-files"));
    this.#changed();
  }

  async stopFind() {
    this.#found(await del<FindStatus>("/api/lyrics/find"));
  }

  async undoFind() {
    this.#found(await post<FindStatus>("/api/lyrics/find/undo"));
    this.#changed();
  }

  /** Whether this PC can time the song's lyrics, and how a run is going. */
  autoStatus(item: LyricsSong): Promise<AutoStatus> {
    return get(`/api/lyrics/song/autotime?${songQuery(item)}`);
  }

  autoStart(item: LyricsSong, lines: string[]): Promise<AutoStatus> {
    const body: Record<string, unknown> = { lines };
    for (const [k, v] of songQuery(item)) body[k] = k === "track_id" || k === "duration" ? Number(v) : v;
    return post<AutoStatus>("/api/lyrics/song/autotime", body).finally(() => void this.followTiming());
  }

  /** Stops the song's run, or forgets its result. */
  autoStop(item: LyricsSong): Promise<AutoStatus> {
    return del<AutoStatus>(`/api/lyrics/song/autotime?${songQuery(item)}`).finally(() => void this.followTiming());
  }

  autoFiles(): Promise<AutoFiles> {
    return get("/api/lyrics/autotime/files");
  }

  /** What timing these words needs: each language has its own model. */
  autoNeeds(lines: string[]): Promise<AutoFiles> {
    return post("/api/lyrics/autotime/needs", { lines });
  }

  autoDownload(lines: string[]): Promise<AutoFiles> {
    return post("/api/lyrics/autotime/files", { lines });
  }

  autoRemove(): Promise<AutoFiles> {
    return del("/api/lyrics/autotime/files");
  }

  search(q: string): Promise<{ query: string; results: LyricHit[] }> {
    return get(`/api/lyrics/search?q=${encodeURIComponent(q)}`);
  }

  /**
   * Online lyric search: which of these songs (a site's search
   * results for the words) really have them in their lyrics. Each one's
   * lyrics are fetched and kept, so the next search finds them locally.
   */
  searchOnline(
    q: string,
    songs: { url: string; title: string; artist: string | null; duration: number | null; cover_url: string | null }[],
  ): Promise<{ query: string; results: LyricHit[] }> {
    return post("/api/lyrics/search/online", { q, songs: songs.slice(0, 10) });
  }

  async settings(): Promise<LyricsSettingsAnswer> {
    const r = await get<LyricsSettingsAnswer>("/api/lyrics/settings");
    if (typeof r?.settings?.karaoke === "boolean") this.karaoke = r.settings.karaoke;
    return r;
  }

  /** Reads the settings once, for the karaoke switch. */
  loadSettings() {
    if (this.#settingsAsked) return;
    this.#settingsAsked = true;
    void this.settings().catch(() => (this.#settingsAsked = false));
  }

  async setSettings(s: LyricsSettings): Promise<LyricsSettingsAnswer> {
    const r = await put<LyricsSettingsAnswer>("/api/lyrics/settings", s);
    if (typeof r?.settings?.karaoke === "boolean") this.karaoke = r.settings.karaoke;
    return r;
  }

  /** Latin letters under the lines, switched from the lyrics or from Settings. */
  async setRomanize(on: boolean) {
    const { settings } = await this.settings();
    await this.setSettings({ ...settings, romanize: on });
    this.showHelps();
  }

  async setTranslate(on: boolean) {
    const { settings } = await this.settings();
    await this.setSettings({ ...settings, translate: on });
    this.showHelps();
  }

  /** The song's lyrics machine-translated, how far that is, or which models it needs. */
  translated(item: LyricsSong): Promise<Translated> {
    return get(`/api/lyrics/song/translation?${songQuery(item)}`);
  }

  /** How far a translation is. It stops when this isn't asked for a few
   *  seconds, so a song left behind takes nothing from the next. */
  translating(id: number): Promise<TranslationProgress> {
    return get(`/api/lyrics/translation/progress/${id}`);
  }

  async models(): Promise<TranslationModel[]> {
    return (await get<{ models: TranslationModel[] }>("/api/lyrics/translation/models")).models;
  }

  async downloadModel(id: string): Promise<TranslationModel> {
    const m = await post<TranslationModel>(`/api/lyrics/translation/models/${id}`);
    this.fetching++;
    return m;
  }

  removeModel(id: string): Promise<TranslationModel> {
    return del(`/api/lyrics/translation/models/${id}`);
  }

  /** Lyrics already asked for come again, with or without what's under the lines. */
  showHelps() {
    this.#asked.clear();
    this.helps++;
  }

  /** Shows another site's version of the song's lyrics; the pick is kept. */
  async chooseSource(item: QueueItem, source: string): Promise<LyricsAnswer> {
    const body: Record<string, unknown> = { source };
    for (const [k, v] of songQuery(item)) body[k] = k === "track_id" || k === "duration" ? Number(v) : v;
    const a = await post<LyricsAnswer>("/api/lyrics/song/source", body);
    this.#asked.set(itemKey(item), new Asking(() => Promise.resolve(a)));
    this.#answered.set(itemKey(item), a);
    this.version++;
    return a;
  }
}

/** Genius's own search for a song, opened in the browser. Genius blocks
 *  automated requests, so Murmur only links to it. */
export function geniusSearch(item: QueueItem): string | null {
  if (!item.title) return null;
  const artist = item.artist?.split(/[;,&]/)[0]?.trim() ?? "";
  return `https://genius.com/search?q=${encodeURIComponent(`${artist} ${item.title}`.trim())}`;
}
