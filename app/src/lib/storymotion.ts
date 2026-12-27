// The arithmetic of the moving Stats view: easing, and the day-by-day bands of
// the top artists.

export const clamp = (v: number, a = 0, b = 1) => Math.min(b, Math.max(a, v));
export const ease = (t: number) => 1 - Math.pow(1 - clamp(t), 3);

/** Plays per day for each name, over every day from the first play to the last. */
export function bands<E extends { at: number; skip: boolean; song: number }>(events: readonly E[], has: (song: number, name: number) => boolean, names: number): { days: Date[]; plays: number[][] } {
  const played = events.filter((e) => !e.skip);
  if (!played.length) return { days: [], plays: [] };
  const day = (at: number) => {
    const d = new Date(at * 1000);
    return new Date(d.getFullYear(), d.getMonth(), d.getDate());
  };
  const times = played.map((e) => e.at);
  const days: Date[] = [];
  for (let d = day(Math.min(...times)); d <= day(Math.max(...times)); d = new Date(d.getFullYear(), d.getMonth(), d.getDate() + 1)) days.push(d);
  const index = new Map(days.map((d, i) => [d.getTime(), i]));
  const plays = Array.from({ length: names }, () => Array<number>(days.length).fill(0));
  for (const e of played) {
    const i = index.get(day(e.at).getTime())!;
    for (let n = 0; n < names; n++) if (has(e.song, n)) plays[n][i]++;
  }
  return { days, plays };
}
