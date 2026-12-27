// Edit tags…: the backend's `tag_editor` module changes the tags
// inside a song's own file when the user saves. A copy of the file is kept
// first, and Undo puts the exact file back. Songs with no file aren't edited
// here: they can be downloaded first, or have details typed in Murmur only
// (Look up metadata, "Type it in").

import { get, post } from "./api";
import type { Library } from "./library.svelte";
import type { Undo } from "./undo.svelte";

export type TagField =
  | "title"
  | "artist"
  | "album"
  | "album_artist"
  | "track"
  | "track_total"
  | "disc"
  | "disc_total"
  | "date"
  | "genre";

export const TAG_LABEL: Record<TagField, string> = {
  title: "Title",
  artist: "Artists",
  album: "Album",
  album_artist: "Album artist",
  track: "Track",
  track_total: "Tracks in all",
  disc: "Disc",
  disc_total: "Discs in all",
  date: "Released",
  genre: "Genres",
};

export const TAG_FIELDS = Object.keys(TAG_LABEL) as TagField[];
/** What several songs can share: a title and a track number are one song's own. */
export const SHARED_FIELDS = TAG_FIELDS.filter((f) => f !== "title" && f !== "track");

/** Most songs edited together, as the backend has it. */
export const MAX_TAG_SONGS = 50;

export interface TagSong {
  track_id: number;
  /** The song as Murmur shows it. */
  title: string;
  artist: string | null;
  album: string | null;
  released: string | null;
  source: string;
  url: string | null;
  path: string | null;
  /** file: can be edited · missing: its file is gone · streaming: it has none · unreadable. */
  state: "file" | "missing" | "streaming" | "unreadable";
  /** The tags its file has; several artists or genres as "A; B". */
  tags: Partial<Record<TagField, string>> | null;
  problem: string | null;
  last_edit: { batch: string; edited_at: string; can_undo: boolean } | null;
}

export type TagForm = Record<TagField, string>;
export type TagChanges = Partial<Record<TagField, string | null>>;

const split = (v: string, by: string) =>
  v
    .split(by)
    .map((s) => s.trim())
    .filter(Boolean);

/** The artists Murmur shows ("A, B") as the box has them ("A; B"). Names the
 * file has are kept whole, so "Tyler, the Creator" stays one artist. */
export function artistsForBox(shown: string | null, file: string | undefined): string {
  if (!shown) return file ?? "";
  const known = split(file ?? "", ";").sort((a, b) => b.length - a.length);
  const out: string[] = [];
  let rest = shown.trim();
  while (rest) {
    const name = known.find((k) => rest === k || rest.startsWith(`${k}, `));
    const part = name ?? rest.split(", ", 1)[0];
    out.push(part.trim());
    rest = rest.slice(part.length).replace(/^,\s*/, "");
  }
  return out.filter(Boolean).join("; ");
}

/** What the boxes start with: the song as Murmur shows it, and the file's
 * own tags for the rest. */
export function formOf(s: TagSong): TagForm {
  const t = s.tags ?? {};
  const form = Object.fromEntries(TAG_FIELDS.map((f) => [f, t[f] ?? ""])) as TagForm;
  form.title = s.title || form.title;
  form.artist = artistsForBox(s.artist, t.artist);
  form.album = s.album || form.album;
  form.date = s.released || form.date;
  return form;
}

/** The form for several songs: a value they all have, or empty and `mixed`. */
export function sharedForm(songs: TagSong[]): { form: TagForm; mixed: Set<TagField> } {
  const forms = songs.map(formOf);
  const form = Object.fromEntries(TAG_FIELDS.map((f) => [f, ""])) as TagForm;
  const mixed = new Set<TagField>();
  for (const f of SHARED_FIELDS) {
    if (forms.every((x) => x[f] === forms[0]?.[f])) form[f] = forms[0]?.[f] ?? "";
    else mixed.add(f);
  }
  return { form, mixed };
}

/** What Save would write for one song: every box that differs from the file.
 * For several: only the boxes that were changed. */
export function changesOf(songs: TagSong[], start: TagForm, form: TagForm): TagChanges {
  const out: TagChanges = {};
  const one = songs.length === 1 ? songs[0] : null;
  for (const f of one ? TAG_FIELDS : SHARED_FIELDS) {
    const now = form[f].trim();
    const was = one ? (one.tags?.[f] ?? "") : start[f];
    if (now !== was || now !== start[f]) out[f] = now || null;
  }
  return out;
}

/** Songs a site gave their details open locked: those are meant to match
 * the site, so changing them takes one more click. */
export function isLocked(s: TagSong, needsReview: boolean): boolean {
  return s.state === "file" && s.source !== "local" && !needsReview;
}

export interface SaveResult {
  batch: string;
  saved: number[];
  failed: { track_id: number; error: string }[];
}

const count = (n: number) => `${n} ${n === 1 ? "song" : "songs"}`;

export class TagEditor {
  /** The songs the editor is open for; null while it's closed. */
  asking = $state<number[] | null>(null);
  /** Told which songs' artists the user just wrote themselves. */
  onArtists: ((ids: number[]) => void) | null = null;

  constructor(
    private library: Library,
    private undo: Undo,
  ) {}

  open(ids: number[]) {
    if (ids.length) this.asking = ids.slice(0, MAX_TAG_SONGS);
  }

  close() {
    this.asking = null;
  }

  async load(ids: number[]): Promise<TagSong[]> {
    return (await get<{ songs: TagSong[] }>(`/api/tag_editor/songs?ids=${ids.join(",")}`)).songs;
  }

  /** Batches put back already, so the toast's Undo has nothing left to do. */
  #back = new Set<string>();

  async takeBack(batch: string) {
    if (this.#back.has(batch)) return;
    const r = await post<{ undone: number[]; failed: { error: string }[] }>(
      `/api/tag_editor/batch/${encodeURIComponent(batch)}/undo`,
    );
    this.#back.add(batch);
    this.undo.dismiss();
    this.library.changed();
    if (r.failed.length) this.library.say(`${count(r.failed.length)} couldn't be put back: ${r.failed[0].error}`);
  }

  /** Writes the changes; Undo on the toast and Ctrl+Z. */
  async save(songs: TagSong[], changes: TagChanges): Promise<SaveResult> {
    const r = await post<SaveResult>("/api/tag_editor/save", { track_ids: songs.map((s) => s.track_id), changes });
    this.library.changed();
    const name = songs.length === 1 ? songs[0].title : count(r.saved.length);
    this.undo.push(`Edited tags of ${name}`, () => this.takeBack(r.batch));
    if (r.failed.length) this.library.say(`${count(r.failed.length)} couldn't be saved: ${r.failed[0].error}`);
    if ("artist" in changes) this.onArtists?.(r.saved);
    return r;
  }
}
