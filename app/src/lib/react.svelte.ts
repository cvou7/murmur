// The app answering the music (React module). One loop sets one
// CSS variable, `--react` (0 to about 1), on the page; the cover, the
// background glow and the waveform read it in CSS. The hits come from the
// waveform the backend already cached (the same request the seek bar makes),
// found once per song. Nothing runs while paused, hidden, switched off, or
// when the system asks for less motion.

import { getContext, setContext } from "svelte";
import { get, put } from "./api";
import { bassCurve, bassLevel, bassShape, findPulses, hitIndexAt, pulseAt, type Hit } from "./beats";
import type { Measured, OnScreen, Player } from "./player.svelte";

const KEY = Symbol("react");

export function provideReact(r: Reactor) {
  setContext(KEY, r);
}

/** The reactor, or null when the React module is off. */
export function useReact(): Reactor | null {
  return getContext<Reactor | undefined>(KEY) ?? null;
}

export type Strength = "subtle" | "normal" | "strong" | "intense" | "max";
export const STRENGTHS: readonly { value: Strength; label: string; detail: string }[] = [
  { value: "subtle", label: "Subtle", detail: "A soft glow and a slight swell." },
  { value: "normal", label: "Normal", detail: "Clear, still gentle." },
  { value: "strong", label: "Strong", detail: "Big and bright." },
  { value: "intense", label: "Intense", detail: "The whole window pumps. Rumble hits harder." },
  { value: "max", label: "Feel it", detail: "As much as it goes." },
];
/** The sync until the user sets one: a little early is what feels on time. */
const DEFAULT_OFFSET_MS = -150;
/** Shake and blur only happen at the top two strengths. */
export const punches = (s: Strength) => s === "intense" || s === "max";
/** How long the effects take to come in, and to fade out after a pause, in seconds. */
const FADE_IN = 0.2;
const FADE_OUT = 0.85;
/** And when the sound stops by itself (a stall, the next song loading): there is nothing to follow. */
const STALL_FADE = 0.2;
/**
 * How much the cover grows at full bass. Never past about 8% (the most Strong used to reach), at any
 * strength: that fits inside the panels' margins, so it can't push a scrollbar or ride over the title.
 */
const GROW: Record<Strength, number> = { subtle: 0.032, normal: 0.053, strong: 0.08, intense: 0.08, max: 0.08 };
/** How much of the shake and smear each strength gets (only the top two). */
const PUNCH: Record<Strength, number> = { subtle: 0, normal: 0, strong: 0, intense: 0.5, max: 1 };
/** How big the lyrics' bump gets at each strength (it scales the bass level, 0-1). */
const LYRIC_GAIN: Record<Strength, number> = { subtle: 0.5, normal: 0.7, strong: 0.9, intense: 1.1, max: 1.3 };
const GAIN: Record<Strength, number> = { subtle: 0.6, normal: 1, strong: 1.5, intense: 2.4, max: 3.6 };

interface Remote {
  enabled: boolean;
  strength: Strength;
  rumble: boolean;
  offset_ms: number;
  move_cover: boolean;
  glow: boolean;
  edge: boolean;
  backdrop: boolean;
  lyrics: boolean;
  volume: boolean;
  punch: boolean;
  punch_all: boolean;
}

/** Which elements (by class) use which values. An effect that uses one has to be listed here. */
const USES: [className: string, names: string[], only?: (el: Element) => boolean][] = [
  ["react-bloom", ["--react-glow"]],
  ["react-edge", ["--react-hi"]],
  ["beat", ["--react-back"]], // full screen's flash
  ["pulse", ["--react-cover-scale", "--react-blur"]], // covers
  ["roomy", ["--react-cover-scale", "--react-blur"]],
  ["seek", ["--react-glow"]], // the waveform
  ["tiles", ["--react-level", "--react-kick"]], // the effects panel
  ["bump", ["--react-lyric"], (el) => el.parentElement?.classList.contains("now") === true], // only the sung line swells
  ["shell", ["--react-shake-x", "--react-shake-y"]],
  ["steady", ["--react-shake-x", "--react-shake-y"]], // a video, to undo the shake
];

/** The shake is set on the whole window: keep it from being passed to everything inside. */
function keepShakeToItself() {
  for (const name of ["--react-shake-x", "--react-shake-y"]) {
    try {
      CSS.registerProperty({ name, syntax: "<number>", inherits: false, initialValue: "0" });
    } catch {
      // Already registered, or a test's page, which has no registry.
    }
  }
}

