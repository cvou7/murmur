// Which of a song row's extra columns fit. With both side panels open the
// fixed columns took the title's room, so the less telling ones make way, as
// in the Songs list. Sizes are in pixels and mirror TrackList and tokens.css.

export interface RowExtras {
  plays: boolean;
  rating: boolean;
  site: boolean;
  /** A possible-match question needs the wide status column. */
  question: boolean;
  /** The site mark outlasts the plays and rating columns (History). */
  keepSite?: boolean;
}

export interface RowFit {
  plays: boolean;
  rating: boolean;
  site: boolean;
  /** The status column closes up to its icons. */
  tight: boolean;
  /** The song's length; the last thing to go, so the title can be read. */
  length: boolean;
}

const GAP = 12;
const PADDING = 24;
/** Cover or number, the least a title gets and the two buttons. */
const ALWAYS = [36, 150, 64];
const ROOM = { plays: 80, rating: 56, site: 48, length: 48 };
const STATUS = { wide: 128, icons: 64 };

/** Nothing gives way until the list's width is known (0). */
export function fitRow(width: number, on: RowExtras): RowFit {
  const fit = { plays: on.plays, rating: on.rating, site: on.site, tight: false, length: true };
  if (width <= 0) return fit;
  const fits = () => {
    const status = fit.tight && !on.question ? STATUS.icons : STATUS.wide;
    const cells = [...ALWAYS, status, ...(["plays", "rating", "site", "length"] as const).filter((c) => fit[c]).map((c) => ROOM[c])];
    return cells.reduce((a, b) => a + b) + GAP * (cells.length - 1) + PADDING <= width;
  };
  if (fits()) return fit;
  fit.tight = true;
  const order = on.keepSite
    ? (["rating", "plays", "site", "length"] as const)
    : (["site", "plays", "rating", "length"] as const);
  for (const c of order) {
    if (fits()) break;
    fit[c] = false;
  }
  return fit;
}
