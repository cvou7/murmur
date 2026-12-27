// The user's own lyrics while they're written and timed: reading
// pasted LRC, keeping times while the words change, and stamping lines as the
// song plays. No state here; the editor holds the lines.

import type { FoundLyrics } from "./lyrics.svelte";

/** A line so far. An empty one with a time is where the singing stops;
 * without one it's a gap between verses. */
export interface OwnLine {
  text: string;
  time: number | null;
}

const round = (t: number) => Math.round(Math.max(0, t) * 100) / 100;
const tidy = (s: string) => s.replace(/\s+/g, " ").trim();

/** Pasted synced lyrics (`[01:02.50]words`), or null when it's plain text. */
export function parseLrc(text: string): OwnLine[] | null {
  const out: { text: string; time: number }[] = [];
  let offset = 0;
  for (const raw of text.split(/\r\n|\r|\n/)) {
    const off = raw.match(/^\s*\[offset:\s*([+-]?\d+)\s*\]\s*$/i);
    if (off) offset = Number(off[1]) / 1000;
    let rest = raw.trim();
    const times: number[] = [];
    for (let m; (m = rest.match(/^\[(\d{1,3}):(\d{1,2})(?:[.:](\d{1,3}))?\]\s*/)); rest = rest.slice(m[0].length))
      times.push(Number(m[1]) * 60 + Number(m[2]) + (m[3] ? Number(`0.${m[3]}`) : 0));
    const words = tidy(rest.replace(/<\d{1,3}:\d{1,2}(?:[.:]\d{1,3})?>/g, ""));
    for (const time of times) out.push({ time, text: words });
  }
  if (out.length < 2) return null;
  // A positive offset means the words come sooner.
  return out.map((l) => ({ text: l.text, time: round(l.time - offset) })).sort((a, b) => a.time - b.time);
}

/** The lines to start from: the lyrics that show now. */
export function linesOf(found: Pick<FoundLyrics, "synced" | "plain"> | null): OwnLine[] {
  if (found?.synced) return found.synced.map((l) => ({ text: l.text, time: l.time }));
  return found?.plain ? found.plain.split("\n").map((text) => ({ text: tidy(text), time: null })) : [];
}

export const textOf = (lines: OwnLine[]) => lines.map((l) => l.text).join("\n");

/** The lines for the text as typed. Lines that stayed keep their times, and
 * so does a line whose words were only corrected in place. */
export function retext(old: OwnLine[], text: string): OwnLine[] {
  const pasted = parseLrc(text);
  if (pasted) return pasted;
  const words = text.split(/\r\n|\r|\n/).map(tidy);
  while (words.length && !words[words.length - 1]) words.pop();
  while (words.length && !words[0]) words.shift();
  const out: OwnLine[] = words.map((text) => ({ text, time: null }));
  // The same start and end stay as they are; between them, the longest run
  // of lines both have in order.
  let a = 0;
  while (a < old.length && a < out.length && old[a].text === out[a].text) out[a].time = old[a++].time;
  let ea = old.length;
  let eb = out.length;
  while (ea > a && eb > a && old[ea - 1].text === out[eb - 1].text) out[--eb].time = old[--ea].time;
  const n = ea - a;
  const m = eb - a;
  if (!n || !m) return out;
  const best = Array.from({ length: n + 1 }, () => new Uint16Array(m + 1));
  for (let i = n - 1; i >= 0; i--)
    for (let j = m - 1; j >= 0; j--)
      best[i][j] = old[a + i].text === out[a + j].text ? best[i + 1][j + 1] + 1 : Math.max(best[i + 1][j], best[i][j + 1]);
  let i = 0;
  let j = 0;
  let fromI = 0;
  let fromJ = 0;
  // As many lines gone as new ones in their place: they were corrected.
  const between = () => {
    if (i - fromI === j - fromJ) for (let k = 0; k < i - fromI; k++) out[a + fromJ + k].time = old[a + fromI + k].time;
  };
  while (i < n && j < m) {
    if (old[a + i].text === out[a + j].text) {
      between();
      out[a + j++].time = old[a + i++].time;
      fromI = i;
      fromJ = j;
    } else if (best[i + 1][j] >= best[i][j + 1]) i++;
    else j++;
  }
  i = n;
  j = m;
  between();
  return out;
}

export const count = (lines: OwnLine[]) => {
  const words = lines.filter((l) => l.text);
  return { all: words.length, timed: words.filter((l) => l.time != null).length };
};

