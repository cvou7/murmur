// Adding songs to the library, and the download prompt that follows
// . The backend owns the library and the setting; this only
// puts the steps together: add the song through the core, then, when the
// downloads module is on, ask (or don't) and send it to downloads.

import type { Missing } from "./resolve.svelte";
import type { MixSeed } from "./discovery.svelte";
import { years } from "./years.svelte";
import { hasFile } from "./track";
import { getContext, setContext } from "svelte";
import { ApiError, del, get, listen, post, put, songArt } from "./api";
import type { LyricsSong } from "./lyrics.svelte";
import type { Undo } from "./undo.svelte";
import type { DownloadSettings, Job, OnAdd, PossibleMatch, SearchResult, SubmitResult, Track } from "./types";

const KEY = Symbol("library");

export function provideLibrary(l: Library) {
  setContext(KEY, l);
}

export function useLibrary(): Library {
  const l = getContext<Library | undefined>(KEY);
  if (!l) throw new Error("no library in context");
  return l;
}

/** A song as Search shows it: enough to add it to the library. */
export type SongToAdd = Pick<
  SearchResult,
  "url" | "source_id" | "title" | "artist" | "album" | "duration" | "cover_url"
> &
  // Which artist pages the site linked, when it said (kept by the artists module).
  Partial<Pick<SearchResult, "artists" | "artist_page" | "year" | "release_page" | "released" | "possible" | "library">>;

/**
 * "Already in your library?": a song being added that search found a
 * possible match for (same names and length). Adding it as a
 * new song would put the same song in the library twice, so the user is
 * asked first.
 */
export interface SameSongAsk {
  id: number;
  song: { title: string; artist: string | null; cover: string | null };
  possible: PossibleMatch;
  answer: (a: SameSongAnswer) => void;
}
/** The same song (nothing new is added), a different one (added), or neither. */
export type SameSongAnswer = "same" | "different" | "cancel";

/** Told about each song saved (new or already there), with what the site said. */
export type AddedListener = (track: Track, song: SongToAdd) => void;

/** A download the UI is following, by the song's cleaned link. */
export type DownloadState = {
  status: Job["status"];
  progress: number | null;
  error: string | null;
  /** The song's title once the download knows it. */
  title?: string | null;
  /** The song's cover on its site, for the download card. */
  cover?: string | null;
};

const busy = (d: DownloadState | undefined) => d?.status === "queued" || d?.status === "downloading";

/** How long the download card stays after a batch ends: longer when something failed. */
export const BATCH_LINGER = { saved: 4000, failed: 9000 };
/** Time for the card to fold away before it's gone (--duration-fold, rounded up). */
const BATCH_FADE = 400;

interface Prompt {
  song: { title: string; artist: string | null };
  /** Covers of the first few songs, for the question's art. */
  covers: string[];
  /** One song, or every song added together (a whole release). */
  urls: string[];
}

/** Only the fields the backend takes for a new library entry. */
function entry(s: SongToAdd): SongToAdd {
  return {
    url: s.url,
    source_id: s.source_id,
    title: s.title,
    artist: s.artist,
    album: s.album,
    duration: s.duration,
    cover_url: s.cover_url,
    // When it came out, as the site said (or its album's year): the Year column.
    year: years.of({ year: s.year ?? null, release_page: s.release_page ?? null }),
    released: s.released ?? null,
  };
}

export class Library {
  /** Whether the downloads module is on. Off: no prompt, no download actions. */
  readonly downloadsOn: boolean;
  settings = $state<DownloadSettings>({ on_add: "ask" });
  /** The prompt being shown, then the ones waiting behind it. */
  prompts = $state<Prompt[]>([]);
  /** "Already in your library?" questions: the one shown, then the rest. */
  sameAsks = $state<SameSongAsk[]>([]);
  #askIds = 0;
  /** Downloads seen since the app started, by link. */
  downloads = $state<Record<string, DownloadState>>({});
  /** Goes up whenever the library changes, so lists can reload. */
  version = $state(0);
  /** Organize files for the picked songs; null while that module is off. */
  organize: ((trackIds: number[]) => void) | null = null;
  /** Look up metadata for the picked songs; null while that module is off. */
  lookUp: ((trackIds: number[]) => void) | null = null;
  /** Songs' sources are looked at now and then (the metadata module). */
  watchesSources = false;
  /** Edit tags of the picked songs; null while that module is off. */
  editTags: ((trackIds: number[]) => void) | null = null;
  /** Edit lyrics of a song, in the library or not; null while lyrics are off. */
  editLyrics: ((song: LyricsSong) => void) | null = null;
  /** Look a song's lyrics up and pick them by hand; null while lyrics are off. */
  lookUpLyrics: ((song: LyricsSong) => void) | null = null;
  /** Say who produced the picked songs; null while song credits are off. */
  addProducer: ((trackIds: number[]) => void) | null = null;
  /** Find new lyrics for the picked songs; null while lyrics are off. */
  findLyrics: ((trackIds: number[]) => void) | null = null;
  /** Start a mix from a song (the discovery module); null while it's off. */
  startMix: ((seed: MixSeed) => void) | null = null;
  /** The song whose info card is open (Song info in the song menu). */
  infoFor = $state<number | null>(null);
  /** The last thing to tell the user (often what went wrong), for the screen to show. */
  notice = $state<string | null>(null);
  /**
   * The downloads running together, by link, for the on-screen card
   * : a link joins when it starts waiting or downloading, and
   * the batch ends once none of them is busy. `batchDone` is then true
   * until the card has had its moment.
   */
  batch = $state<string[]>([]);
  batchDone = $state(false);
  /** The card is fading out. */
  batchLeaving = $state(false);
  #linger: ReturnType<typeof setTimeout> | null = null;
  /** Titles of songs added this session, so a download can be named before its info arrives. */
  #titles: Record<string, string> = {};
  #covers: Record<string, string> = {};
  #stop: (() => void) | null = null;

