/** Which rows of a fixed-height list are in view, plus a few extra each side. */
export function visibleRange(
  scrollTop: number,
  viewportHeight: number,
  rowHeight: number,
  count: number,
  overscan = 8,
): { start: number; end: number } {
  if (count === 0 || rowHeight <= 0) return { start: 0, end: 0 };
  const first = Math.floor(scrollTop / rowHeight);
  const visible = Math.ceil(viewportHeight / rowHeight) + 1;
  const start = Math.max(0, first - overscan);
  const end = Math.min(count, first + visible + overscan);
  return { start, end };
}

/** A song list narrower than this (in pixels) leaves out its Plays and
 *  Added columns, so titles, artists and albums keep room to be read. */
export const NARROW_LIST = 760;

/** Search songs narrower than this leave out the release year. */
export const TIGHT_RESULTS = 700;