export class Reactor {
  enabled = $state(true);
  /** The strength in effect: the chosen one, or the one being tried. */
  strength = $state<Strength>("subtle");
  /** The strength the user has set. */
  chosen = $state<Strength>("subtle");
  #preview: Strength | null = null;
  rumble = $state(false);
  /** Sync, in ms: positive answers the music later, negative earlier. */
  offsetMs = $state(DEFAULT_OFFSET_MS);
  /** The cover swells too; off, only the light moves. */
  moveCover = $state(true);
  /** Which effects are on: the bottom glow, the edge light, the full-screen backdrop, the lyrics bump. */
  glow = $state(true);
  edge = $state(false);
  backdrop = $state(false);
  lyrics = $state(true);
  /** Follows Murmur's volume, gently. */
  volume = $state(true);
  /** At Feel it: the view shakes and smears a little on the hardest kicks. */
  punch = $state(true);
  /** Shake and blur outside full screen too. Off until turned on. */
  punchAll = $state(false);

  /** Voice and highs move the glow and flash too; bass keeps the pulse and shake. */
  #others = true;
  /** What those softer effects ride, and where it is now. */
  #soft: Float32Array | null = null;
  #shownSoft = 0;
  #hits: Hit[] = [];
  /** The bass level of the song playing, 0-1 each 20 ms-ish step, evened out; null when it has none. */
  #bass: Float32Array | null = null;
  #bassDt = 0.02;
  #shown = 0;
  /** The shake: when the last hard kick landed, how hard, and which way it jolts (alternates). */
  #shakeAt = -10;
  #shakeAmp = 0;
  #shakeSide = 1;
  #wasKick = 0;
  /** The highs, the same way (the edge light). */
  #treble: Float32Array | null = null;
  #shownHi = 0;
  /** Only the strong bass hits, for the extra snap on top of the level. */
  #punches: Hit[] = [];
  #lastBuzz = 0;
  #frameAt = 0;
  /** How much of the effect shows: 1 while playing, easing to 0 after a pause. */
  #fade = 0;
  #key = "";
  #seen = 0;
  /** The video whose sound is loaded, when one plays in the song's place. */
  #screen: OnScreen | null = null;
  #raf = 0;
  /** The last write left everything at rest. */
  #resting = false;
  /** The page's users of each value; the lists stay current as things open and close. */
  #targets = USES.map(([name, names, only]) => ({ elements: document.getElementsByClassName(name), names, only }));
  #lastHit = -1;
  #loadId = 0;
  #reduced = false;

  constructor(private player: Player) {}

  async load() {
    try {
      this.#apply(await get<Remote>("/api/react"));
    } catch {
      // Stays as it was; the settings screen shows the error when it asks.
    }
  }

