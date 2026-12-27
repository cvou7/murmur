// Finds the hits in a song from its waveform, ahead of time.
//
// The waveform (playback module) is 2000 slices of how loud the song is
// (RMS, 0-255). A hit is a slice that is clearly louder than the second or
// so before it: a drum, a drop, a chord coming in. This is energy, not a beat
// grid: at about 0.1 s a slice it answers jumps, and doesn't count beats.
// Pure functions; the UI reads `pulseAt` as the song plays.

export interface Hit {
  /** Seconds into the song. */
  t: number;
  /** 0-1: how big the jump was. */
  strength: number;
  /** A drop: loud after a long quiet stretch. Lasts longer on screen. */
  drop: boolean;
  /** Bass hits only, 0-1: how much of its level arrived at once. A kick is high, a note swelling in is low. */
  sharp?: number;
}

/** How far above the recent average a slice must rise, out of 1. */
const MIN_JUMP = 0.12;
/** Hits closer than this are one hit. */
const MIN_GAP = 0.25;
/** The short look-back for a hit and the long one for a drop, in seconds. */
const SHORT = 1.2;
const LONG = 4;
const DROP_JUMP = 0.3;

export function findHits(peaks: readonly number[], duration: number): Hit[] {
  const n = peaks.length;
  if (n < 8 || !(duration > 0)) return [];
  const dt = duration / n;
  const e = peaks.map((p) => Math.min(255, Math.max(0, p)) / 255);
  // Running sums, so each slice's look-back averages cost nothing.
  const sum = new Float64Array(n + 1);
  for (let i = 0; i < n; i++) sum[i + 1] = sum[i] + e[i];
  const mean = (from: number, to: number) => (to > from ? (sum[to] - sum[from]) / (to - from) : e[Math.min(to, n - 1)]);
  const wShort = Math.max(3, Math.round(SHORT / dt));
  const wLong = Math.max(wShort + 1, Math.round(LONG / dt));

  const jumpAt = (i: number) => e[i] - mean(Math.max(0, i - wShort), i);
  const hits: Hit[] = [];
  for (let i = 1; i < n; i++) {
    // An onset: the first slice that rises clear of the recent average. A
    // loud stretch that carries on after it isn't hit again.
    if (jumpAt(i) < MIN_JUMP || jumpAt(i - 1) >= MIN_JUMP) continue;
    // How big it got over the next few slices of the rise.
    let top = i;
    for (let k = i + 1; k < Math.min(n, i + 4); k++) if (e[k] > e[top]) top = k;
    const jump = Math.max(jumpAt(i), e[top] - mean(Math.max(0, i - wShort), i));
    const longJump = e[top] - mean(Math.max(0, i - wLong), i);
    const hit: Hit = { t: i * dt, strength: Math.min(1, jump / 0.4), drop: longJump >= DROP_JUMP && i > wShort };
    const last = hits[hits.length - 1];
    if (last && hit.t - last.t < MIN_GAP) {
      if (hit.strength > last.strength) hits[hits.length - 1] = hit;
      continue;
    }
    hits.push(hit);
  }
  return hits;
}

/** How fast a pulse dies away, in seconds. */
const DECAY = 0.18;
const DROP_DECAY = 0.5;

/** The pulse at `t` seconds: the latest hit before it, fading. 0 to 1. */
export function pulseAt(hits: readonly Hit[], t: number): number {
  let lo = 0;
  let hi = hits.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (hits[mid].t <= t) lo = mid + 1;
    else hi = mid;
  }
  const h = hits[lo - 1];
  if (!h) return 0;
  const age = t - h.t;
  const decay = h.drop ? DROP_DECAY : DECAY;
  if (age > decay * 6) return 0;
  return h.strength * Math.exp(-age / decay);
}

/** Index of the hit that `t` is inside the fade of, or -1; to tell a new hit from the same one. */
export function hitIndexAt(hits: readonly Hit[], t: number): number {
  let lo = 0;
  let hi = hits.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (hits[mid].t <= t) lo = mid + 1;
    else hi = mid;
  }
  return lo - 1;
}

