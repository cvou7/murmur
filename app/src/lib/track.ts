// What a library song's file situation means for the UI.

import { coverUrl } from "./api";
import type { Track } from "./types";

/**
 * The song's file is on disk. A song whose file was deleted or moved away
 * keeps its path (Library check shows where it was) but counts as not
 * downloaded: it streams from its link, uses its site's cover, and can be
 * downloaded again.
 */
export function hasFile(t: Pick<Track, "file_path" | "file_missing">): boolean {
  return t.file_path != null && !t.file_missing;
}

/**
 * A library song's picture, the same on every screen. The backend alone
 * decides it (the file's own art, else the site's saved art, else the art
 * found from its link), so no screen picks for itself and covers can't drift
 * apart. Screens pass the song's id to `Cover` or use this URL; never build a
 * library song's picture from its fields.
 */
export function trackArt(t: Pick<Track, "id">): string {
  return coverUrl(t.id);
}
