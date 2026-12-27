// The songs Stats plays as its pages are scrolled to (`/api/playback/solo`):
// each takes the current song's place in the ordinary player, and nothing
// follows it until the view is left. Requests go one at a time across every
// view, so they can't arrive out of order.

import { post } from "./api";
import type { ItemSpec } from "./types";

let tail: Promise<unknown> = Promise.resolve();

function inTurn<T>(run: () => Promise<T>): Promise<T> {
  const out = tail.then(run);
  tail = out.catch(() => {});
  return out;
}

/** Plays `item` from the start; answers with its place in the queue. */
export const playSolo = (item: ItemSpec) => inTurn(async () => (await post<{ uid: number }>("/api/playback/solo", { item })).uid);

/** Lets the queue carry on after the current song. */
export const releaseSolo = () => inTurn(() => post<void>("/api/playback/solo/release").catch(() => {}));

/** Gets waveforms going for songs the view will play. */
export const prepare = (items: ItemSpec[]) => inTurn(() => post<void>("/api/playback/prepare", { items }).catch(() => {}));
