// The order a playlist's page shows, for playing it without the page open
// (the panel, the command palette): its remembered sort, with what that sort
// needs read first.

import { sortBy, sourceName, type Sort } from "./find";
import { albumPlaces } from "./librarylists";
import { libraryLists } from "./librarylists.svelte";
import { trackYears } from "./trackyears.svelte";
import { hasFile } from "./track";
import type { Track } from "./types";

export interface OrderParts {
  player: { plays: Record<number, number> } | null;
  ratings: { rating(id: number): number | null | undefined } | null;
  artists: { credits: Record<number, string[]> } | null;
  library: { version: number };
}

/**
 * `items` sorted as the page would show them. `track` gets an item's song and
 * `added` when it joined the list. With no sort, the list's own order.
 */
export async function shownOrder<T>(
  items: readonly T[],
  sort: Sort | null,
  parts: OrderParts,
  track: (item: T) => Track,
  added: (item: T) => string,
): Promise<T[]> {
  const { player, ratings, artists, library } = parts;
  if (sort?.key === "year") await trackYears.ready(library.version);
  if (sort?.key === "artist" && artists) await libraryLists.load();
  const listed = sort?.key === "artist" && artists ? albumPlaces(libraryLists.data?.albums ?? []) : null;
  return sortBy(items, sort, (item) => {
    const t = track(item);
    const first = artists?.credits[t.id]?.[0];
    return {
      ...t,
      added: added(item),
      plays: player?.plays[t.id] ?? 0,
      rating: ratings?.rating(t.id),
      released: trackYears.of(t.id),
      source: sourceName(t.source),
      downloaded: hasFile(t),
      place: listed ? (listed.get(t.id) ?? (first ? { artist: first, album: t.title, group: 0, at: 0 } : null)) : null,
    };
  });
}
