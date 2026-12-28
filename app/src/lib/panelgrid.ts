// Where the window's panels sit, as places in one CSS grid: a
// track per column with a gap between each two for its handle, and rows cut
// wherever a panel in any column ends. Placing them this way keeps every panel
// the same element wherever it moves, so nothing in it starts over.

/** A panel's place: grid lines, and whether another panel is right above it. */
export interface Spot {
  column: number;
  rows: string;
  under: boolean;
}

/** The line between two panels in a column. */
export interface Split {
  above: string;
  below: string;
  column: number;
  row: number;
}

export interface Grid {
  columns: string;
  rows: string;
  at: Record<string, Spot>;
  splits: Split[];
}

/** Shares are kept as whole thousandths, so equal cuts in two columns meet. */
const WHOLE = 1000;

/**
 * Lays out columns of panels. `width` gives a column's track size, `share` a
 * panel's part of its column's height next to the others in it.
 */
export function grid(columns: readonly (readonly string[])[], width: (column: readonly string[]) => string, share: (id: string) => number): Grid {
  const cuts = columns.map((c) => {
    const all = c.reduce((sum, p) => sum + share(p), 0);
    let sum = 0;
    return [0, ...c.map((p) => Math.round(((sum += share(p)) / all) * WHOLE))];
  });
  const lines = [...new Set([0, WHOLE, ...cuts.flat()])].sort((a, b) => a - b);
  const at: Record<string, Spot> = {};
  const splits: Split[] = [];
  columns.forEach((c, i) => {
    const column = i * 2 + 1;
    c.forEach((p, j) => {
      const row = lines.indexOf(cuts[i][j]) + 1;
      at[p] = { column, rows: `${row} / ${lines.indexOf(cuts[i][j + 1]) + 1}`, under: j > 0 };
      if (j) splits.push({ above: c[j - 1], below: p, column, row });
    });
  });
  return {
    columns: columns.map(width).join(" var(--panel-gap) "),
    rows: lines.slice(1).map((line, i) => `minmax(0, ${line - lines[i]}fr)`).join(" "),
    at,
    splits,
  };
}

/** The columns that fit in a window: those made only of Now Playing's parts
 *  give way in a narrow one, the farthest from the page first. */
export function fitting(columns: string[][], room: number, least: (column: readonly string[]) => number, isPage: (column: readonly string[]) => boolean): string[][] {
  let out = columns;
  for (;;) {
    const page = out.findIndex(isPage);
    const extra = out.filter((c) => !isPage(c) && c.every((p) => p.startsWith("card.")));
    if (!extra.length || out.reduce((sum, c) => sum + least(c), 0) <= room) return out;
    const far = extra.reduce((a, b) => (Math.abs(out.indexOf(b) - page) > Math.abs(out.indexOf(a) - page) ? b : a));
    out = out.filter((c) => c !== far);
  }
}
