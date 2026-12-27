export interface TimedComment {
  id: string;
  text: string;
  at: number | null;
  author: string;
  avatar: string | null;
}

/**
 * The comments to draw along a waveform: those left at a moment in the song,
 * in song order, never two pictures on top of each other. Where several share
 * a spot the first written stays (the site lists newest first).
 */
export function spread(comments: readonly TimedComment[], duration: number, width: number, size: number): TimedComment[] {
  if (duration <= 0 || width <= 0 || size <= 0) return [];
  const slots = new Map<number, TimedComment>();
  for (const c of comments) {
    if (c.at == null || c.at < 0 || c.at > duration) continue;
    slots.set(Math.floor(((c.at / duration) * width) / size), c);
  }
  return [...slots.entries()].sort((a, b) => a[0] - b[0]).map(([, c]) => c);
}