/** The next line with words from `from` on (any, or only one with no time yet); -1 for none. */
export function nextLine(lines: OwnLine[], from: number, untimed = false): number {
  return lines.findIndex((l, i) => i >= from && !!l.text && (!untimed || l.time == null));
}

/** Line `i` starts at `t`. Times that no longer fit around it are dropped, so
 * the lines stay in order and those get tapped again. */
export function stamp(lines: OwnLine[], i: number, t: number): OwnLine[] {
  const time = round(t);
  return lines.map((l, j) => {
    if (j === i) return { ...l, time };
    const off = l.time != null && (j < i ? l.time > time : l.time < time);
    return off ? { ...l, time: null } : l;
  });
}

/** The singing stops at `t`, before line `next`: an empty line there gets the
 * time, or a new one does. Returns the lines and where `next` is now. */
export function pauseAt(lines: OwnLine[], next: number, t: number): { lines: OwnLine[]; next: number } {
  const at = next < 0 ? lines.length : next;
  if (at > 0 && !lines[at - 1].text) return { lines: stamp(lines, at - 1, t), next };
  const more = [...lines.slice(0, at), { text: "", time: null }, ...lines.slice(at)];
  return { lines: stamp(more, at, t), next: next < 0 ? next : next + 1 };
}

/** The song went back to `t` while line `next` was up: the first line before
 * it that starts after `t`, which is heard again, or `next` itself. */
export function heardAgain(lines: OwnLine[], next: number, t: number): number {
  const i = lines.findIndex((l) => !!l.text && l.time != null && l.time > t);
  return i >= 0 && i < next ? i : next;
}

/** Moves one line's time, never past the lines around it. */
export function nudge(lines: OwnLine[], i: number, by: number): OwnLine[] {
  const now = lines[i]?.time;
  if (now == null) return lines;
  const before = lines.slice(0, i).reverse().find((l) => l.time != null)?.time ?? 0;
  const after = lines.slice(i + 1).find((l) => l.time != null)?.time ?? Infinity;
  const time = round(Math.min(after, Math.max(before, now + by)));
  return lines.map((l, j) => (j === i ? { ...l, time } : l));
}

/** Moves the picked lines' times together, for words that all come early or
 * late. They keep their spacing and stay between the lines that aren't
 * picked, so a move stops short rather than squashing or reordering them. */
export function shift(lines: OwnLine[], picked: ReadonlySet<number>, by: number): OwnLine[] {
  let room = Math.abs(by);
  let before = 0;
  const moving = (i: number) => picked.has(i) && lines[i]?.time != null;
  // Each picked line has as far to go as the nearest one staying put.
  const order = by < 0 ? lines.map((_, i) => i) : lines.map((_, i) => lines.length - 1 - i);
  if (by > 0) before = Infinity;
  for (const i of order) {
    const t = lines[i].time;
    if (t == null) continue;
    if (moving(i)) room = Math.min(room, Math.max(0, Math.abs(t - before)));
    else before = t;
  }
  const d = Math.sign(by) * room;
  return lines.map((l, i) => (moving(i) ? { ...l, time: round(l.time! + d) } : l));
}

/** "1:02.5" */
export function stampText(t: number): string {
  const tenths = Math.round(t * 10);
  const s = Math.floor(tenths / 10);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}.${tenths % 10}`;
}

/** The words auto-timing is asked about: every line that has some. */
export const wordsOf = (lines: OwnLine[]) => lines.filter((l) => l.text).map((l) => l.text);

/**
 * Puts automatically found times on the lines that have none. A time the line
 * already has stays, and one that would put the lines out of order is left
 * out. Null when the words changed since they were timed.
 */
export function applyTimes(
  lines: OwnLine[],
  words: string[],
  times: (number | null)[],
): { lines: OwnLine[]; filled: number } | null {
  const mine = wordsOf(lines);
  if (mine.length !== words.length || mine.some((w, i) => w !== words[i])) return null;
  const out = lines.slice();
  let word = 0;
  let filled = 0;
  let last = 0;
  for (let i = 0; i < out.length; i++) {
    const l = out[i];
    const t = l.text ? times[word++] : null;
    if (l.time == null && t != null) {
      const next = lines.slice(i + 1).find((x) => x.time != null)?.time;
      if (t >= last && (next == null || t <= next)) {
        out[i] = { ...l, time: t };
        filled++;
      }
    }
    last = out[i].time ?? last;
  }
  return { lines: out, filled };
}