// --- A beat grid -----------------------------------------------------------
// Loud slices alone feel random (a snare, a vocal and a bass note all look the
// same). Most songs have a steady tempo, so the better answer is to find it:
// try every tempo and phase and keep the one whose beats fall on the song's
// rises most. Pulses then land on the beat, every beat, as loud as the music is
// there. Songs without a clear tempo keep the plain hits above.

const BPM_MIN = 75;
const BPM_MAX = 165;
/** How much better than a random grid the best one must be to be trusted. */
const MIN_CONFIDENCE = 1.6;

/** The song's pulses: on its beat grid when it has a clear one, else its hits. */
export function findPulses(peaks: readonly number[], duration: number): Hit[] {
  const hits = findHits(peaks, duration);
  const n = peaks.length;
  if (n < 64 || !(duration > 0)) return hits;
  const dt = duration / n;
  const e = peaks.map((p) => Math.min(255, Math.max(0, p)) / 255);
  // The rises: how much louder each slice is than the one before.
  const o = new Float64Array(n);
  let total = 0;
  for (let i = 1; i < n; i++) {
    o[i] = Math.max(0, e[i] - e[i - 1]);
    total += o[i];
  }
  const meanO = total / n;
  if (meanO <= 0) return hits;
  const at = (x: number) => {
    const i = Math.floor(x);
    if (i < 0 || i + 1 >= n) return 0;
    const f = x - i;
    return o[i] * (1 - f) + o[i + 1] * f;
  };

  let best = { score: 0, period: 0, phase: 0 };
  for (let bpm = BPM_MIN; bpm <= BPM_MAX; bpm += 0.25) {
    const period = 60 / bpm / dt;
    for (let phase = 0; phase < period; phase += 0.25) {
      let sum = 0;
      let k = 0;
      for (let x = phase; x < n - 1; x += period, k++) sum += at(x);
      const score = k ? sum / k : 0;
      if (score > best.score) best = { score, period, phase };
    }
  }
  if (best.score / meanO < MIN_CONFIDENCE) return hits;

  // Beats on the grid, where the song is playing (not in silence).
  const sorted = [...e].sort((a, b) => a - b);
  const floor = sorted[Math.floor(n / 2)] * 0.35;
  const rises = [...o].filter((v) => v > 0).sort((a, b) => a - b);
  const strong = rises[Math.floor(rises.length * 0.9)] || 1;
  const beats: Hit[] = [];
  let onBeat = 0;
  let grid = 0;
  for (let x = best.phase; x < n - 1; x += best.period) {
    // The loudest rise right around the beat (a slice either side).
    const i = Math.round(x);
    const r = Math.max(at(x), o[Math.max(0, i - 1)] * 0.8, o[Math.min(n - 1, i + 1)] * 0.8);
    if (e[Math.min(n - 1, i)] < floor) continue;
    grid++;
    if (r >= strong * 0.3) onBeat++;
    beats.push({ t: x * dt, strength: Math.min(1, 0.3 + 0.7 * (r / strong)), drop: false });
  }
  // A real tempo has a rise on most of its beats; a few big rises don't make one.
  if (grid < 16 || onBeat / grid < 0.4) return hits;
  // The drops still get their big, slow pulse in place of the beat next to them.
  for (const d of hits.filter((h) => h.drop)) {
    for (let j = beats.length - 1; j >= 0; j--) if (Math.abs(beats[j].t - d.t) < 0.3) beats.splice(j, 1);
    beats.push({ ...d, strength: 1 });
  }
  return beats.sort((a, b) => a.t - b.t);
}

// --- Bass hits -------------------------------------------------------------
// What a listener feels is the low end: kicks and bass notes. The backend
// sends the song's bass (below 150 Hz) in 20 ms steps; a hit is where it
// jumps up sharply, however loud the rest of the song is.

/** Hits closer than this are one (a kick and its tail). */
const BASS_GAP = 0.12;

