// Turning stored peaks into the bars the seek bar draws.

/** What the bars' height stands for (Settings, Appearance). The backend measures it. */
export type Measure = "level" | "tops" | "heard";
export const MEASURES: readonly { value: Measure; label: string }[] = [
  { value: "level", label: "Average level" },
  { value: "tops", label: "Peaks" },
  { value: "heard", label: "Heard loudness" },
];

/** Where a song's waveform is, measured that way. */
export function waveformPath(song: { kind: "track"; track_id: number } | { kind: "stream"; url: string }, measure: Measure): string {
  const query = new URLSearchParams();
  if (song.kind === "stream") query.set("url", song.url);
  if (measure !== "level") query.set("measure", measure);
  const path = song.kind === "track" ? `/api/playback/waveform/${song.track_id}` : "/api/playback/waveform/stream";
  return query.size ? `${path}?${query}` : path;
}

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
