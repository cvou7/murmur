// Find duplicates as the UI sees it: groups of songs that seem
// to be the same one, and saved music videos whose song was found. The
// backend's `duplicates` module does the finding, merging and swapping; this
// keeps the lists and makes every change one step Undo can take back.

import { get, post } from "./api";
import type { Library } from "./library.svelte";
import { formatTime } from "./player.svelte";
import type { Track } from "./types";

export interface Copy {
  track: Track;
  size_bytes: number | null;
  bitrate_kbps: number | null;
  lossless: boolean;
  /** Saved by its music video. */
  is_video: boolean;
}

export type Reason =
  | { why: "lengths_differ"; seconds: number }
  | {
      why:
        | "same_file"
        | "same_link"
        | "same_sound"
        | "same_names"
        | "sound_only"
        | "length_unknown"
        | "artist_missing"
        | "artists_differ"
        | "other_edition"
        | "common_title"
        | "album_version"
        | "sounds_different";
    };

export interface Group {
  certainty: "sure" | "maybe";
  reason: Reason;
  /** The copy Murmur would keep. */
  keep: number;
  songs: Copy[];
}

export interface VideoItem {
  track: Track;
  song: {
    video_id: string;
    url: string;
    title: string;
    artists: string[];
    album: string | null;
    duration: number | null;
    cover_url: string | null;
    /** `same_artist`: the same title on the same artist page, about as long. */
    how: "same_artist" | "search";
  };
  /** That song, when it's in the library too. */
  have: Track | null;
}

interface Job {
  running: boolean;
  done: number;
  total: number;
  error: string | null;
  /** Songs it hasn't got to yet. */
  waiting: number;
}
export interface Status {
  sound: Job & { available: boolean };
  videos: Job;
}

/** Why the songs are listed together, in words. */
export function reasonText(r: Reason): string {
  switch (r.why) {
    case "same_file":
      return "The same file, listed twice";
    case "same_link":
      return "The same link";
    case "same_sound":
      return "Same title and artist, and they sound the same";
    case "same_names":
      return "Same title, artist and length";
    case "sound_only":
      return "They sound the same, but have different names";
    case "length_unknown":
      return "Same title and artist, but the length of one isn't known";
    case "lengths_differ":
      return `Same title and artist, but one is ${r.seconds === 1 ? "a second" : `${r.seconds} seconds`} longer`;
    case "artist_missing":
      return "Same title and length, but one has no artist";
    case "artists_differ":
      return "Same title and length, but under different artists. One may be a reupload";
    case "other_edition":
      return "The titles name different editions, such as Remastered or Explicit";
    case "common_title":
      return "A title many albums use, on two different albums";
    case "album_version":
      return "One is from an album of live or other versions";
    case "sounds_different":
      return "Same title and artist, but they don't sound the same";
  }
}

/** "FLAC · 912 kbps · 31.4 MB", or where the song streams from. */
export function factsText(c: Copy): string {
  const t = c.track;
  if (t.file_path == null || t.file_missing) {
    const site = c.is_video
      ? "Streams a music video from YouTube"
      : t.source === "youtube"
        ? "Streams from YouTube"
        : t.source === "soundcloud"
          ? "Streams from SoundCloud"
          : null;
    return [t.file_missing ? "File missing" : null, site ?? (t.file_missing ? null : "No file")]
      .filter(Boolean)
      .join(" · ");
  }
  return [
    t.format?.toUpperCase(),
    c.bitrate_kbps ? `${c.bitrate_kbps.toLocaleString()} kbps` : null,
    c.size_bytes != null ? `${(c.size_bytes / 1048576).toFixed(1)} MB` : null,
  ]
    .filter(Boolean)
    .join(" · ");
}

export function lengthText(s: number | null): string {
  return s == null ? "" : formatTime(s);
}

/** How often a running job is asked about. */
const POLL = 1000;

export class Duplicates {
  groups = $state<Group[] | null>(null);
  videos = $state<VideoItem[]>([]);
  status = $state<Status | null>(null);
  error = $state<string | null>(null);
  #library: Library;
  #timer: ReturnType<typeof setTimeout> | null = null;
  #open = false;