export function findBassHits(bass: readonly number[], duration: number): Hit[] {
  const n = bass.length;
  if (n < 50 || !(duration > 0)) return [];
  const dt = duration / n;
  const e = bass.map((v) => Math.min(255, Math.max(0, v)) / 255);
  const sum = new Float64Array(n + 1);
  for (let i = 0; i < n; i++) sum[i + 1] = sum[i] + e[i];
  const mean = (from: number, to: number) => (to > from ? (sum[to] - sum[from]) / (to - from) : 0);
  const back = Math.max(3, Math.round(0.16 / dt));
  const long = Math.max(back + 1, Math.round(2 / dt));
  // How far each step rises above the bass just before it.
  const o = new Float64Array(n);
  for (let i = 1; i < n; i++) o[i] = Math.max(0, e[i] - mean(Math.max(0, i - back - 2), Math.max(0, i - 2)));
  const rises = Array.from(o).filter((v) => v > 0.02).sort((a, b) => a - b);
  if (rises.length < 8) return [];
  const p95 = rises[Math.floor(rises.length * 0.95)];
  const threshold = Math.max(0.07, 0.35 * p95);

  const hits: Hit[] = [];
  for (let i = 1; i < n; i++) {
    if (o[i] < threshold || o[i - 1] >= threshold) continue;
    // The top of the rise, over the next few steps.
    let top = i;
    for (let k = i + 1; k < Math.min(n, i + 4); k++) if (o[k] > o[top]) top = k;
    if (e[top] < 0.2) continue;
    const hit: Hit = {
      t: i * dt,
      strength: Math.min(1, 0.3 + 0.7 * (o[top] / p95)),
      drop: mean(Math.max(0, i - long), i) < 0.12 && e[top] > 0.5 && i > long,
      sharp: Math.min(1, o[top] / e[top]),
    };
    const last = hits[hits.length - 1];
    if (last && hit.t - last.t < BASS_GAP) {
      if (hit.strength > last.strength) hits[hits.length - 1] = hit;
      continue;
    }
    hits.push(hit);
  }
  return hits;
}

/**
 * The bass shaped for riding: 0 at quiet bass, 1 at loud, a little hard-pressed so kicks stand out.
 * "Quiet" and "loud" are half the whole song's range and half the last few seconds' around each
 * point (about +-4 s), so a quiet verse still moves and a wall of bass still pumps.
 */
export function bassCurve(bass: readonly number[], dt = 0.02): Float32Array {
  const n = bass.length;
  const range = (from: number, to: number): [number, number] => {
    const part = Float32Array.from(bass.slice(from, to)).sort();
    const lo = part[Math.floor(part.length * 0.15)];
    // A song whose bass hardly moves gets a floor on the range, so its noise doesn't fire the effect.
    return [lo, Math.max(lo + 40, part[Math.floor(part.length * 0.97)])];
  };
  const [gLo, gHi] = range(0, n);
  const half = Math.max(10, Math.round(4 / dt));
  const block = Math.max(5, Math.round(0.5 / dt));
  const blocks: [number, number][] = [];
  for (let c = 0; c < n + block; c += block) blocks.push(range(Math.max(0, c - half), Math.min(n, c + half) || n));
  return Float32Array.from(bass, (v, i) => {
    const f = i / block;
    const k = Math.min(blocks.length - 2, Math.floor(f));
    const w = Math.min(1, f - k);
    const lo = (gLo + blocks[k][0] * (1 - w) + blocks[k + 1][0] * w) / 2;
    const hi = (gHi + blocks[k][1] * (1 - w) + blocks[k + 1][1] * w) / 2;
    return Math.pow(Math.min(1, Math.max(0, (v - lo) / Math.max(1, hi - lo))), 1.6);
  });
}

/** The curve's level at `t` seconds (between its steps, smoothly). */
export function bassLevel(curve: Float32Array, dt: number, t: number): number {
  if (t <= 0 || curve.length === 0) return 0;
  const x = t / dt;
  const i = Math.floor(x);
  if (i + 1 >= curve.length) return 0;
  const f = x - i;
  return curve[i] * (1 - f) + curve[i + 1] * f;
}

