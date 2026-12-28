// Searching and sorting inside a list the UI already has:
// playlists, folders and Songs. The backend's order is the list's own
// ("custom") order; sorting never changes it.

/** Lowercase, no accents, apostrophes dropped, other punctuation as spaces. */
export function normalize(s: string): string {
  return s
    .normalize("NFKD")
    .replace(/\p{M}/gu, "")
    .toLowerCase()
    .replace(/['’‘`´]/g, "")
    .replace(/[^\p{L}\p{N}]+/gu, " ")
    .trim();
}

/** Edit distance, stopping early once it passes `max`. */
function within(a: string, b: string, max: number): boolean {
  if (Math.abs(a.length - b.length) > max) return false;
  let prev = Array.from({ length: b.length + 1 }, (_, i) => i);
  for (let i = 1; i <= a.length; i++) {
    const cur = [i];
    let best = i;
    for (let j = 1; j <= b.length; j++) {
      const v = Math.min(prev[j] + 1, cur[j - 1] + 1, prev[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1));
      cur.push(v);
      best = Math.min(best, v);
    }
    if (best > max) return false;
    prev = cur;
  }
  return prev[b.length] <= max;
}

/** A query made ready once, to test many songs against. */
export interface Query {
  words: string[];
}

export function query(text: string): Query | null {
  const words = normalize(text).split(" ").filter(Boolean);
  return words.length ? { words } : null;
}

/**
 * Whether every word of the query is somewhere in the fields: inside a word
 * ("love" finds "lovers"), across punctuation ("acdc" finds "AC/DC"), or,
 * for words of four letters or more, as the start of a word with one typo.
 */
export function matches(q: Query, fields: readonly (string | null | undefined)[]): boolean {
  const text = normalize(fields.filter(Boolean).join(" "));
  const compact = text.replace(/ /g, "");
  const words = text.split(" ");
  return q.words.every(
    (w) =>
      compact.includes(w) ||
      (w.length >= 4 && words.some((x) => within(w, x.slice(0, w.length), 1) || within(w, x, 1))),
  );
}

// ----- Sorting ------------------------------------------------------------

export type SortKey =
  | "own"
  | "title"
  | "artist"
  | "album"
  | "year"
  | "added"
  | "length"
  | "plays"
  | "rating"
  | "source"
  | "format"
  | "downloaded";

/** The sorts a list can offer, in the order the Sort menu shows them. */
export const SORT_LABELS: Record<SortKey, string> = {
  // The list's own order, run backwards (each list names it in its own words).
  own: "Custom order",
  title: "Title",
  artist: "Artist",
  album: "Album",
  year: "Released",
  added: "Date added",
  length: "Length",
  plays: "Plays",
  rating: "Rating",
  source: "Source",
  format: "File type",
  downloaded: "Downloaded first",
};

/** How a song's source reads in the "Source" sort. */
export function sourceName(source: string): string {
  return source === "youtube" ? "YouTube" : source === "soundcloud" ? "SoundCloud" : "Local";
}

/** The sorts to offer: the ones that need a module only with it on. */
export function sortKeys(have: { plays: boolean; ratings: boolean }): SortKey[] {
  return (Object.keys(SORT_LABELS) as SortKey[]).filter(
    (k) => k !== "own" && (k !== "plays" || have.plays) && (k !== "rating" || have.ratings),
  );
}
export interface Sort {
  key: SortKey;
  desc: boolean;
}

/** Sorts that start with the most or newest at the top (27). */
const HIGH_FIRST: readonly SortKey[] = ["plays", "rating", "added", "year", "downloaded"];

/** A sort by `key`, going the way people expect first: newest, most or
 * downloaded first, A to Z for names. */
export function startSort(key: SortKey): Sort {
  return { key, desc: HIGH_FIRST.includes(key) };
}

/**
 * A click on a column heading: sort by it, or flip it when it already is. The
 * # heading is the list's own order: the first click goes back to it, the
 * next runs it backwards, the next forwards again.
 */
export function headerSort(current: Sort | null, key: SortKey): Sort | null {
  if (key === "own") return current?.key === "own" || current == null ? flipSort(current) : null;
  return current?.key === key ? { key, desc: !current.desc } : startSort(key);
}

/** The same sort the other way round (the list's own order too: no sort at all is its forward order). */
export function flipSort(current: Sort | null): Sort | null {
  if (current == null) return { key: "own", desc: true };
  if (current.key === "own") return current.desc ? null : { key: "own", desc: true };
  return { ...current, desc: !current.desc };
}

/** Whether the sort runs the opposite way to how it started. */
export function isReversed(s: Sort): boolean {
  return s.desc !== HIGH_FIRST.includes(s.key);
}

/** What a song is sorted by. */
export interface Sortable {
  title: string;
  artist: string | null;
  album: string | null;
  duration: number | null;
  added: string;
  /** Release date as known: "2024", "2024-05" or "2024-05-16"; unknown goes last. */
  released?: string | null;
  /** Plays from the play log; songs never played are 0. */
  plays?: number | null;
  /** Unrated songs go last either way. */
  rating?: number | null;
  /** "Local", "YouTube" or "SoundCloud". */
  source?: string | null;
  /** The file type ("opus", "mp3"…); songs with no file go last. */
  format?: string | null;
  /** Whether the song has a file. */
  downloaded?: boolean;
  /** Where the artist sort puts it, when the library's albums are known. */
  place?: Place | null;
}

/** A song's place under its artist: its album's main artist, the album, and
 * where on it. */
export interface Place {
  artist: string;
  album: string;
  /** Tells apart two albums of one name. */
  group: number;
  at: number;
}

const NUMERIC: readonly SortKey[] = ["length", "year", "added", "plays", "rating", "downloaded"];

/** A release date as a number that sorts: a year alone counts from January 1st. */
export function releasedNumber(s: string | null | undefined): number | null {
  const m = /^(\d{4})(?:-(\d{2})(?:-(\d{2}))?)?$/.exec((s ?? "").trim());
  if (!m) return null;
  return Number(m[1]) * 10000 + Number(m[2] ?? 1) * 100 + Number(m[3] ?? 1);
}

const collator = new Intl.Collator(undefined, { sensitivity: "base", numeric: true });

/**
 * The items in sorted order (a new array; ties keep the list's own order).
 * Empty names and unknown lengths go last either way.
 */
export function sortBy<T>(items: readonly T[], sort: Sort | null, get: (t: T) => Sortable): T[] {
  if (!sort) return items.slice();
  if (sort.key === "own") return sort.desc ? items.slice().reverse() : items.slice();
  const dir = sort.desc ? -1 : 1;
  const keyed = items.map((t, i) => {
    const s = get(t);
    // Without the albums: the artist line, then the album.
    const place = s.place ?? { artist: s.artist ?? "", album: s.album?.trim() || s.title, group: 0, at: 0 };
    return { t, i, s, place };
  });
  const text = (s: Sortable): string | null => {
    const v =
      sort.key === "title"
        ? s.title
        : sort.key === "album"
            ? s.album
            : sort.key === "source"
              ? s.source
              : s.format;
    return v?.trim() ? v.trim() : null;
  };
  keyed.sort((a, b) => {
    let c = 0;
    if (sort.key === "artist") {
      const va = a.place.artist.trim();
      const vb = b.place.artist.trim();
      if (!va || !vb) c = va === vb ? 0 : va ? -1 : 1;
      else c = collator.compare(va, vb) * dir;
      // An album stays together, in track order, whichever way the artists run.
      c ||=
        collator.compare(a.place.album, b.place.album) ||
        a.place.group - b.place.group ||
        a.place.at - b.place.at ||
        collator.compare(a.s.title, b.s.title);
      return c || a.i - b.i;
    }
    const num = (s: Sortable): number | null | undefined =>
      sort.key === "length"
        ? s.duration
        : sort.key === "added"
          ? Date.parse(s.added)
          : sort.key === "year"
            ? releasedNumber(s.released)
          : sort.key === "plays"
            ? (s.plays ?? 0)
            : sort.key === "downloaded"
              ? (s.downloaded ? 1 : 0)
              : s.rating;
    if (NUMERIC.includes(sort.key)) {
      const va = num(a.s);
      const vb = num(b.s);
      const na = va == null || Number.isNaN(va);
      const nb = vb == null || Number.isNaN(vb);
      if (na || nb) c = na === nb ? 0 : na ? 1 : -1;
      else c = (va! - vb!) * dir;
    } else {
      const va = text(a.s);
      const vb = text(b.s);
      if (va == null || vb == null) c = va === vb ? 0 : va == null ? 1 : -1;
      else c = collator.compare(va, vb) * dir;
      // Same album: by title, so it reads in a sensible order.
      if (c === 0 && sort.key !== "title" && va != null) c = collator.compare(a.s.title, b.s.title);
    }
    return c || a.i - b.i;
  });
  return keyed.map((k) => k.t);
}
