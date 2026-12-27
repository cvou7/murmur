// Look up metadata…: the backend's `metadata` module looks a
// song up at its own source and on MusicBrainz; the user picks the match
// that really is the song, ticks which details to take, and Apply writes
// them. Nothing changes until they pick, and every change can be undone.

import { getContext, setContext } from "svelte";
import { bumpCover, get, post } from "./api";
import type { Library } from "./library.svelte";
import type { Undo } from "./undo.svelte";
import type { Track } from "./types";

const KEY = Symbol("metadata");

export function provideMetadata(m: Metadata) {
  setContext(KEY, m);
}

/** Look up metadata, or null when the module is off: no menu item or panel then. */
export function useMetadata(): Metadata | null {
  return getContext<Metadata | undefined>(KEY) ?? null;
}

export type Field = "title" | "artist" | "album" | "kind" | "released" | "cover";
export const FIELD_LABEL: Record<Field, string> = {
  title: "Title",
  artist: "Artists",
  album: "Album",
  kind: "Release type",
  released: "Released",
  cover: "Cover",
};

export interface Row {
  field: Field;
  current: string | null;
  new: string;
  same: boolean;
  tick: boolean;
}

export type Same = "same" | "some" | "other" | "unknown";

export interface Fit {
  title: Same;
  artists: Same;
  length_diff: number | null;
  good: boolean;
}

export interface Candidate {
  id: string;
  source: string;
  source_label: string;
  title: string;
  artists: string[];
  album: string | null;
  kind: "album" | "ep" | "single" | null;
  kind_note: string | null;
  released: string | null;
  released_note: string | null;
  duration: number | null;
  cover_url: string | null;
  release_cover: boolean;
  link: string | null;
  release_id: string | null;
  release_site: string | null;
  track_number: string | null;
  country: string | null;
  status: string | null;
}

export interface Offered {
  candidate: Candidate;
  fit: Fit;
  rows: Row[];
}

export interface Current {
  title: string;
  artist: string | null;
  album: string | null;
  kind: string | null;
  released: string | null;
  duration: number | null;
  chosen_cover: string | null;
}

export interface Picked {
  state: "picked" | "none";
  source_label: string | null;
  title: string | null;
  album: string | null;
  kind: string | null;
  released: string | null;
  fields: Field[];
  picked_at: string;
  can_undo: boolean;
}

/** What happens to the song's file: written (a Murmur download), left alone
 * (a file the library scan found), none (no file). */
export type FileStatus = "written" | "left_alone" | "none";

export interface LookupResult {
  lookup_id: number;
  track_id: number;
  current: Current;
  picked: Picked | null;
  candidates: Offered[];
  problems: string[];
  file: FileStatus;
  /** Songs on this song's album in the library, itself included. */
  album_songs: number;
  /** Whether the sites were asked (opening the panel asks none). */
  asked: boolean;
  /** The matches are whole releases (an album search). */
  releases?: boolean;
}

/** What the user typed for a song ("" = leave as it is). */
export interface Typed {
  title: string;
  artist: string;
  album: string;
  kind: "album" | "ep" | "single" | "";
  released: string;
}

export interface PairRow {
  track_id: number;
  title: string;
  number: string | null;
  candidate: Candidate;
  rows: Row[];
}

export interface Unpaired {
  track_id: number | null;
  number: string | null;
  title: string;
  duration: number | null;
}

export interface AlbumPlan {
  plan_id: number;
  release: {
    title: string | null;
    kind: string | null;
    released: string | null;
    cover_url: string | null;
    source_label: string;
    link: string | null;
  };
  pairs: PairRow[];
  songs_left: Unpaired[];
  tracks_left: Unpaired[];
}

const KIND_WORD: Record<string, string> = { album: "Album", ep: "EP", single: "Single" };

/** "Single · 2024-05-16", "Album · Compilation · 2025". */
export function releaseLine(c: Pick<Candidate, "kind" | "kind_note" | "released">): string {
  return [c.kind ? KIND_WORD[c.kind] : null, c.kind_note, c.released].filter(Boolean).join(" · ");
}

/** A release's country as words: MusicBrainz uses "XW" for worldwide
 * (digital releases on every store) and "XE" for Europe. */
export function countryName(code: string | null): string | null {
  if (!code) return null;
  if (code === "XW") return "Worldwide";
  if (code === "XE") return "Europe";
  try {
    return new Intl.DisplayNames(["en"], { type: "region" }).of(code) ?? code;
  } catch {
    return code;
  }
}

/** Matches worth showing first (the song's own source, and ones sharing an
 * artist), and the rest: same title by other artists, kept behind a line
 * for reuploads whose uploader isn't the artist. */
export function splitMatches(all: Offered[]): { main: Offered[]; others: Offered[] } {
  const main: Offered[] = [];
  const others: Offered[] = [];
  for (const o of all) (o.candidate.source === "own" || o.fit.artists !== "other" ? main : others).push(o);
  return { main, others };
}

/** A value as the before → after table shows it. */
export function shown(field: Field, v: string | null): string {
  if (v == null || v === "") return "—";
  if (field === "kind") return KIND_WORD[v] ?? v;
  return v;
}

