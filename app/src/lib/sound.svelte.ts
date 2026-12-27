// The Sound module's choices: equalizer, speed and loudness. The
// backend keeps and applies them; this only shows them and asks for changes.

import { getContext, setContext } from "svelte";
import { ApiError, get, post, put } from "./api";

export const SOUND_KEY = Symbol("sound");

export function provideSound(s: SoundStore) {
  setContext(SOUND_KEY, s);
}

/** The sound choices, or null when the module is off (or playback is). */
export function useSound(): SoundStore | null {
  return getContext<SoundStore | undefined>(SOUND_KEY) ?? null;
}

export const BANDS = ["31", "62", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"] as const;
export const MAX_GAIN = 12;
export const SPEEDS = [0.75, 1, 1.25, 1.5] as const;
export const USUAL_TARGET = -18;

export const PRESETS: readonly { label: string; gains: number[] }[] = [
  { label: "Flat", gains: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0] },
  { label: "More bass", gains: [6, 5, 4, 2, 0, 0, 0, 0, 0, 0] },
  { label: "Less bass", gains: [-6, -5, -4, -2, 0, 0, 0, 0, 0, 0] },
  { label: "Vocals", gains: [-3, -2, -1, 0, 2, 4, 4, 3, 1, 0] },
  { label: "More treble", gains: [0, 0, 0, 0, 0, 0, 2, 4, 5, 6] },
  { label: "Bass and treble", gains: [5, 4, 2, 0, -2, -2, 0, 2, 4, 5] },
];

/** The preset these bands are, or "Custom". */
export function presetName(gains: readonly number[]): string {
  return PRESETS.find((p) => p.gains.every((g, i) => g === gains[i]))?.label ?? "Custom";
}

/** 1.25 as "1.25×". */
export const speedLabel = (speed: number) => `${Number(speed.toFixed(2))}×`;

interface Remote {
  eq_on: boolean;
  eq: number[];
  speed: number;
  keep_pitch: boolean;
  normalizing: boolean;
  target_lufs: number;
  crossfade: boolean;
  crossfade_secs: number;
}

export interface SoundChange {
  eq_on?: boolean;
  eq?: number[];
  speed?: number;
  keep_pitch?: boolean;
  normalize?: boolean;
  target_lufs?: number;
  crossfade?: boolean;
  crossfade_secs?: number;
}

export class SoundStore {
  loaded = $state(false);
  eqOn = $state(false);
  eq = $state<number[]>(PRESETS[0].gains.slice());
  speed = $state(1);
  keepPitch = $state(false);
  normalizing = $state(false);
  target = $state(USUAL_TARGET);
  crossfade = $state(false);
  crossfadeSecs = $state(4);
  error = $state<string | null>(null);

  #practising: Promise<void> = Promise.resolve();
  /** A slider is being dragged: an answer must not move it from under the pointer. */
  holding = false;
  /** Counts the changes sent, so only the newest one's answer is taken. */
  #sent = 0;

  #take(r: Remote) {
    if (!Array.isArray(r?.eq)) return;
    this.eqOn = r.eq_on;
    this.eq = r.eq;
    this.speed = r.speed;
    this.keepPitch = r.keep_pitch;
    this.normalizing = r.normalizing;
    this.target = r.target_lufs;
    this.crossfade = r.crossfade;
    this.crossfadeSecs = r.crossfade_secs;
    this.loaded = true;
  }

  async #try(work: () => Promise<void>) {
    try {
      await work();
      this.error = null;
    } catch (e) {
      this.error = e instanceof ApiError ? e.message : String(e);
    }
  }

  load() {
    return this.#try(async () => this.#take(await get<Remote>("/api/sound")));
  }

  set(change: SoundChange) {
    this.holding = false;
    const mine = ++this.#sent;
    return this.#try(async () => {
      const r = await put<Remote>("/api/sound/settings", change);
      if (mine === this.#sent && !this.holding) this.#take(r);
    });
  }

  /** A speed just for timing lyrics, pitch kept; null goes back to the
   *  user's own. Never saved. */
  practice(speed: number | null) {
    // One at a time, so a quick change can't arrive before the one it follows.
    this.#practising = this.#practising.then(() =>
      this.#try(async () => void (await post("/api/sound/practice", { speed }))),
    );
    return this.#practising;
  }
}
