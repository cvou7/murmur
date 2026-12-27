// Which columns a song list shows. Songs, a playlist and a
// folder each have their own set, remembered per kind of list. Title (with
// the artist under it in a playlist or folder) is always there.

import type { SortKey } from "./find";

export type ListKind = "songs" | "playlist" | "folder";
export type ColumnId = "artist" | "album" | "added" | "plays" | "rating" | "length" | "status" | "source" | "year";

export const COLUMN_LABELS: Record<ColumnId, string> = {
  artist: "Artist",
  album: "Album",
  added: "Date added",
  plays: "Plays",
  rating: "Rating",
  length: "Length",
  status: "Status",
  source: "Source",
  year: "Released",
};

/** The sort a click on each column's heading starts . */
export const COLUMN_SORT: Partial<Record<ColumnId, SortKey>> = {
  artist: "artist",
  album: "album",
  year: "year",
  added: "added",
  plays: "plays",
  rating: "rating",
  length: "length",
  status: "downloaded",
  source: "source",
};

/** What each list can show, in the order the columns sit. */
const OFFERED: Record<ListKind, readonly ColumnId[]> = {
  songs: ["artist", "album", "year", "plays", "rating", "status", "source", "added", "length"],
  playlist: ["album", "year", "added", "plays", "rating", "length", "status", "source"],
  folder: ["album", "year", "plays", "rating", "length", "status", "source"],
};

/** Turned off until the user turns them on: Songs never showed lengths. */
export const DEFAULT_HIDDEN: Record<ListKind, readonly ColumnId[]> = {
  songs: ["length"],
  playlist: [],
  folder: [],
};

/** Every column a list can have, in the order the user arranged them: the
 *  saved order first (ignoring any that no longer exist), then the rest in
 *  their usual places. */
export function arranged(kind: ListKind, saved: readonly ColumnId[] | undefined): ColumnId[] {
  const own = (saved ?? []).filter((c) => OFFERED[kind].includes(c));
  return [...own, ...OFFERED[kind].filter((c) => !own.includes(c))];
}

/** The columns to offer: Plays and Rating only with their modules on. */
export function columnChoices(
  kind: ListKind,
  have: { plays: boolean; ratings: boolean },
  saved?: readonly ColumnId[],
): ColumnId[] {
  return arranged(kind, saved).filter((c) => (c !== "plays" || have.plays) && (c !== "rating" || have.ratings));
}

/** Whether a column is drawn: offered, turned on, and (for the ones that
 * give way in a narrow list) with room. */
export function showing(
  id: ColumnId,
  kind: ListKind,
  hidden: readonly ColumnId[],
  have: { plays: boolean; ratings: boolean },
  narrow: boolean,
): boolean {
  if (!columnChoices(kind, have).includes(id) || hidden.includes(id)) return false;
  return !(narrow && (id === "plays" || id === "added"));
}

/** The narrowest and widest a column can be dragged to, in pixels. */
export const MIN_COLUMN = 36;
export const MAX_COLUMN = 640;

/** The room a column needs for its heading and the sort arrow. Only the
 *  column the list is sorted by claims it (not every column
 *  all the time); the others can be dragged narrow and cut their heading short. */
const SORTED_MIN: Partial<Record<ColumnId, number>> = {
  artist: 88,
  album: 88,
  year: 92,
  added: 84,
  plays: 72,
  rating: 80,
  length: 76,
  status: 72,
  source: 80,
};

export function columnMin(id: ColumnId): number {
  return SORTED_MIN[id] ?? MIN_COLUMN;
}

/** The column a sort belongs to, if it's one of the columns. */
export function sortedColumn(sort: { key: string } | null): ColumnId | null {
  if (!sort) return null;
  const hit = (Object.entries(COLUMN_SORT) as [ColumnId, string][]).find(([, k]) => k === sort.key);
  return hit ? hit[0] : null;
}

/** `active` is the column the list is sorted by: it keeps room for its arrow. */
export function clampColumn(px: number, active?: ColumnId | null): number {
  const least = active ? columnMin(active) : MIN_COLUMN;
  return Math.round(Math.min(MAX_COLUMN, Math.max(least, px)));
}

/** The grid of a list: the fixed lead columns, then each shown column's width
 *  in order. A width the user dragged (`sizes`, pixels) wins over the default;
 *  the title column takes what's left. */
export function gridColumns(
  lead: string,
  widths: Partial<Record<ColumnId, string>>,
  order: readonly ColumnId[],
  shown: (id: ColumnId) => boolean,
  tail: string,
  sizes: Partial<Record<ColumnId, number>> = {},
  active: ColumnId | null = null,
): string {
  // The sorted column grows to fit its arrow, shifting the rest.
  const width = (c: ColumnId) => {
    const need = c === active ? columnMin(c) : 0;
    const size = sizes[c];
    if (size) return `${Math.max(size, need)}px`;
    const w = widths[c] ?? "";
    if (!need || !w) return w;
    return w.startsWith("minmax(0,") ? w.replace("minmax(0,", `minmax(${need}px,`) : `max(${w}, ${need}px)`;
  };
  return [lead, ...order.filter(shown).map(width), tail].filter(Boolean).join(" ");
}

// What fits. Title, Artist and Album are only readable with some room, and
// the fixed columns beside them took all of it in a window with both side
// panels open (at the default size Album was 0 pixels wide). Sizes mirror
// the list grids and tokens.css.
const ROW_GAP = 12;
/** Screen padding, row padding and the scrollbar. */
const AROUND = 82;
/** Number, cover, the least Title gets and the menu button. */
const LEAD = [32, 36, 160, 32];
/** The least a text column is worth showing at, or a fixed column's width. */
const ROOM: Record<ColumnId, number> = {
  artist: 100,
  album: 100,
  year: 96,
  added: 96,
  plays: 48,
  rating: 56,
  length: 64,
  status: 64,
  source: 48,
};
/** Which columns give way first. Rating stays: rows are rated in place. */
const GIVE_WAY: readonly ColumnId[] = ["added", "plays", "year", "source", "length", "status", "album"];

export interface Fit {
  /** Columns that are turned on but have no room right now. */
  dropped: ReadonlySet<ColumnId>;
  /** Songs only: the artist goes under the title, as in a playlist, so it's
   * still there without a column of its own. */
  artistUnder: boolean;
}

/** `on` is what would show in a wide window. Nothing is dropped until the
 * list's width is known. The sorted column gives way last. */
export function fitColumns(
  width: number,
  on: readonly ColumnId[],
  sizes: Partial<Record<ColumnId, number>> = {},
  active: ColumnId | null = null,
): Fit {
  const dropped = new Set<ColumnId>();
  let artistUnder = false;
  if (width <= 0) return { dropped, artistUnder };
  const fits = () => {
    const cells = on.filter((c) => !dropped.has(c) && !(c === "artist" && artistUnder));
    const need = cells.reduce((sum, c) => sum + (sizes[c] ?? ROOM[c]), 0) + LEAD.reduce((a, b) => a + b);
    return need + ROW_GAP * (cells.length + LEAD.length - 1) <= width - AROUND;
  };
  if (!fits() && on.includes("artist")) artistUnder = true;
  const order = [...GIVE_WAY.filter((c) => c !== active), ...GIVE_WAY.filter((c) => c === active)];
  for (const c of order) {
    if (fits()) break;
    if (on.includes(c)) dropped.add(c);
  }
  return { dropped, artistUnder };
}
