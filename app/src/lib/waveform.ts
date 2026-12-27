// Turning stored peaks into the bars the seek bar draws.

/**
 * Groups peaks into `bars`, scaled so the tallest is 1. A stored peak is a
 * slice's power next to the song's loudest. A bar averages the power of its
 * group and stands as high as that level (its square root), so one hit
 * doesn't set the bar and a loud part next to a louder one still reads as loud.
 */
export function barHeights(peaks: readonly number[], bars: number): number[] {
  if (peaks.length === 0 || bars <= 0) return [];
  const out: number[] = [];
  for (let i = 0; i < bars; i++) {
    const start = Math.floor((i * peaks.length) / bars);
    const end = Math.min(peaks.length, Math.max(start + 1, Math.floor(((i + 1) * peaks.length) / bars)));
    let sum = 0;
    for (let j = start; j < end; j++) sum += peaks[j];
    out.push(sum / (end - start));
  }
  const max = Math.max(...out);
  return max > 0 ? out.map((v) => Math.sqrt(v / max)) : out;
}
