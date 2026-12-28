// The player as the UI sees it: a mirror of the backend's playback state,
// kept current by its event stream. Nothing here is decided by the UI; every
// action is a request to the backend, and the backend's events update this.

import { rawOf } from "./plainerror";
import { getContext, setContext } from "svelte";
import { accentOf, blendHsl } from "./accent";
import type { CoverLook } from "./coverlooks";
import type { Measure } from "./waveform";
import { ApiError, coverUrl, get, listenAll, post } from "./api";
import { Commands } from "./commands";
import type { Undo } from "./undo.svelte";
import type {
  ItemSpec,
  OutputDevices,
  PlayerState,
  PlayerView,
  QueueItem,
  QueueView,
  Repeat,
  StreamHints,
  Track,
} from "./types";

const KEY = Symbol("player");

export function providePlayer(p: Player) {
  setContext(KEY, p);
}

/** The player, or null when the playback module is off. */
export function usePlayer(): Player | null {
  return getContext<Player | undefined>(KEY) ?? null;
}

const REPEAT_ORDER: Repeat[] = ["off", "all", "one"];

export function nextRepeat(r: Repeat): Repeat {
  return REPEAT_ORDER[(REPEAT_ORDER.indexOf(r) + 1) % REPEAT_ORDER.length];
}