// --- How hard a song moves things -------------------------------------------
// The stored bass is measured against the song's own loudest moment, so alone
// it makes a mellow song pump as hard as a loud one. The song's loudness, how
// loud this part of it is, and whether its bass hits or swells put that back.

/** Songs at or under this loudness (LUFS) move the least; at or over LOUD, fully. */
const SOFT_LUFS = -21;
const LOUD_LUFS = -10;
const LEAST = 0.2;
/** A song needs this much weight, and a hit this sharpness, for a jolt. */
const PUNCH_WEIGHT = 0.6;
const PUNCH_SHARP = 0.5;

const clamp = (v: number, lo = 0, hi = 1) => Math.min(hi, Math.max(lo, v));

/** 0.2-1: how much the song as a whole should move, from its integrated loudness. */
export function loudnessWeight(lufs: number | null | undefined): number {
  if (lufs == null) return 1;
  return clamp(LEAST + (1 - LEAST) * ((lufs - SOFT_LUFS) / (LOUD_LUFS - SOFT_LUFS)), LEAST, 1);
}

/** How much each part of the song should move against its usual loud parts (0.35-1), from the waveform, over about 4 s. */
function sections(peaks: readonly number[], duration: number): (t: number) => number {
  const n = peaks.length;
  if (!n) return () => 1;
  const sum = new Float64Array(n + 1);
  for (let i = 0; i < n; i++) sum[i + 1] = sum[i] + peaks[i];
  const half = Math.max(1, Math.round((2 * n) / duration));
  const around = Float64Array.from(peaks, (_, i) => {
    const from = Math.max(0, i - half);
    const to = Math.min(n, i + half + 1);
    return (sum[to] - sum[from]) / (to - from);
  });
  const loud = Float64Array.from(around).sort()[Math.floor(n * 0.75)] || 1;
  return (t) => clamp(Math.sqrt(around[Math.min(n - 1, Math.max(0, Math.floor((t / duration) * n)))] / loud), 0.35, 1);
}

export interface BassShape {
  /** The bass to ride, 0-1 every `dt` seconds. */
  curve: Float32Array;
  dt: number;
  hits: Hit[];
  /** The hits hard enough to jolt. A mellow song or a quiet part has none. */
  punches: Hit[];
  /** 0-1: how much of full movement the song gets. */
  gain: number;
  /** For the softer effects: the bass, or the voice and highs where they are stronger. */
  soft: Float32Array;
}

/** A song's bass as everything that moves to it should follow it. */
export function bassShape(
  bass: readonly number[],
  peaks: readonly number[],
  duration: number,
  lufs: number | null | undefined,
  /** The mids and highs, for `soft`. Leave out to follow bass only. */
  others?: { mid?: readonly number[]; treble?: readonly number[] },
): BassShape {
  const dt = duration / bass.length;
  const hits = findBassHits(bass, duration);
  const sharp = hits.map((h) => h.sharp ?? 0).sort((a, b) => a - b);
  // Bass that only swells moves things less than bass that hits.
  const punchy = sharp.length ? clamp((sharp[Math.floor(sharp.length * 0.6)] - 0.25) / 0.35) : 0;
  const weight = loudnessWeight(lufs);
  const gain = weight * (0.65 + 0.35 * punchy);
  const part = sections(peaks, duration);
  const shaped = (band: readonly number[]) => bassCurve(band, dt).map((v, i) => v * gain * part(i * dt));
  const curve = shaped(bass);
  let soft = curve;
  if (others?.mid?.length === bass.length) {
    const mid = shaped(others.mid);
    const high = others.treble?.length === bass.length ? shaped(others.treble) : null;
    // A little under the bass, so a beat still reads as the beat.
    soft = curve.map((v, i) => Math.max(v, mid[i] * 0.8, (high?.[i] ?? 0) * 0.65));
  }
  const punches =
    weight < PUNCH_WEIGHT ? [] : hits.filter((h) => h.strength >= 0.6 && (h.sharp ?? 0) >= PUNCH_SHARP && part(h.t) >= 0.7);
  return { curve, dt, hits, punches, gain, soft };
}
