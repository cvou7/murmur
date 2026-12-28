// The arithmetic of highlights: stretches of a song, in seconds, in order.

export type Part = [start: number, end: number];

/** The shortest stretch worth marking, as the backend has it. */
export const SHORTEST = 2;

/** The parts with `a`–`b` marked too; what overlaps or touches becomes one. */
export function withPart(parts: readonly Part[], a: number, b: number): Part[] {
  const all: Part[] = [...parts, [Math.min(a, b), Math.max(a, b)] as Part].sort((x, y) => x[0] - y[0]);
  const out: Part[] = [];
  for (const [start, end] of all) {
    const last = out[out.length - 1];
    if (last && start <= last[1]) last[1] = Math.max(last[1], end);
    else out.push([start, end]);
  }
  return out;
}

export const withoutPart = (parts: readonly Part[], index: number): Part[] => parts.filter((_, i) => i !== index);

/** One end of one part moved to `to`. It stops short of the part's other end. */
export function withEdge(parts: readonly Part[], index: number, edge: 0 | 1, to: number): Part[] {
  const [start, end] = parts[index];
  const moved: Part = edge === 0 ? [Math.min(to, end - SHORTEST), end] : [start, Math.max(to, start + SHORTEST)];
  return withPart(withoutPart(parts, index), moved[0], moved[1]);
}

/** Which part holds `time`, or -1. */
export const partAt = (parts: readonly Part[], time: number): number => parts.findIndex(([a, b]) => time >= a && time <= b);

/** The part end within `reach` seconds of `time`, the nearest one. */
export function edgeAt(parts: readonly Part[], time: number, reach: number): { index: number; edge: 0 | 1 } | null {
  let best: { index: number; edge: 0 | 1 } | null = null;
  let distance = reach;
  parts.forEach((part, index) => {
    for (const edge of [0, 1] as const) {
      const d = Math.abs(part[edge] - time);
      if (d <= distance) {
        best = { index, edge };
        distance = d;
      }
    }
  });
  return best;
}
