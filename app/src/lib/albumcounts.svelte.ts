// How many songs an album has, for the places that list albums. Only a site's
// track list says, so it's known once that album has been opened, never looked
// up for a list's sake. The search module keeps the counts; keyed here by your
// songs on the album.

import { SvelteMap } from "svelte/reactivity";
import { get } from "./api";

const totals = new SvelteMap<number, number>();

/** A site's track list was read: these songs of yours are on an album of `total`. */
export function noteTotal(ids: number[], total: number) {
  for (const id of ids) totals.set(id, total);
}

/** Reads the counts of the albums opened before, this run or an earlier one.
 * With the search module off there are none. */
export async function loadTotals() {
  const found = await get<Record<string, number>>("/api/search/release/counts").catch(() => null);
  for (const [id, total] of Object.entries(found ?? {})) {
    if (typeof total === "number") totals.set(Number(id), total);
  }
}

/** "Of" counts ("10 of 17 songs") on an artist's album view. Off while the
 * user sees whether dimmed songs say enough; true brings them back. */
export const SHOW_OF_COUNTS: boolean = false;

/** "10 of 17 songs" when the full count is known, else "10 in your library".
 * Without `of`, a partly owned album stays "10 in your library". */
export function countLine(ids: number[], of = true): string {
  const have = ids.length;
  const n = (x: number) => x.toLocaleString();
  const known = ids.map((id) => totals.get(id)).filter((t) => t != null);
  const total = known.length ? Math.max(...known) : undefined;
  if (total == null) return `${n(have)} in your library`;
  if (total > have) return of ? `${n(have)} of ${n(total)} songs` : `${n(have)} in your library`;
  return `${n(have)} ${have === 1 ? "song" : "songs"}`;
}