/** "same length", "+12 s", "−3 s". */
export function lengthMark(diff: number | null): string | null {
  if (diff == null) return null;
  if (Math.abs(diff) <= 3) return "same length";
  return `${diff > 0 ? "+" : "−"}${Math.abs(diff)} s`;
}

/** The plain fit marks for a candidate, in order. */
export function fitMarks(f: Fit): { text: string; ok: boolean }[] {
  const out: { text: string; ok: boolean }[] = [];
  if (f.title !== "unknown") out.push({ text: f.title === "same" ? "same title" : "title differs", ok: f.title === "same" });
  if (f.artists !== "unknown")
    out.push({
      text: f.artists === "same" ? "same artists" : f.artists === "some" ? "an artist in common" : "other artists",
      ok: f.artists !== "other",
    });
  const len = lengthMark(f.length_diff);
  if (len) out.push({ text: len, ok: len === "same length" });
  return out;
}

/** The fields ticked to begin with. */
export function initialTicks(rows: Row[]): Set<Field> {
  return new Set(rows.filter((r) => r.tick && !r.same).map((r) => r.field));
}

export class Metadata {
  /** The songs the panel is open for, in order; null while it's closed. */
  asking = $state<{ ids: number[]; album: boolean; typing: boolean } | null>(null);

  constructor(
    private library: Library,
    private undo: Undo,
  ) {}

  /** Opens the panel for these songs (one at a time); `album` starts at the album step,
   * `typing` at "Type it in" (from Edit tags, for a song with no file). */
  open(ids: number[], album = false, typing = false) {
    if (ids.length) this.asking = { ids: ids.slice(0, 300), album, typing };
  }

  close() {
    this.asking = null;
  }

  /** `search`: the user's own words for the catalogs. Without it no site
   * is asked: the panel opens on the song, and Search asks. */
  lookUp(trackId: number, search?: { title: string; artist: string; album?: string }): Promise<LookupResult> {
    const q = new URLSearchParams();
    if (!search) q.set("ask", "false");
    if (search?.album?.trim()) q.set("album", search.album.trim());
    else if (search?.title.trim()) q.set("title", search.title.trim());
    if (search?.artist.trim()) q.set("artist", search.artist.trim());
    const qs = q.toString();
    return get<LookupResult>(`/api/metadata/${trackId}/lookup${qs ? `?${qs}` : ""}`);
  }

  /** Details the user typed; Undo on the toast and Ctrl+Z. */
  async typed(trackId: number, values: Typed, title: string) {
    const body: Record<string, string> = {};
    for (const [k, v] of Object.entries(values)) if (v.trim()) body[k] = v.trim();
    const r = await post<{ track: Track | null; file: FileStatus; note: string | null }>(`/api/metadata/${trackId}/typed`, body);
    this.changed([trackId], false);
    this.undo.push(`Updated details of ${title}`, async () => {
      await post(`/api/metadata/${trackId}/undo`);
      this.changed([trackId], true);
    });
    return r;
  }

  private changed(ids: number[], cover: boolean) {
    if (cover) ids.forEach(bumpCover);
    this.library.changed();
  }

  /** Takes the ticked fields of one candidate; Undo on the toast and Ctrl+Z. */
  async apply(trackId: number, lookupId: number, candidate: Candidate, fields: Field[], title: string) {
    const r = await post<{ track: Track | null; file: FileStatus; note: string | null }>(`/api/metadata/${trackId}/apply`, {
      lookup_id: lookupId,
      candidate: candidate.id,
      fields,
    });
    this.changed([trackId], fields.includes("cover"));
    this.undo.push(`Updated details of ${title}`, async () => {
      await post(`/api/metadata/${trackId}/undo`);
      this.changed([trackId], true);
    });
    if (r.note) this.library.say(r.note);
    return r;
  }

  none(trackId: number) {
    return post(`/api/metadata/${trackId}/none`);
  }

  async undoPick(trackId: number) {
    await post(`/api/metadata/${trackId}/undo`);
    this.changed([trackId], true);
  }

  /** Pairs a release with an album's songs: these, or (left out) the
   * looked-up song's album in the library. */
  plan(lookupId: number, candidate: Candidate, trackIds?: number[]): Promise<AlbumPlan> {
    return post<AlbumPlan>("/api/metadata/album/plan", {
      lookup_id: lookupId,
      candidate: candidate.id,
      ...(trackIds ? { track_ids: trackIds } : {}),
    });
  }

  async applyAlbum(plan: AlbumPlan, songs: { track_id: number; fields: Field[] }[], name: string) {
    const r = await post<{ applied: number; batch: string; note: string | null }>("/api/metadata/album/apply", {
      plan_id: plan.plan_id,
      songs,
    });
    const ids = songs.map((s) => s.track_id);
    this.changed(ids, songs.some((s) => s.fields.includes("cover")));
    this.undo.push(`Updated ${r.applied} ${r.applied === 1 ? "song" : "songs"} of ${name}`, async () => {
      await post(`/api/metadata/batch/${encodeURIComponent(r.batch)}/undo`);
      this.changed(ids, true);
    });
    if (r.note) this.library.say(r.note);
    return r;
  }
}
