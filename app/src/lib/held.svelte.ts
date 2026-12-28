// The playlists that hold each of the songs a list shows (PRODUCT 5.1), asked
// again when the songs or the playlists change.

import type { Playlists } from "./playlists.svelte";
import type { PlaylistRef } from "./types";

/** Call while a component is set up. `ids`: the shown songs' library ids. */
export function heldBy(playlists: Playlists | null, ids: () => number[]) {
  let held = $state<Record<number, PlaylistRef[]>>({});
  let seq = 0;
  $effect(() => {
    if (!playlists) return;
    void playlists.version;
    const mine = ++seq;
    playlists.membership(ids()).then(
      (m) => mine === seq && (held = m),
      () => mine === seq && (held = {}),
    );
  });
  return (id: number | null | undefined): PlaylistRef[] => (id == null ? [] : (held[id] ?? []));
}
