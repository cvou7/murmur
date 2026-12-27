// Search results from YouTube Music and SoundCloud in one list, best match
// first (online first, library inline). Neither
// site says how good a match is, so a result whose name is the query comes
// first (spaces and case aside, so "lucybedroque" is "Lucy Bedroque"), then
// names that start with it, then names that hold all its words, then the
// rest; within each, `group` (albums and EPs before singles), then the sites
// take turns in their own order. Only the first page of each is sorted:
// results that load as you scroll go after what's shown, so nothing already
// on screen moves.
import { matches, normalize, query } from "./find";

/** How many of each site's first results are sorted by match. */
export const RANKED = 20;

const compact = (s: string) => normalize(s).replace(/ /g, "");

/** How well a name matches the words: 0 best, 3 not at all. */
export function matchTier(text: string, name: string): number {
  const q = query(text);
  if (!q) return 3;
  const want = compact(text);
  const n = compact(name);
  if (n === want) return 0;
  if (n.startsWith(want)) return 1;
  if (matches(q, [name])) return 2;
  return 3;
}

export function mergeRanked<T>(
  text: string,
  lists: readonly (readonly T[])[],
  names: (t: T) => readonly (string | null | undefined)[],
  group: (t: T) => number = () => 0,
): T[] {
  const tier = (t: T, i: number): number =>
    i >= RANKED ? 4 : Math.min(3, ...names(t).filter((n): n is string => !!n).map((n) => matchTier(text, n)));
  const all = lists.flatMap((l, site) => l.map((t, i) => ({ t, i, site, tier: tier(t, i), g: i >= RANKED ? 0 : group(t) })));
  return all
    .sort((a, b) => a.tier - b.tier || a.g - b.g || a.i - b.i || a.site - b.site)
    .map((x) => x.t);
}

/** The same thing on both sites (an album with the same title by the same
 * first artist, spaces and case aside) shown once: the better-placed one,
 * with the others it stands for. */
export function sameOnce<T>(items: readonly T[], key: (t: T) => string | null): { item: T; also: T[] }[] {
  const out: { item: T; also: T[] }[] = [];
  const seen = new Map<string, { item: T; also: T[] }>();
  for (const t of items) {
    const k = key(t);
    const had = k ? seen.get(k) : undefined;
    if (had) {
      had.also.push(t);
      continue;
    }
    const e = { item: t, also: [] as T[] };
    out.push(e);
    if (k) seen.set(k, e);
  }
  return out;
}

/** An album's key for `sameOnce`: title and first artist, compacted. */
export function albumKey(title: string, artist: string | null | undefined): string | null {
  if (!artist) return null;
  const first = artist.split(/,\s*|\s+&\s+/)[0];
  return `${compact(first)}\u001f${compact(title)}`;
}