  #apply(s: Remote) {
    this.enabled = s.enabled;
    this.chosen = s.strength;
    this.strength = this.#preview ?? s.strength;
    this.rumble = s.rumble;
    this.offsetMs = s.offset_ms ?? DEFAULT_OFFSET_MS;
    this.moveCover = s.move_cover ?? true;
    this.glow = s.glow ?? true;
    this.edge = s.edge ?? false;
    this.backdrop = s.backdrop ?? false;
    this.lyrics = s.lyrics ?? true;
    this.volume = s.volume ?? true;
    this.punch = s.punch ?? true;
    this.punchAll = s.punch_all ?? false;
  }

  /** Tries a strength without saving it; null goes back to the chosen one. */
  preview(s: Strength | null) {
    this.#preview = s;
    this.strength = s ?? this.chosen;
  }

  async set(change: Partial<Remote>) {
    this.#apply(await put<Remote>("/api/react/settings", change));
  }

  start() {
    keepShakeToItself();
    void this.load();
    const mq = window.matchMedia?.("(prefers-reduced-motion: reduce)");
    this.#reduced = mq?.matches ?? false;
    mq?.addEventListener?.("change", (e) => (this.#reduced = e.matches));
    const tick = () => {
      this.#raf = requestAnimationFrame(tick);
      this.#frame();
    };
    this.#raf = requestAnimationFrame(tick);
  }

  stop() {
    cancelAnimationFrame(this.#raf);
    this.enabled = false;
    this.#write(0);
  }

  /** The hits of the song playing (for tests). */
  get hits(): readonly Hit[] {
    return this.#hits;
  }

  /**
   * Hands the values to the elements that use them (see `USES`). `v` is the strength-scaled level, `hi` the
   * highs, `lvl` the plain 0-1 bass level and `amount` how much of the effect shows (the fade and the volume), 0-1.
   *
   * Never set them on the page's root: that restyles every element in the app each frame, which took most of a
   * processor core while music played, and all of one with a long list open.
   */
  #write(v: number, hi = 0, lvl = 0, amount = 0, bass = lvl, kick = 0, sx = 0, sy = 0, beat = 0, soft = v) {
    // The cover grows a little with the bass, capped (see GROW). The higher strengths show up in the other effects.
    const cover = this.moveCover ? 1 + GROW[this.strength] * amount * lvl : 1;
    // Each effect has its own variable, so each can be switched off alone.
    const out: Record<string, number> = {
      "--react-glow": this.glow ? soft : 0,
      "--react-cover-scale": cover,
      "--react-hi": this.edge ? hi : 0,
      "--react-back": this.backdrop ? soft : 0,
      // The lyrics get a range of their own: always below the cover's, so the words stay readable,
      // and never clipped, so the bump keeps following the bass at every strength.
      "--react-lyric": this.lyrics ? bass * amount * LYRIC_GAIN[this.strength] : 0,
      // Feel it only: a short jolt and smear on the hardest kicks (0 otherwise).
      "--react-blur": kick,
      "--react-shake-x": sx,
      "--react-shake-y": sy,
      // The level and the kicks as they are, whatever the strength: the panel's strength tiles.
      "--react-level": lvl * amount,
      "--react-kick": beat,
    };
    // Once everything is at rest there is nothing left to hand out: elements that appear later rest by
    // themselves (each CSS fallback). Looking for them every frame would walk the whole page whenever it
    // changes, which held up drawing long lists by seconds.
    const resting = Object.entries(out).every(([name, x]) => x === (name === "--react-cover-scale" ? 1 : 0));
    if (resting && this.#resting) return;
    this.#resting = resting;
    for (const { elements, names, only } of this.#targets) {
      for (const el of elements as HTMLCollectionOf<HTMLElement>) {
        if (only && !only(el)) continue;
        for (const name of names) {
          const value = out[name].toFixed(3);
          if (el.style.getPropertyValue(name) !== value) el.style.setProperty(name, value);
        }
      }
    }
  }

  #frame() {
    const p = this.player;
    const now = performance.now();
    const dtFrame = Math.min(0.1, Math.max(0, (now - this.#frameAt) / 1000));
    this.#frameAt = now;
    // A music video in the song's place has the sound: it's what is followed.
    // Over the whole screen it is left clean.
    const video = p.screen;
    if (!this.enabled || this.#reduced || document.hidden || !p.current || video?.whole) {
      this.#fade = 0;
      this.#write(0);
      return;
    }
    // Starts quickly, and when paused fades out over about 0.85 s; playing again mid-fade
    // brings it back from wherever it had got to.
    // Only while sound is really coming out: a song that is still loading, starting or stalled (its waveform
    // may well be known already) must not set the effects or the gamepad off.
    const playing = video ? video.playing : p.playing;
    const sounding = video ? video.playing && video.sounding() : p.playing && p.view?.sounding !== false && !p.view?.loading && !p.view?.starting && !p.view?.error;
    const toward = sounding ? 1 : 0;
    if (this.#fade !== toward) {
      const step = dtFrame / (toward > this.#fade ? FADE_IN : playing ? STALL_FADE : FADE_OUT);
      this.#fade = toward > this.#fade ? Math.min(1, this.#fade + step) : Math.max(0, this.#fade - step);
    }
    if (this.#fade === 0) {
      this.#write(0);
      return;
    }
    this.#follow();
    // Gently with the volume: full from half up, easing to a fifth near zero, still when muted.
    const vol = p.view?.volume ?? 100;
    const loud = !this.volume ? 1 : p.view?.muted ? 0 : vol >= 50 ? 1 : 0.2 + 0.8 * (Math.max(0, vol) / 50);
    if (!this.#hits.length && !this.#bass) {
      // No data (yet) for this song: what was showing from the last one eases away, not cut.
      this.#shown *= Math.exp(-dtFrame / 0.2);
      this.#shownHi *= Math.exp(-dtFrame / 0.2);
      const amountNow = this.#fade * loud;
      const hiNow = Math.min(1, this.#shownHi * Math.min(GAIN[this.strength], 2)) * amountNow;
      const vNow = Math.min(1, this.#shown) * GAIN[this.strength] * amountNow;
      this.#write(vNow < 0.01 ? 0 : vNow, hiNow < 0.01 ? 0 : hiNow, Math.min(1, this.#shown), amountNow);
      return;
    }
    const heard = (video ? video.heard() : p.positionNow()) - this.offsetMs / 1000;
    const amount = this.#fade * loud;
    let v: number;
    let hi = 0;
    let lvl = 0;
    let soft = 0;
    if (this.#bass) {
      // Rides the bass like a speaker cone: up fast, back down a little slower.
      const target = bassLevel(this.#bass, this.#bassDt, heard);
      const tau = target > this.#shown ? 0.035 : 0.14;
      this.#shown += (target - this.#shown) * (1 - Math.exp(-dtFrame / tau));
      // A strong kick adds a short snap on top of the level: hitting, not just pulsing.
      const punch = pulseAt(this.#punches, heard) * 0.5;
      lvl = Math.min(1, this.#shown + punch);
      v = Math.min(1.5, this.#shown + punch) * GAIN[this.strength] * amount;
      if (this.#soft) {
        // Gentler both ways than the bass, with no snap of its own.
        const s = bassLevel(this.#soft, this.#bassDt, heard);
        this.#shownSoft += (s - this.#shownSoft) * (1 - Math.exp(-dtFrame / (s > this.#shownSoft ? 0.05 : 0.18)));
      }
      soft = Math.max(v, this.#shownSoft * GAIN[this.strength] * amount);
      if (this.#treble) {
        const h = bassLevel(this.#treble, this.#bassDt, heard);
        this.#shownHi += (h - this.#shownHi) * (1 - Math.exp(-dtFrame / (h > this.#shownHi ? 0.03 : 0.1)));
        hi = Math.min(1, this.#shownHi * Math.min(GAIN[this.strength], 2)) * amount;
      }
      if (sounding) this.#buzz(now, this.#shown, this.#shownHi);
    } else {
      lvl = pulseAt(this.#hits, heard);
      v = lvl * GAIN[this.strength] * amount;
      soft = v;
    }
    // Under a hundredth nobody sees it; snap to 0 so the page is left alone.
    // The lyrics follow the bass level without the kick snap, which would pin them at their top.
    // Shake and smear: at Feel it, and half as much at Intense, only on kicks above half strength, and gone with the fade.
    const rawKick = this.punch && this.#bass && PUNCH[this.strength] > 0 ? Math.max(0, (pulseAt(this.#punches, heard) - 0.5) * 2) * amount : 0;
    const kickNow = rawKick * PUNCH[this.strength];
    const beat = this.#bass ? Math.max(0, (pulseAt(this.#punches, heard) - 0.5) * 2) * amount : 0;
    this.#write(v < 0.01 ? 0 : Math.round(v * 200) / 200, hi < 0.01 ? 0 : Math.round(hi * 200) / 200, lvl, amount, Math.min(1, this.#bass ? this.#shown : lvl), kickNow < 0.02 ? 0 : kickNow, ...this.#shake(now, rawKick, PUNCH[this.strength]), beat, soft < 0.01 ? 0 : Math.round(soft * 200) / 200);
    if (!this.#bass && sounding) this.#rumble(heard);
  }

  /**
   * One short, damped jolt per hard kick, not a random jitter: it snaps out about 4 px along one direction and settles
   * back in a tenth of a second, the way a speaker cabinet would. Returns the x and y offsets (in 2 px units).
   */
  #shake(now: number, kick: number, scale: number): [number, number] {
    // A new kick: it rises past 0.5 after being below 0.3.
    if (kick > 0.5 && this.#wasKick < 0.3) {
      this.#shakeAt = now;
      this.#shakeAmp = Math.min(1, kick) * scale;
      this.#shakeSide = -this.#shakeSide;
    }
    this.#wasKick = kick;
    const t = (now - this.#shakeAt) / 1000;
    if (t > 0.35) return [0, 0];
    const wave = Math.exp(-t / 0.07) * Math.cos(t * 2 * Math.PI * 14);
    const a = 2.2 * this.#shakeAmp * wave;
    return [a * this.#shakeSide, a * 0.4];
  }

  set others(on: boolean) {
    if (on === this.#others) return;
    this.#others = on;
    // Shape the song again on the next frame.
    this.#key = "\0";
  }

  /** Loads the hits when the song changes or its waveform has just become ready,
   *  or those of a video in its place. */
  #follow() {
    const video = this.player.screen;
    const c = this.player.current;
    const key = video ? "video" : c ? (c.kind === "track" ? String(c.track_id) : c.url) : "";
    const seen = video ? 0 : (this.player.waveformReady[key] ?? 0);
    if (key === this.#key && seen === this.#seen && video === this.#screen) return;
    this.#key = key;
    this.#seen = seen;
    this.#screen = video;
    this.#hits = [];
    this.#bass = null;
    this.#soft = null;
    this.#treble = null;
    this.#punches = [];
    this.#lastHit = -1;
    if (!video && !c) return;
    const id = ++this.#loadId;
    const path = video || !c
      ? ""
      : c.kind === "track"
        ? `/api/playback/waveform/${c.track_id}`
        : `/api/playback/waveform/stream?url=${encodeURIComponent(c.url)}`;
    void (video ? video.measured() : get<Partial<Measured>>(path))
      .then((w) => {
        if (id !== this.#loadId || !w.peaks) return;
        const duration = w.duration ?? (video ? video.duration : this.player.view?.duration) ?? 0;
        if (w.bass?.length && duration > 0) {
          // With the bass itself, the visuals follow its level, as hard as this song warrants.
          const shape = bassShape(w.bass, w.peaks, duration, w.loudness, this.#others ? w : undefined);
          this.#soft = shape.soft;
          this.#bass = shape.curve;
          this.#bassDt = shape.dt;
          this.#hits = shape.hits;
          this.#punches = shape.punches;
          if (w.treble?.length === w.bass.length) this.#treble = bassCurve(w.treble, shape.dt).map((v) => v * shape.gain);
        } else {
          // No low end sent: the loudness shape's pulses.
          this.#hits = findPulses(w.peaks, duration);
        }
      })
      .catch(() => {
        // Not measured yet (202/404): the waveform's "ready" event asks again. Otherwise this song just doesn't react.
      });
  }

  /** A gamepad shakes with the bass level (and a little with the highs), about 12 times a second. */
  #buzz(now: number, level: number, hi: number) {
    if (!this.rumble || !navigator.getGamepads || now - this.#lastBuzz < 80) return;
    this.#lastBuzz = now;
    if (level < 0.12) return;
    const boost = Math.max(1, GAIN[this.strength]);
    for (const pad of navigator.getGamepads()) {
      const a = (pad as (Gamepad & { vibrationActuator?: GamepadHapticActuator }) | null)?.vibrationActuator;
      void a?.playEffect?.("dual-rumble", {
        duration: 100,
        strongMagnitude: Math.min(1, level * 0.7 * boost),
        weakMagnitude: Math.min(1, (level * 0.4 + hi * 0.3) * boost),
      })?.catch?.(() => {});
    }
  }

  /** A gamepad shakes on the big hits, once each (when there is no bass data). */
  #rumble(t: number) {
    if (!this.rumble || !navigator.getGamepads) return;
    const i = hitIndexAt(this.#hits, t);
    if (i === this.#lastHit) return;
    const first = this.#lastHit === -1;
    this.#lastHit = i;
    const h = this.#hits[i];
    // Not on a seek into the middle of a hit's fade, and only the strong ones.
    if (first || !h || h.strength < 0.6 || t - h.t > 0.1) return;
    // The higher strengths shake harder too.
    const boost = Math.max(1, GAIN[this.strength]);
    for (const pad of navigator.getGamepads()) {
      const a = (pad as (Gamepad & { vibrationActuator?: GamepadHapticActuator }) | null)?.vibrationActuator;
      void a?.playEffect?.("dual-rumble", {
        duration: h.drop ? 220 : 90,
        strongMagnitude: Math.min(1, h.strength * (h.drop ? 0.9 : 0.5) * boost),
        weakMagnitude: Math.min(1, h.strength * 0.4 * boost),
      })?.catch?.(() => {});
    }
  }
}
