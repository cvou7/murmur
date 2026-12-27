// One rule for a picture built from several covers, used for playlists and
// folders alike: four or more make a 2x2 grid; fewer than four show just the
// first cover (no half-filled grids); none keeps the placeholder.

import { playlistPictureUrl } from "./api";
import type { CoverTile, PlaylistSummary } from "./types";

/** The covers to draw: four for a grid, one alone, or none. */
export function coversToShow(covers: readonly CoverTile[]): CoverTile[] {
  if (covers.length >= 4) return covers.slice(0, 4);
  return covers.slice(0, 1);
}

/**
 * The picture a playlist adds to a folder's cover (or its own row): the
 * one the user chose, else its first song's cover.
 */
export function playlistTile(p: Pick<PlaylistSummary, "id" | "picture" | "covers">): CoverTile | undefined {
  if (p.picture != null) return { track_id: p.covers[0]?.track_id ?? 0, src: playlistPictureUrl(p.id, p.picture) };
  return p.covers[0];
}