  constructor(downloadsOn: boolean) {
    this.downloadsOn = downloadsOn;
  }

  #added: AddedListener[] = [];
  /** Modules that keep something about saved songs listen here. */
  onAdded(fn: AddedListener) {
    this.#added.push(fn);
  }

  start() {
    if (!this.downloadsOn) return;
    this.loadSettings();
    this.#stop = listen<Job>(
      "/api/downloads/events",
      "job",
      (job) => {
        const before = this.downloads[job.url];
        this.#set(job.url, {
          status: job.status,
          progress: job.progress,
          error: job.error,
          title: job.title ?? before?.title,
          cover: before?.cover ?? this.#covers[job.url] ?? null,
        });
        if (job.status === "done" && before?.status !== "done") this.changed();
      },
      () => {
        this.loadSettings();
        this.loadRunning();
      },
    );
    this.loadRunning();
  }

  /** Picks up downloads that were already running (started before the app, or before a reconnect). */
  async loadRunning() {
    try {
      const r = await get<{ jobs: Job[] }>("/api/downloads/jobs?limit=100");
      for (const job of r.jobs) {
        if (job.status !== "queued" && job.status !== "downloading") continue;
        if (busy(this.downloads[job.url]) || this.downloads[job.url]?.status === "done") continue;
        this.#set(job.url, { status: job.status, progress: job.progress, error: job.error, title: job.title });
      }
    } catch {
      /* the event stream still tells about new ones */
    }
  }

  /** Records a download's state and keeps the batch for the card up to date. */
  #set(url: string, d: DownloadState) {
    this.downloads[url] = d;
    if (busy(d)) {
      if (this.batchDone) this.#endBatch();
      if (!this.batch.includes(url)) this.batch = [...this.batch, url];
    } else if (this.batch.length && !this.batchDone && this.batch.every((u) => !busy(this.downloads[u]))) {
      this.batchDone = true;
      const failed = this.batch.some((u) => this.downloads[u]?.status === "failed");
      this.#linger = setTimeout(() => this.#leave(), failed ? BATCH_LINGER.failed : BATCH_LINGER.saved);
    }
  }

  #leave() {
    this.batchLeaving = true;
    this.#linger = setTimeout(() => this.#endBatch(), BATCH_FADE);
  }

  #endBatch() {
    if (this.#linger) clearTimeout(this.#linger);
    this.#linger = null;
    this.batch = [];
    this.batchDone = false;
    this.batchLeaving = false;
  }

  /** Hides the card of a finished batch now (it was clicked). */
  dismissBatch() {
    if (this.batchDone) this.#endBatch();
  }

  stop() {
    this.#stop?.();
    this.#stop = null;
    if (this.#linger) clearTimeout(this.#linger);
  }

  async loadSettings() {
    try {
      this.settings = await get<DownloadSettings>("/api/downloads/settings");
    } catch {
      /* keeps "ask", the safe default */
    }
  }

  async setOnAdd(on_add: OnAdd) {
    const before = this.settings;
    this.settings = { on_add };
    try {
      this.settings = await put<DownloadSettings>("/api/downloads/settings", { on_add });
    } catch (e) {
      this.settings = before;
      this.say(e);
    }
  }

  changed() {
    this.version++;
  }

  /** Opens "Find another copy" for a removed song; null with metadata off. */
  findCopy: ((song: Missing) => void) | null = null;

  /** The song can't play: its source removed it and there's no file. Lists
   * show it dimmed. Never while sources aren't looked at (module off). */
  isGone(t: Pick<Track, "source_gone">): boolean {
    return this.watchesSources && !!t.source_gone;
  }

  /** Why a dimmed song is dimmed. */
  goneNote(t: Pick<Track, "source">): string {
    return `Not on ${t.source === "soundcloud" ? "SoundCloud" : "YouTube"} any more`;
  }

  /** The library module is on, so files left behind are listed in Clean up. */
  listsLeftovers = false;

  /** Shows a song's file in the system's file manager. */
  async reveal(trackId: number) {
    try {
      await post(`/api/tracks/${trackId}/reveal`);
    } catch (e) {
      this.say(e);
    }
  }

  say(e: unknown) {
    this.notice = e instanceof ApiError ? e.message : e instanceof Error ? e.message : String(e);
  }

  /**
   * Adds the song (a streaming-only entry until it's downloaded), then
   * follows the download setting. Returns the library entry.
   */
  async add(song: SongToAdd): Promise<Track | null> {
    return (await this.addMany([song]))[0] ?? null;
  }

  /**
   * Adds several songs (a whole release) and asks the download question
   * once for all of them. Returns the entries in the same order; a song
   * that couldn't be added is null.
   */
  async addMany(songs: SongToAdd[]): Promise<(Track | null)[]> {
    const added: (Track | null)[] = [];
    const toDownload: string[] = [];
    let failure: unknown = null;
    for (const song of songs) {
      try {
        if (song.possible && !song.library) {
          const a = await this.#askSame(song, song.possible);
          if (a === "cancel") {
            added.push(null);
            continue;
          }
          await this.#answerMatch(song, song.possible, a === "same");
        }
        const r = await post<{ track: Track; added: boolean }>("/api/tracks", entry(song));
        added.push(r.track);
        for (const fn of this.#added) fn(r.track, song);
        this.#titles[song.url] = song.title;
        const art = songArt(song);
        if (art) this.#covers[song.url] = art;
        // Only songs new to the library are asked about: one already there
        // was asked about when it was added.
        if (r.added && !hasFile(r.track)) toDownload.push(song.url);
      } catch (e) {
        failure = e;
        added.push(null);
      }
    }
    if (failure) this.say(failure);
    if (added.some((t) => t)) this.changed();
    if (this.downloadsOn && toDownload.length > 0) {
      const choice = this.settings.on_add;
      if (choice === "always") for (const u of toDownload) await this.download(u);
      else if (choice === "ask") {
        const first = songs.find((s) => s.url === toDownload[0])!;
        const covers = toDownload
          .map((u) => songs.find((s) => s.url === u))
          .map((s) => (s ? songArt(s) : null))
          .filter((c): c is string => c != null)
          .slice(0, 3);
        this.prompts = [
          ...this.prompts,
          { song: { title: first.title, artist: first.artist }, covers, urls: toDownload },
        ];
      }
    }
    return added;
  }

  /**
   * Songs that just came into the library some other way (a Murmur playlist
   * file): the download question, once for all of them, as when
   * they're added from search.
   */
  async offerDownloads(tracks: Track[]) {
    const fresh = tracks.filter((t) => t.source_url && !hasFile(t));
    if (fresh.length) this.changed();
    if (!this.downloadsOn || !fresh.length) return;
    for (const t of fresh) this.#titles[t.source_url!] = t.title;
    const choice = this.settings.on_add;
    if (choice === "always") for (const t of fresh) await this.download(t.source_url!, t.title, t.cover_url);
    else if (choice === "ask") {
      const first = fresh[0];
      this.prompts = [
        ...this.prompts,
        {
          song: { title: first.title, artist: first.artist },
          covers: fresh.map((t) => t.cover_url).filter((c): c is string => c != null).slice(0, 3),
          urls: fresh.map((t) => t.source_url!),
        },
      ];
    }
  }

  /** Asks whether a song being added is one the library has already. */
  #askSame(song: SongToAdd, possible: PossibleMatch): Promise<SameSongAnswer> {
    return new Promise((resolve) => {
      const id = ++this.#askIds;
      const ask: SameSongAsk = {
        id,
        song: { title: song.title, artist: song.artist, cover: songArt(song) },
        possible,
        answer: (a) => {
          this.sameAsks = this.sameAsks.filter((x) => x.id !== id);
          resolve(a);
        },
      };
      this.sameAsks = [...this.sameAsks, ask];
    });
  }

  /**
   * Keeps the user's answer the way the "Possible match" button does: the
   * same song counts as in the library from now on (so adding it finds the
   * song that's there); a different one is never suggested again.
   */
  async #answerMatch(song: SongToAdd, possible: PossibleMatch, same: boolean) {
    await post("/api/search/match", { url: song.url, source_id: song.source_id || null, track_id: possible.track_id, same });
    song.possible = null;
    if (same) song.library = { track_id: possible.track_id, downloaded: possible.downloaded };
  }

  /**
   * Downloads a song. `title` and `cover` show it on the download card
   * until the download knows its own title.
   */
  async download(url: string, title?: string | null, cover?: string | null) {
    if (!this.downloadsOn) return;
    title = title ?? this.downloads[url]?.title ?? this.#titles[url] ?? null;
    cover = cover ?? this.downloads[url]?.cover ?? this.#covers[url] ?? null;
    if (cover) this.#covers[url] = cover;
    this.#set(url, { status: "queued", progress: null, error: null, title, cover });
    try {
      const r = await post<SubmitResult>("/api/downloads", { url });
      if (r.result === "already_downloaded") {
        this.#set(url, { status: "done", progress: 1, error: null, title, cover });
        this.changed();
      } else if (r.job.title && !this.downloads[url]?.title) {
        const d = this.downloads[url];
        if (d) this.downloads[url] = { ...d, title: r.job.title };
      }
    } catch (e) {
      // It never started: it leaves the batch as if it hadn't joined.
      delete this.downloads[url];
      this.batch = this.batch.filter((u) => u !== url);
      if (!this.batch.length) this.#endBatch();
      this.say(e);
    }
  }

  /** The answer to the prompt on top. `remember` turns it into the setting. */
  async answer(download: boolean, remember: boolean) {
    const [top, ...rest] = this.prompts;
    if (!top) return;
    this.prompts = rest;
    if (remember) {
      await this.setOnAdd(download ? "always" : "never");
      // The same answer covers the ones that were waiting.
      if (download) for (const p of rest) for (const u of p.urls) await this.download(u);
      this.prompts = [];
    }
    if (download) for (const u of top.urls) await this.download(u);
  }

  /** Where Undo steps go (set by the shell). */
  undo: Undo | null = null;
  #restored: (() => void)[] = [];
  /** Modules that keep something about a song (ratings, listen later, plays) reload here when a removed song is brought back. */
  onRestored(fn: () => void) {
    this.#restored.push(fn);
  }

  /** What modules keep about songs changed all at once (a restore, a merge): they load it again. */
  restored() {
    for (const fn of this.#restored) fn();
  }

  /** Lets go of songs' files before they go to the Recycle Bin: the player moves past one that's playing (set by the shell). */
  releaseFiles: ((trackIds: number[]) => Promise<void>) | null = null;

  /** Removes a song from the library. A song with a file leaves with
   *  `keepFile` (the file stays where it is) or `recycleFile` (the user
   *  turned on deleting it: the file goes to the Recycle Bin, never deleted
   *  for good, and Undo puts it back). */
  async remove(trackId: number, keepFile = false, recycleFile = false) {
    await this.removeMany([trackId], keepFile, recycleFile);
  }

  /** Removes songs, as one step Undo can bring back: each with its playlist places, rating, listen-later mark and the rest, and its file if it went to the Recycle Bin. */
  async removeMany(trackIds: number[], keepFile = false, recycleFile = false) {
    const tokens: number[] = [];
    let binned = 0;
    if (recycleFile && this.releaseFiles) await this.releaseFiles(trackIds);
    const flag = recycleFile ? "?recycle_file=true" : keepFile ? "?keep_file=true" : "";
    for (const id of trackIds) {
      try {
        const r = await del<{ undo?: number | null; recycled?: boolean } | undefined>(`/api/tracks/${id}${flag}`);
        if (r?.undo != null) tokens.push(r.undo);
        if (r?.recycled) binned++;
      } catch (e) {
        this.say(e);
      }
    }
    this.changed();
    if (tokens.length && this.undo) {
      const songs = tokens.length === 1 ? "1 song" : `${tokens.length} songs`;
      const text = !binned
        ? `Removed ${songs} from the library`
        : binned === 1
          ? `Removed ${songs}; 1 file went to the Recycle Bin`
          : `Removed ${songs}; ${binned} files went to the Recycle Bin`;
      this.undo.push(text, async () => {
        let failed: unknown = null;
        let notBack = 0;
        for (const t of tokens.slice().reverse()) {
          try {
            const r = await post<{ file_back?: boolean | null } | undefined>(`/api/tracks/restore/${t}`);
            if (r?.file_back === false) notBack++;
          } catch (e) {
            failed = e;
          }
        }
        this.changed();
        this.restored();
        if (failed) this.say(failed);
        else if (notBack)
          this.say(
            tokens.length === 1
              ? "The song is back, but its file isn't in the Recycle Bin any more, so it plays from its link if it has one."
              : `The songs are back, but ${notBack === 1 ? "1 file wasn't" : `${notBack} files weren't`} in the Recycle Bin any more. Those songs play from their links if they have one.`,
          );
      });
    }
  }
}