  constructor(library: Library) {
    this.#library = library;
  }

  /** The page is open: loads it, and follows what's running. */
  open() {
    this.#open = true;
    void this.load();
    void this.#follow();
  }

  close() {
    this.#open = false;
    if (this.#timer) clearTimeout(this.#timer);
    this.#timer = null;
  }

  async load() {
    try {
      const [g, v] = await Promise.all([
        get<{ groups: Group[] }>("/api/duplicates"),
        get<{ items: VideoItem[] }>("/api/duplicates/videos"),
      ]);
      this.groups = g.groups;
      this.videos = v.items;
      this.error = null;
    } catch (e) {
      this.error = e instanceof Error ? e.message : String(e);
    }
  }

  async #follow() {
    if (this.#timer) clearTimeout(this.#timer);
    this.#timer = null;
    const before = this.status;
    try {
      this.status = await get<Status>("/api/duplicates/status");
    } catch {
      /* the connection screen handles a backend that's gone */
    }
    const now = this.status;
    if (!now || !this.#open) return;
    // What a job found shows once it's done.
    if ((before?.sound.running && !now.sound.running) || (before?.videos.running && !now.videos.running)) await this.load();
    if (this.#open && (now.sound.running || now.videos.running)) this.#timer = setTimeout(() => void this.#follow(), POLL);
  }

  /** Listens to the files that haven't been, or stops. */
  listen(run: boolean) {
    return this.#job("/api/duplicates/sound", run);
  }

  /** Asks YouTube Music about the saved links that haven't been checked, or stops. */
  checkVideos(run: boolean) {
    return this.#job("/api/duplicates/videos/check", run);
  }

  async #job(path: string, run: boolean) {
    try {
      await post(path, { run });
    } catch (e) {
      this.#library.say(e);
    }
    await this.#follow();
  }

  /** Every list and count that could show the songs reads them again. */
  async #changed() {
    this.#library.restored();
    this.#library.changed();
    await this.load();
  }

  /** Makes a change that `/undo` takes back, as one step for Undo. */
  async #step<T>(path: string, body: unknown, text: (r: T) => string, back: (r: T) => [string, unknown?]) {
    try {
      const r = await post<T>(path, body);
      this.#library.undo?.push(text(r), async () => {
        const [p, b] = back(r);
        await post(p, b);
        await this.#changed();
      });
    } catch (e) {
      this.#library.say(e);
    }
    await this.#changed();
  }

  /** Merges each group's other songs into the one to keep. */
  merge(picks: { keep: number; merge: number[] }[]) {
    return this.#step<{ undo: number }>(
      "/api/duplicates/merge",
      { groups: picks },
      () => (picks.length === 1 ? "Merged into one song" : `Merged copies of ${picks.length} songs`),
      (r) => [`/api/duplicates/merge/undo/${r.undo}`],
    );
  }

  /** "Not duplicates": these songs aren't listed together again. */
  notSame(ids: number[], from: number | null = null) {
    const body = (dismissed: boolean) => (from == null ? { ids, dismissed } : { ids, from, dismissed });
    return this.#step("/api/duplicates/dismiss", body(true), () => "Won't be listed together again", () => [
      "/api/duplicates/dismiss",
      body(false),
    ]);
  }

  /** Gives saved music videos the link of the song itself. */
  swap(ids: number[]) {
    return this.#step<{ undo: number }>(
      "/api/duplicates/videos/swap",
      { ids },
      () => (ids.length === 1 ? "Swapped a video for its song" : `Swapped ${ids.length} videos for their songs`),
      (r) => [`/api/duplicates/videos/undo/${r.undo}`],
    );
  }

  keepVideo(id: number) {
    return this.#step("/api/duplicates/videos/keep", { id, keep: true }, () => "Kept the video", () => [
      "/api/duplicates/videos/keep",
      { id, keep: false },
    ]);
  }
}
