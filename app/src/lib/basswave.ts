// The shape of the bass visualizer's line. How tall it stands and
// when is the song's own bass (the backend's low-end envelope, shaped by
// `bassCurve`); the ripple itself is drawn. The line is pinned at both ends and
// each hit starts in the middle and runs outward.

import { bassLevel } from "./beats";

/** How long a hit takes to travel from the middle to an end, in seconds. */
export const TRAVEL = 0.12;
/** How fast the line vibrates, in cycles a second. */
export const VIBRATE_HZ = 6;
/** One ripple, crest to crest, in px. */
export const RIPPLE = 110;
/** How wide the rounding in the middle is, in px. */
const ROUND = RIPPLE / 4;
/** A gap in the bass this long, in seconds, keeps the line's colour. */
export const HOLD = 2;
/** And then it eases to grey over this long. */
export const GREY = 0.8;
/** Under this the line is flat: nothing worth moving for. */
const QUIET = 0.02;

/**
 * Writes the line's height at each of `out.length` points across a strip
 * `width` px wide, -1 to 1 (up is positive), for the song at `t` seconds.
 * `phase` is the vibration's angle, `amount` (0-1) fades the whole line.
 * Returns the tallest height, so a flat line needn't be drawn again.
 */
export function bassLine(out: Float32Array, curve: Float32Array, dt: number, t: number, width: number, phase: number, amount: number): number {
  const n = out.length;
  let tallest = 0;
  for (let i = 0; i < n; i++) {
    const u = n > 1 ? i / (n - 1) : 0.5;
    // Distance from the middle in px, rounded off there so the two halves meet without a corner.
    const x = (u - 0.5) * width;
    const d = Math.sqrt(x * x + ROUND * ROUND) - ROUND;
    const at = t - TRAVEL * 2 * (width > 0 ? d / width : 0);
    // Three readings 20 ms apart: smooth, without blunting a kick.
    const level = (bassLevel(curve, dt, at - 0.02) + 2 * bassLevel(curve, dt, at) + bassLevel(curve, dt, at + 0.02)) / 4;
    const a = level < QUIET ? 0 : level * amount * Math.sqrt(Math.max(0, Math.sin(Math.PI * u)));
    out[i] = a * Math.sin((2 * Math.PI * d) / RIPPLE - phase);
    tallest = Math.max(tallest, a);
  }
  return tallest;
}

/**
 * How coloured the line is, 0 (grey) to 1, `dt` seconds after `lit`. Bass brings the colour in quickly; a
 * short gap keeps it; a long silence, or no sound at all, eases it away.
 */
export function colourNext(lit: number, sounding: boolean, sinceBass: number, dt: number): number {
  if (sounding && sinceBass === 0) return Math.min(1, lit + dt / 0.15);
  if (sounding && sinceBass < HOLD) return lit;
  return Math.max(0, lit - dt / GREY);
}