/** Seconds as m:ss or h:mm:ss. */
export function formatTime(secs: number | null | undefined): string {
  if (secs == null || !Number.isFinite(secs) || secs < 0) return "0:00";
  const s = Math.floor(secs);
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const ss = String(s % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

/** The cover to show for a queue item: the track's own, or the stream's thumbnail. */
export function itemCover(item: QueueItem | null | undefined): string | null {
  if (!item) return null;
  return item.kind === "track" ? coverUrl(item.track_id) : item.cover_url;
}

/**
 * A link reduced to the song it points to, so two forms of the same link
 * compare equal: the backend cleans links it plays (an album's songs come
 * with `&list=…`, which it drops), and YouTube Music shares YouTube's ids.
 */
export function linkKey(url: string): string {
  let u: URL;
  try {
    u = new URL(url);
  } catch {
    return url;
  }
  const host = u.hostname.toLowerCase().replace(/^(www|m)\./, "");
  const parts = u.pathname.split("/").filter(Boolean);
  if (host === "youtu.be" && parts[0]) return `youtube:${parts[0]}`;
  if (host === "youtube.com" || host === "music.youtube.com") {
    const id =
      u.searchParams.get("v") ??
      (["shorts", "live", "embed"].includes(parts[0]) ? parts[1] : null);
    if (id) return `youtube:${id}`;
  }
  return `${host}/${parts.join("/")}`.toLowerCase();
}

const ACCENT_STEP_MS = 50;

interface Leaving {
  song: QueueItem;
  position: number;
  duration: number | null;
  /** When `position` was true; a seek moves it. */
  at: number;
  /** When the fade began. */
  since: number;
}

/** A sound measured by the backend: the waveform and the envelopes of its low
 *  end, highs and mids, all 0-255. */
export interface Measured {
  peaks: number[];
  bass?: number[];
  treble?: number[];
  mid?: number[];
  duration?: number;
  loudness?: number | null;
}

export interface OnScreen {
  /** Seconds, and the whole length (0 until known). */
  readonly time: number;
  readonly duration: number;
  readonly playing: boolean;
  /** It fills the whole window: nothing moves or lights up around it. */
  readonly whole: boolean;
  /** Seconds into its sound right now, finer than `time`. */
  heard(): number;
  /** Sound is really coming out: not paused, loading or seeking. */
  sounding(): boolean;
  /** Its own sound, measured: for the seek bar and what moves with the music. */
  measured(): Promise<Measured>;
  seek(seconds: number): void;
  toggle(): void;
}

export class Player {
  /** Where queue edits are remembered for Undo; set by the shell. */
  undo: Undo | null = null;
  view = $state<PlayerView | null>(null);
  queue = $state<QueueItem[]>([]);
  /** Last position from the backend, and when it arrived (performance.now()). */
  position = $state(0);
  positionAt = $state(0);
  /** A failed request, shown briefly in the player bar. */
  notice = $state<string | null>(null);
  /** Track ids and stream links whose waveform became ready; the seek bar
   *  refetches on a change. */
  waveformReady = $state<Record<string, number>>({});
  /** Plays per library song, from the play log. */
  plays = $state<Record<number, number>>({});
  /** The playing song's cover color, or null for the fallback. */
  accent = $state<string | null>(null);
  /** Where a play starts from, sent along with it so "Locate playing song"
   *  can go back there. The shell sets it to the open screen. */
  playingFrom: () => unknown = () => null;
  #accentFor: string | null = null;
  #accentTimer: ReturnType<typeof setInterval> | undefined;
  #stop: (() => void) | null = null;
  #commands = new Commands("/api/playback");
  /** Counts the times something was picked to play. */
  #picks = 0;
  #noticeTimer: ReturnType<typeof setTimeout> | undefined;
  /** Volume not sent yet, whether a volume request is in flight, and until
   *  when the backend's echoes of older volumes are ignored. */
  #volumeWanted: number | null = null;
  #volumeSending = false;
  #volumeHoldUntil = 0;
  /** After a seek: where we asked to go and until when, so the backend's older positions (still on their way) don't flick it back. */
  #seekTarget: { to: number; at: number; until: number } | null = null;

  /** How the old cover turns into the new one while `fade` runs. */
  coverLook: () => CoverLook = () => "fade";
  /** What the drawn waveform's height stands for. */
  waveMeasure: () => Measure = () => "level";
  /** Seconds of the crossfade under way, or 0: what changes with the song blends over it. */
  get fade(): number {
    return this.view?.fade ?? 0;
  }

  /**
   * The song fading out, while one does. The seek bar stays with it until the
   * fade is over, so a click there lands in the song it showed.
   */
  leaving = $state<Leaving | null>(null);

  /** The song the seek bar shows. */
  get seekSong(): QueueItem | null {
    return this.leaving?.song ?? this.current;
  }

  get seekDuration(): number | null {
    return this.leaving ? this.leaving.duration : (this.view?.duration ?? null);
  }

  seekPosition(now: number = performance.now()): number {
    const l = this.leaving;
    if (!l) return this.positionNow(now);
    const at = l.position + (Math.max(0, now - l.at) / 1000) * (this.view?.speed ?? 1);
    return l.duration == null ? at : Math.min(l.duration, at);
  }

  /** Seeks in the song the seek bar shows. */
  seekShown(position: number) {
    const l = this.leaving;
    if (!l) return this.seek(position);
    const to = Math.max(0, position);
    this.leaving = { ...l, position: to, at: performance.now() };
    return this.#send("/seek", { position: to, uid: l.song.uid });
  }

  get current(): QueueItem | null {
    return this.view?.current ?? null;
  }

  get playing(): boolean {
    return this.view?.playing ?? false;
  }

  /** Items after the current one. */
  get upNext(): QueueItem[] {
    const i = this.view?.index;
    return i == null ? this.queue : this.queue.slice(i + 1);
  }

  /** Something with its own clock is what's playing, in the song's place (a
   *  music video): the seek bar, the waveform and the play button are its. */
  screen = $state.raw<OnScreen | null>(null);

  /** The position now, moving on between the backend's updates while playing. */
  positionNow(now = performance.now()): number {
    const v = this.view;
    if (!v) return 0;
    let p = this.position;
    if (v.playing && !v.loading && v.sounding !== false) p += (Math.max(0, now - this.positionAt) / 1000) * (v.speed ?? 1);
    return v.duration != null ? Math.min(p, v.duration) : p;
  }

  start() {
    this.load();
    this.loadPlays();
    this.#commands.start();
    this.#stop = listenAll(
      "/api/playback/events",
      {
        player: (d) => this.#setView(d as PlayerView),
        queue: (d) => {
          const q = d as QueueView;
          this.queue = q.items;
        },
        position: (d) => {
          const p = d as { position: number; duration: number | null };
          this.#setBackendPosition(p.position);
          if (this.view && p.duration != null) this.view.duration = p.duration;
        },
        // A stream wouldn't start and the backend moved on.
        skipped: (d) => {
          const { title, age_restricted } = d as { title: string | null; age_restricted?: boolean };
          const why = age_restricted ? "age-restricted on YouTube" : "couldn't play";
          this.say(title ? `Skipped “${title}”, ${why}` : `Skipped a song, ${why}`);
        },
        // A song counted as a play: counts are fetched again, since a stream
        // can count for a library song through its link.
        played: () => void this.loadPlays(),
        waveform: (d) => {
          const w = d as { track_id?: number; url?: string };
          const key = w.url ?? String(w.track_id);
          this.waveformReady = {
            ...this.waveformReady,
            [key]: (this.waveformReady[key] ?? 0) + 1,
          };
        },
      },
      () => this.load(),
    );
  }

  stop() {
    this.#commands.stop();
    this.#stop?.();
    this.#stop = null;
  }

  async load() {
    try {
      const s = await get<PlayerState>("/api/playback/state");
      const { queue, ...view } = s;
      this.queue = queue;
      this.#setView(view);
    } catch {
      /* the connection screen handles a backend that's gone */
    }
  }

  async loadPlays() {
    try {
      const r = await get<{ counts: Record<string, number> }>("/api/playback/plays/counts");
      const next: Record<number, number> = {};
      for (const [id, n] of Object.entries(r.counts)) next[Number(id)] = n;
      this.plays = next;
    } catch {
      /* counts are extra; the lists work without them */
    }
  }

  #setView(v: PlayerView) {
    // While the volume slider is moving, the backend's player events still
    // carry the older volumes it's working through; the slider keeps its own.
    if (
      this.view &&
      (this.#volumeSending || performance.now() < this.#volumeHoldUntil)
    ) {
      v = { ...v, volume: this.view.volume };
    }
    // Before the new view replaces the old: what was on screen as a fade began.
    const before = this.view?.current;
    if (!v.fade) this.leaving = null;
    else if (!this.view?.fade && before && before.uid !== v.current?.uid) {
      const at = performance.now();
      this.leaving = { song: before, position: this.positionNow(), duration: this.view?.duration ?? null, at, since: at };
    }
    // Another song: where we last asked to seek no longer applies.
    if (this.view?.current?.uid !== v.current?.uid) this.#seekTarget = null;
    this.view = v;
    this.#setBackendPosition(v.position);
    this.#updateAccent();
  }

  #updateAccent() {
    const src = itemCover(this.current);
    if (src === this.#accentFor) return;
    this.#accentFor = src;
    if (!src || typeof Image === "undefined") {
      this.accent = null;
      return;
    }
    accentOf(src).then((a) => {
      if (this.#accentFor === src) this.#showAccent(a);
    });
  }

  /** Takes on a new accent: at once, or over the crossfade when one is running. */
  #showAccent(to: string | null) {
    clearInterval(this.#accentTimer);
    const from = this.accent;
    const ms = this.fade * 1000;
    if (!ms || !from || !to) {
      this.accent = to;
      return;
    }
    const began = performance.now();
    this.#accentTimer = setInterval(() => {
      // A skip or pause ends the fade, and the color lands with it.
      const t = this.fade ? (performance.now() - began) / ms : 1;
      this.accent = blendHsl(from, to, t);
      if (t >= 1) clearInterval(this.#accentTimer);
    }, ACCENT_STEP_MS);
  }

  /**
   * A position the backend reported. Right after a seek it can still be the old one (the request and the events cross),
   * which would show the song jumping to the new spot, back, and to the new spot again: those are skipped until the
   * backend catches up with where we asked to go (or a second passes).
   */
  #setBackendPosition(p: number) {
    const hold = this.#seekTarget;
    if (hold) {
      const now = performance.now();
      const expected = hold.to + (this.view?.playing ? ((now - hold.at) / 1000) * (this.view.speed ?? 1) : 0);
      if (now < hold.until && Math.abs(p - expected) > 1.5) return;
      this.#seekTarget = null;
    }
    this.#setPosition(p);
  }

  #setPosition(p: number) {
    this.position = p;
    this.positionAt = performance.now();
  }

  async #send(path: string, body?: unknown) {
    try {
      await this.#commands.send(path, body);
    } catch (e) {
      this.say(e instanceof ApiError ? e.message : String(e));
    }
  }

  say(text: string) {
    this.notice = text;
    clearTimeout(this.#noticeTimer);
    // A notice with Details is a toast, which closes itself.
    if (!rawOf(text)) this.#noticeTimer = setTimeout(() => (this.notice = null), 6000);
  }

  /**
   * For a pick whose songs have to be read first: call it at the click, and
   * play only if it still says yes once they're there. Something picked
   * meanwhile isn't pushed aside by the older click.
   */
  picking(): () => boolean {
    const mine = ++this.#picks;
    return () => mine === this.#picks;
  }

  /** Replaces the queue with `items` and plays the one at `start`, from
   *  `from` (by default, the screen that's open). `picked`: the user chose
   *  that very song, so if it won't start, nothing else plays instead. */
  playItems(items: ItemSpec[], start = 0, from: unknown = this.playingFrom(), picked = false) {
    this.#picks++;
    const body = { items, start, ...(from ? { from } : {}), ...(picked ? { picked } : {}) };
    return this.#send("/play", body);
  }

  /** Plays a list's highlights one after another; songs with none in full. */
  playHighlights(ids: number[]) {
    this.#picks++;
    const from = this.playingFrom();
    const items = ids.map((track_id) => ({ track_id }));
    return this.#send("/play", { items, start: 0, highlights: true, ...(from ? { from } : {}) });
  }

  setHighlightsOnly(on: boolean) {
    if (this.view) this.view.highlights_only = on;
    return this.#send("/highlights-only", { on });
  }

  /** Plays the start of a list that's still being read. `add` puts what's
   *  read later into the same queue (mixed in when shuffle is on), and says
   *  false once something else was picked, so the reading can stop. */
  playStart(items: ItemSpec[], start: number, from: unknown = this.playingFrom()) {
    const mine = ++this.#picks;
    const of = Math.floor(Math.random() * 2 ** 48) + 1;
    let sent = this.#send("/play", { items, start, more: of, ...(from ? { from } : {}) });
    return {
      add: async (rest: ItemSpec[]) => {
        await sent;
        if (mine !== this.#picks) return false;
        if (rest.length) sent = this.#send("/queue/add", { items: rest, of });
        await sent;
        return true;
      },
    };
  }

  /** Plays one song from `at` seconds, replacing the queue like any play. */
  playItemAt(item: ItemSpec, at: number, from: unknown = this.playingFrom()) {
    this.#picks++;
    const body = { items: [item], start: 0, at: Math.max(0, at) };
    return this.#send("/play", from ? { ...body, from } : body);
  }

  /** Plays one song from `at` seconds as a preview (battle mode): it
   *  replaces the queue like any play, but never goes into the play log. */
  preview(item: ItemSpec, at: number) {
    return this.#send("/play", { items: [item], start: 0, at: Math.max(0, at), preview: true });
  }

  playTracks(ids: number[], start = 0, from?: unknown, picked = false) {
    return this.playItems(
      ids.map((track_id) => ({ track_id })),
      start,
      from ?? this.playingFrom(),
      picked,
    );
  }

  /** "Stop after this song": on until it stops, or another
   *  song plays. */
  setStopAfter(on: boolean) {
    if (this.view) this.view.stop_after = on;
    return this.#send("/stop-after", { on });
  }

  /** The sleep timer: pause after this many minutes; null turns it off. */
  setSleep(minutes: number | null) {
    return this.#send("/sleep", { minutes });
  }

  /** The output devices and the chosen one. Throws with a plain message. */
  devices() {
    return get<OutputDevices>("/api/playback/devices");
  }

  /** Plays through this device from now on; null for the system's default. */
  setDevice(name: string | null) {
    return post("/api/playback/device", { name });
  }

  playUrl(url: string, hints: StreamHints = {}) {
    return this.playItems([{ url, ...hints }]);
  }

  playNext(items: ItemSpec[]) {
    return this.#send("/queue/next", { items });
  }

  addToQueue(items: ItemSpec[]) {
    return this.#send("/queue/add", { items });
  }

  toggle() {
    // The button changes at once; the backend's player event confirms it.
    if (this.view && this.current) {
      // Keep the clock where it is now, so pausing doesn't jump it back.
      this.#setPosition(this.positionNow());
      this.view.playing = !this.view.playing;
    }
    return this.#send("/toggle");
  }

  pause() {
    if (this.view) {
      this.#setPosition(this.positionNow());
      this.view.playing = false;
    }
    return this.#send("/pause");
  }

  next() {
    return this.#send("/next");
  }

  previous() {
    return this.#send("/previous");
  }

  seek(position: number) {
    // Shown at once; the backend confirms.
    this.#setPosition(Math.max(0, position));
    const now = performance.now();
    this.#seekTarget = { to: Math.max(0, position), at: now, until: now + 1500 };
    return this.#send("/seek", { position: Math.max(0, position) });
  }

  seekBy(delta: number) {
    return this.seekShown(this.seekPosition() + delta);
  }

  /**
   * Dragging the slider fires many changes. One request is in flight at a
   * time and only the latest value goes next, so the backend never falls
   * behind and the slider never walks back through old values.
   */
  async setVolume(volume: number) {
    if (this.view) this.view.volume = volume;
    this.#volumeWanted = volume;
    if (this.#volumeSending) return;
    this.#volumeSending = true;
    try {
      while (this.#volumeWanted != null) {
        const v = this.#volumeWanted;
        this.#volumeWanted = null;
        await this.#send("/volume", { volume: v });
      }
    } finally {
      this.#volumeSending = false;
      this.#volumeHoldUntil = performance.now() + 500;
    }
  }

  setMuted(muted: boolean) {
    return this.#send("/mute", { muted });
  }

  /** `similar` also says whether shuffle mixes similar songs into a playlist;
   *  without it that stays as it was. */
  setShuffle(on: boolean, similar?: boolean) {
    return this.#send("/shuffle", similar == null ? { on } : { on, similar });
  }

  /** The shuffle button: off, on, and for a playlist on with similar songs. */
  cycleShuffle() {
    const v = this.view;
    if (!v?.can_similar) return this.setShuffle(!v?.shuffle);
    if (!v.shuffle) return this.setShuffle(true, false);
    return v.similar ? this.setShuffle(false, false) : this.setShuffle(true, true);
  }

  cycleRepeat() {
    return this.#send("/repeat", {
      mode: nextRepeat(this.view?.repeat ?? "off"),
    });
  }

  /** A queued song as the backend takes one, to put it back (undo). */
  #specOf(i: QueueItem): ItemSpec {
    const spec: ItemSpec =
      i.kind === "track"
        ? { track_id: i.track_id }
        : { url: i.url, title: i.title, artist: i.artist, duration: i.duration, cover_url: i.cover_url, pages: i.pages };
    if (i.autoplay) return { ...spec, autoplay: true };
    return i.suggested ? { ...spec, suggested: true } : spec;
  }

  async remove(uid: number) {
    const at = this.queue.findIndex((i) => i.uid === uid);
    const item = this.queue[at];
    await this.#send("/queue/remove", { uid });
    if (item && this.undo)
      this.undo.push(`Removed ${item.title ?? "a song"} from the queue`, () =>
        this.#send("/queue/add", { items: [this.#specOf(item)], at }),
      );
  }

  /** `autoplay`: whether it was dropped in Autoplay's part of up next. */
  move(uid: number, to: number, autoplay?: boolean) {
    // Moved at once so the drop doesn't jump back; the backend's queue event follows.
    const from = this.queue.findIndex((i) => i.uid === uid);
    const was = this.queue[from]?.autoplay ?? false;
    // Ctrl+Z puts it back where it was (it keeps its place in the queue by uid).
    if (from >= 0 && (from !== to || (autoplay != null && autoplay !== was)) && this.undo) {
      // One of Autoplay's taken as your own is removed and put back as it was.
      const item = this.queue[from];
      const adopted = was && autoplay === false;
      this.undo.push(
        "Moved a song in the queue",
        async () => {
          if (!adopted) return this.#moveTo(uid, from);
          await this.#send("/queue/remove", { uid });
          await this.#send("/queue/add", { items: [this.#specOf(item)], at: from });
        },
        false,
      );
    }
    return this.#moveTo(uid, to, autoplay);
  }

  #moveTo(uid: number, to: number, autoplay?: boolean) {
    const from = this.queue.findIndex((i) => i.uid === uid);
    if (from >= 0) {
      const q = this.queue.slice();
      const [item] = q.splice(from, 1);
      const moved = autoplay === false && item.autoplay ? { ...item, autoplay: false } : item;
      q.splice(Math.min(to, q.length), 0, moved);
      this.queue = q;
    }
    return this.#send("/queue/move", autoplay == null ? { uid, to } : { uid, to, autoplay });
  }

  async clear() {
    // Everything but the playing song goes. Undo puts back what was up next,
    // after that song; songs already played aren't queued to play again.
    // Autoplay's songs stay: the switch in Settings is for those.
    const at = (this.view?.index ?? -1) + 1;
    const gone = this.upNext.filter((i) => !i.autoplay);
    await this.#send("/queue/clear");
    if (gone.length && this.undo)
      this.undo.push(`Cleared ${gone.length === 1 ? "1 song" : `${gone.length} songs`} from the queue`, () =>
        this.#send("/queue/add", { items: gone.map((i) => this.#specOf(i)), at }),
      );
  }

  jump(uid: number) {
    this.#picks++;
    return this.#send("/queue/jump", { uid });
  }

  /** Whether this library track is the one playing (or paused). */
  isCurrentTrack(trackId: number): boolean {
    const c = this.current;
    return c?.kind === "track" && c.track_id === trackId;
  }

  /** Whether this song (a library track, or a link that streams) is playing. */
  isCurrentSong(
    song:
      | Pick<Track, "id" | "source_url">
      | { id?: number | null; source_url: string },
  ): boolean {
    const c = this.current;
    if (!c) return false;
    if (c.kind === "track") return song.id != null && c.track_id === song.id;
    return (
      song.source_url != null && linkKey(c.url) === linkKey(song.source_url)
    );
  }
}
