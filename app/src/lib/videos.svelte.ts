// Music videos in full screen. The backend's `videos` module says
// whether the song on screen has an official music video and serves it; the
// UI only shows it.

import { getContext, setContext } from "svelte";
import { get, post, url } from "./api";
import type { Measured } from "./player.svelte";
import type { QueueItem } from "./types";

const KEY = Symbol("videos");

export function provideVideos(v: VideoStore) {
  setContext(KEY, v);
}

/** A stretch of the song that's in the video: the video is at the song's
 *  time plus `shift`. */
export interface Segment {
  from: number;
  to: number;
  shift: number;
}

/** Where the song is when the video is at `v`. In a stretch that isn't in the
 *  song (a skit, say) it stays where the last matched stretch ended; before
 *  the first one it's -1, so no line is lit early. */
export function songTime(segments: Segment[], v: number): number {
  let held = -1;
  for (const s of segments) {
    if (v >= s.from + s.shift && v < s.to + s.shift) return v - s.shift;
    if (s.to + s.shift <= v) held = Math.max(held, s.to);
  }
  return held;
}

/** Where the video is when the song is at `t`; null when the video hasn't
 *  that part of the song. */
export function videoTime(segments: Segment[], t: number): number | null {
  const s = segments.find((s) => t >= s.from && t < s.to);
  return s ? Math.max(0, t + s.shift) : null;
}

/** A video on screen, told in the song's time, for the lyrics beside it. */
export interface VideoClock {
  positionNow(): number;
  seek(songSeconds: number): void;
}

/** How long an opened video is used again, so switching views is quick. */
const KEEP_MS = 10 * 60 * 1000;

function body(item: QueueItem) {
  return item.kind === "track"
    ? { track_id: item.track_id }
    : { url: item.url, title: item.title, artist: item.artist, duration: item.duration };
}

/** Videos, or null when the module is off: no button anywhere then. */
export function useVideos(): VideoStore | null {
  return getContext<VideoStore | undefined>(KEY) ?? null;
}

/** A song's video. */
export interface SongVideo {
  id: string;
  /** The artist's visualizer, there being no video. */
  visualizer: boolean;
  /** The user's own choice. */
  picked: boolean;
}

/** An upload that may be the song's video, for the user to choose. */
export interface Suggestion {
  video_id: string;
  title: string;
  channel: string;
  duration: number | null;
}

interface Answer {
  video_id: string | null;
  visualizer?: boolean;
  picked?: boolean;
}

function keyOf(item: QueueItem) {
  return item.kind === "track" ? `t:${item.track_id}` : `u:${item.url}`;
}

/** Where a video's picture and, apart from it, its sound are read. */
export interface VideoStreams {
  token: string;
  video: string;
  audio: string | null;
}

export class VideoStore {
  /** Videos already found. "None" isn't kept here: the backend knows, and
   *  may only be unable to say for the moment. */
  #found = new Map<string, SongVideo>();

  #keep(item: QueueItem, a: Answer): SongVideo | null {
    if (!a.video_id) {
      this.#found.delete(keyOf(item));
      return null;
    }
    const video = { id: a.video_id, visualizer: a.visualizer ?? false, picked: a.picked ?? false };
    this.#found.set(keyOf(item), video);
    return video;
  }

  /** The song's official music video, or null. */
  async find(item: QueueItem, leave?: AbortSignal): Promise<SongVideo | null> {
    return this.#found.get(keyOf(item)) ?? this.#keep(item, await post<Answer>("/api/videos/find", body(item), leave));
  }

  /** Forgets what was found or picked, and looks once more. */
  async again(item: QueueItem): Promise<SongVideo | null> {
    return this.#keep(item, await post<Answer>("/api/videos/again", body(item)));
  }

  /** Uploads that may be the video, though none can be shown to be. */
  async suggest(item: QueueItem): Promise<Suggestion[]> {
    return (await post<{ videos?: Suggestion[] }>("/api/videos/suggest", body(item))).videos ?? [];
  }

  /** Keeps the video at `link` for the song. */
  async pick(item: QueueItem, link: string): Promise<SongVideo | null> {
    return this.#keep(item, await post<Answer>("/api/videos/pick", { song: body(item), link }));
  }

  #open = new Map<string, { at: number; streams: VideoStreams }>();

  /** `item` is the song it's opened for. */
  async open(videoId: string, item: QueueItem, leave?: AbortSignal): Promise<VideoStreams> {
    const had = this.#open.get(videoId);
    if (had && Date.now() - had.at < KEEP_MS) return had.streams;
    const s = await post<VideoStreams>("/api/videos/open", { video_id: videoId, song: body(item) }, leave);
    const streams = { token: s.token, video: url(s.video), audio: s.audio ? url(s.audio) : null };
    this.#open.set(videoId, { at: Date.now(), streams });
    return streams;
  }

  /** It wouldn't play: read its addresses afresh next time. */
  forget(videoId: string) {
    this.#open.delete(videoId);
  }

  /** The open video's own sound, measured the way a song's is. */
  measured(token: string): Promise<Measured> {
    return get<Measured>(`/api/videos/waveform/${token}`);
  }

  /** Where the video's sound has the song (listening takes a little while). */
  async timing(token: string, item: QueueItem): Promise<Segment[]> {
    return (await post<{ segments: Segment[] }>("/api/videos/timing", { token, song: body(item) })).segments;
  }
}
