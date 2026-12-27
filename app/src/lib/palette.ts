// Matching and ranking for the command palette. Every entry is
// made ready once (normalized words), so typing stays quick over a few
// thousand songs. Forgiving the way lists are searched (find.ts), plus
// swapped letters, and ranked so what was most likely meant comes first.

import { normalize } from "./find";

export type Kind = "command" | "page" | "playlist" | "artist" | "album" | "song";

export interface Searchable {
  kind: Kind;
  title: string;
  /** Shown beside the title, and searched too (a song's artist and album). */
  sub?: string | null;
  /** Other words that should find it; never shown. */
  keywords?: string;
}

export interface Ready<T extends Searchable> {
  entry: T;
  title: string;
  titleWords: string[];
  titleCompact: string;
  otherWords: string[];
  otherCompact: string;
}

/** A name that's all punctuation or symbols ("!!!", "???") keeps them,
 * so it can still be typed. */
const words = (s: string) => normalize(s) || s.toLowerCase().trim();

/** Scripts written without spaces: one character is already worth finding. */
const UNSPACED = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Thai}]/u;

export function ready<T extends Searchable>(entry: T): Ready<T> {
  const title = words(entry.title);
  const other = normalize(`${entry.sub ?? ""} ${entry.keywords ?? ""}`);
  return {
    entry,
    title,
    titleWords: title.split(" ").filter(Boolean),
    titleCompact: title.replace(/ /g, ""),
    otherWords: other.split(" ").filter(Boolean),
    otherCompact: other.replace(/ /g, ""),
  };
}

/** Whether `a` becomes `b` with at most `max` typos (a swap counts as one). */
function close(a: string, b: string, max: number): boolean {
  if (Math.abs(a.length - b.length) > max) return false;
  let before: number[] = [];
  let prev = Array.from({ length: b.length + 1 }, (_, i) => i);
  for (let i = 1; i <= a.length; i++) {
    const cur = [i];
    let best = i;
    for (let j = 1; j <= b.length; j++) {
      let v = Math.min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
      if (i > 1 && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1]) v = Math.min(v, before[j - 2] + 1);
      cur.push(v);
      best = Math.min(best, v);
    }
    if (best > max) return false;
    before = prev;
    prev = cur;
  }
  return prev[b.length] <= max;
}

function typoIn(word: string, words: readonly string[]): boolean {
  // Short words have too many neighbours to guess at.
  if (word.length < 4) return false;
  const max = word.length >= 8 ? 2 : 1;
  return words.some((w) => close(word, w.slice(0, word.length), max) || close(word, w, max));
}

export interface Hit<T> {
  entry: T;
  score: number;
  /** Found only by forgiving a typo. */
  typo: boolean;
}

/** How well an entry answers the query, or null when a word isn't in it. */
function score<T extends Searchable>(r: Ready<T>, words: readonly string[], whole: string): Hit<T> | null {
  let total = 0;
  let typo = false;
  for (const w of words) {
    // A single letter only counts at the start of a word.
    const inside = w.length > 1 || UNSPACED.test(w);
    if (r.titleWords.includes(w)) total += 100;
    else if (r.titleWords.some((x) => x.startsWith(w))) total += 80;
    else if (r.otherWords.includes(w)) total += 60;
    else if (inside && r.titleCompact.includes(w)) total += 55;
    else if (r.otherWords.some((x) => x.startsWith(w))) total += 50;
    else if (inside && r.otherCompact.includes(w)) total += 30;
    else if (typoIn(w, r.titleWords)) ((total += 35), (typo = true));
    else if (typoIn(w, r.otherWords)) ((total += 20), (typo = true));
    else return null;
  }
  total /= words.length;
  if (r.title === whole) total += 150;
  else if (r.title.startsWith(whole)) total += 70;
  else if (r.titleCompact.startsWith(whole.replace(/ /g, ""))) total += 40;
  // Of two equal matches, the shorter name is the closer one.
  total -= Math.min(20, r.title.length / 5);
  return { entry: r.entry, score: total, typo };
}

export const GROUP_LABELS: Record<Kind, string> = {
  command: "Actions",
  page: "Go to",
  playlist: "Playlists",
  artist: "Artists",
  album: "Albums",
  song: "Songs",
};

/** Most of each kind that show for a query. */
export const LIMITS: Record<Kind, number> = { command: 6, page: 5, playlist: 5, artist: 4, album: 4, song: 8 };

/** When two kinds match about as well, which goes first. */
const BOOST: Record<Kind, number> = { page: 30, command: 25, playlist: 15, artist: 10, album: 5, song: 0 };

export interface Group<T> {
  kind: Kind;
  label: string;
  items: T[];
  /** How many more matched than are shown. */
  more: number;
}

/** The entries that match, grouped by kind, the best group and entry first. */
export function search<T extends Searchable>(all: readonly Ready<T>[], text: string): Group<T>[] {
  const whole = words(text);
  const asked = whole.split(" ").filter(Boolean);
  if (!asked.length) return [];
  const byKind = new Map<Kind, Hit<T>[]>();
  for (const r of all) {
    const hit = score(r, asked, whole);
    if (!hit) continue;
    const list = byKind.get(r.entry.kind);
    if (list) list.push(hit);
    else byKind.set(r.entry.kind, [hit]);
  }
  const groups = [...byKind].map(([kind, hits]) => {
    // Guesses only show when nothing of that kind matches as typed.
    const sure = hits.filter((h) => !h.typo);
    const kept = (sure.length ? sure : hits).sort((a, b) => b.score - a.score);
    return { kind, best: kept[0].score + BOOST[kind], kept };
  });
  groups.sort((a, b) => b.best - a.best);
  return groups.map(({ kind, kept }) => ({
    kind,
    label: GROUP_LABELS[kind],
    items: kept.slice(0, LIMITS[kind]).map((h) => h.entry),
    more: Math.max(0, kept.length - LIMITS[kind]),
  }));
}
