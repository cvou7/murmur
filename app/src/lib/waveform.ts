// Turning stored peaks into the bars the seek bar draws.

/** Groups peaks into `bars` (each the loudest of its group), scaled so the loudest is 1. */
export function barHeights(peaks: readonly number[], bars: number): number[] {
  if (peaks.length === 0 || bars <= 0) return [];
  const out: number[] = [];
  for (let i = 0; i < bars; i++) {
    const start = Math.floor((i * peaks.length) / bars);
    const end = Math.max(start + 1, Math.floor(((i + 1) * peaks.length) / bars));
    let m = 0;
    for (let j = start; j < end && j < peaks.length; j++) m = Math.max(m, peaks[j]);
    out.push(m);
  }
  const max = Math.max(...out);
  return max > 0 ? out.map((v) => v / max) : out;
}
