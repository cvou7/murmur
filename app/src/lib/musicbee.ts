// Bringing MusicBee's ratings, play counts, dates added and playlists into
// Murmur. The backend's `musicbee` module only reads MusicBee's
// files and works out a preview; nothing is saved until Import. Ratings,
// playlists and play counts belong to their own modules, so they're saved
// here through those modules' routes, and then recorded with the musicbee
// module so Undo removes exactly what this import added.

import { del, get, post } from "./api";
import type { PlaylistFolder, PlaylistSummary } from "./types";
import type { SongRating } from "./ratings.svelte";

export interface Preview {
  xml: string | null;
  playlists_dir: string | null;
  songs: number;
  matched: number;
  not_found: string[];
  not_found_count: number;
  ratings: { track_id: number; rating: number }[];
  counts: { track_id: number; plays: number; skips: number; last_played: string | null }[];
  dates: { track_id: number; date_added: string }[];
  playlists: { name: string; folder: string | null; track_ids: number[]; missing: number; file: string | null }[];
  auto_playlists: string[];
  problems: string[];
}

export interface Record {
  ratings: { track_id: number; rating: number }[];
  playlist_ids: number[];
  folder_ids: number[];
  counts: boolean;
  dates: { track_id: number; date_added: string; before?: string | null }[];
}

export interface Import {
  id: number;
  imported_at: string;
  undone_at: string | null;
  record: Record;
}

export interface Status {
  xml: string | null;
  playlists_dir: string | null;
  last: Import | null;
}

/** Which parts to bring in. */
export interface Parts {
  ratings: boolean;
  counts: boolean;
  dates: boolean;
  playlists: boolean;
}

/** What the import would do, given what Murmur already has. */
export interface Plan {
  /** Ratings for songs Murmur hasn't rated. */
  ratings: { track_id: number; rating: number }[];
  /** Songs rated in both, where Murmur's rating stays. */
  kept: number;
  /** Playlists to make (none named like one Murmur already has). */
  playlists: Preview["playlists"];
  /** Playlists left out because Murmur has one with that name. */
  sameName: string[];
}

export function plan(p: Preview, rated: Set<number>, existing: Set<string>): Plan {
  const ratings = p.ratings.filter((r) => !rated.has(r.track_id));
  const lower = new Set([...existing].map((n) => n.toLowerCase()));
  const playlists = p.playlists.filter((l) => l.track_ids.length > 0 && !lower.has(l.name.toLowerCase()));
  const sameName = p.playlists.filter((l) => lower.has(l.name.toLowerCase())).map((l) => l.name);
  return { ratings, kept: p.ratings.length - ratings.length, playlists, sameName };
}

/** MusicBee's stars, as a person says them: 9.0 → "4½★". */
export function stars(rating: number): string {
  const s = rating / 2;
  const whole = Math.floor(s);
  return `${whole || ""}${s - whole >= 0.5 ? "½" : ""}★`;
}

export const status = () => get<Status>("/api/musicbee");

export const preview = (xml: string | null, playlistsDir: string | null) =>
  post<Preview>("/api/musicbee/preview", { xml: xml || null, playlists_dir: playlistsDir || null });

export interface Modules {
  ratings: boolean;
  playlists: boolean;
  playback: boolean;
}

/** Saves the chosen parts, then records the import. Ratings first: the
 *  smallest step that can fail cleanly. */
export async function run(p: Preview, pl: Plan, parts: Parts, on: Modules): Promise<Import> {
  const rec: Record = { ratings: [], playlist_ids: [], folder_ids: [], counts: false, dates: [] };
  try {
    if (parts.ratings && on.ratings && pl.ratings.length) {
      await post<{ ratings: SongRating[] }>("/api/ratings/each", { ratings: pl.ratings });
      rec.ratings = pl.ratings;
    }
    if (parts.counts && on.playback && p.counts.length) {
      await post("/api/playback/plays/imported", { source: "musicbee", items: p.counts });
      rec.counts = true;
    }
    if (parts.playlists && on.playlists) {
      const folders = new Map<string, number>();
      for (const l of pl.playlists) {
        let folderId: number | null = null;
        if (l.folder) {
          if (!folders.has(l.folder)) {
            const f = await post<PlaylistFolder>("/api/playlists/folders", { name: l.folder });
            folders.set(l.folder, f.id);
            rec.folder_ids.push(f.id);
          }
          folderId = folders.get(l.folder) ?? null;
        }
        const made = await post<PlaylistSummary>("/api/playlists", { name: l.name });
        rec.playlist_ids.push(made.id);
        if (folderId != null) await post(`/api/playlists/${made.id}/folder`, { folder_id: folderId });
        await post(`/api/playlists/${made.id}/tracks`, { track_ids: l.track_ids });
      }
    }
    if (parts.dates) rec.dates = p.dates;
    return await post<Import>("/api/musicbee/imports", rec);
  } catch (e) {
    // Part of it was saved: take that back out, so nothing is half done.
    await takeBack(rec, on, new Map(rec.ratings.map((r) => [r.track_id, r.rating])));
    throw e;
  }
}

/** Removes what an import saved through the other modules. A rating changed
 *  since the import is the user's and stays. */
async function takeBack(rec: Record, on: Modules, current: Map<number, number | null>) {
  const errors: unknown[] = [];
  const attempt = async (f: () => Promise<unknown>) => {
    try {
      await f();
    } catch (e) {
      errors.push(e);
    }
  };
  if (on.ratings) {
    const ids = rec.ratings.filter((r) => current.get(r.track_id) === r.rating).map((r) => r.track_id);
    if (ids.length) await attempt(() => post("/api/ratings", { track_ids: ids, rating: null }));
  }
  if (on.playback && rec.counts) await attempt(() => post("/api/playback/plays/imported/remove", { source: "musicbee" }));
  if (on.playlists) {
    for (const id of rec.playlist_ids) await attempt(() => del(`/api/playlists/${id}`));
    for (const id of rec.folder_ids) await attempt(() => del(`/api/playlists/folders/${id}`));
  }
  if (errors.length) throw errors[0];
}

/** Undoes an import: the dates in the musicbee module, the rest here. */
export async function undo(imp: Import, on: Modules): Promise<void> {
  const current = new Map<number, number | null>();
  if (on.ratings) {
    const r = await get<{ ratings: SongRating[] }>("/api/ratings");
    for (const s of r.ratings) current.set(s.track_id, s.rating);
  }
  await takeBack(imp.record, on, current);
  await post(`/api/musicbee/imports/${imp.id}/undo`);
}
