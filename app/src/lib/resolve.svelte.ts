// The song details part of Clean up: what's wrong with the songs'
// details, the fixes the backend's `metadata` module found when asked, and
// the user's yes or no to each. The module owns all of it; this keeps a copy
// while the page is open, and only two counts for the library panel otherwise.

import { get, post, bumpCover } from "./api";
import type { Library } from "./library.svelte";
import type { Candidate, Field, Row } from "./metadata.svelte";
import type { Undo } from "./undo.svelte";

export type ProblemKind = "gone" | "changed" | "reupload" | "artist" | "album" | "date";

export interface Problem {
  kind: ProblemKind;
  /** The vague date, the title it's under… what the problem is about now. */
  detail: string;
}

/** One fix that can be taken. */
export interface Choice {
  id: string;
  candidate: Candidate;
  /** Everything taking it changes. */
  rows: Row[];
  /** Every source that says the same. */
  sources: string[];
  /** A catalog has this song; false when it's only read from its title. */
  confirmed: boolean;
}

export interface Troubled {
  track_id: number;
  title: string;
  artist: string | null;
  album: string | null;
  released: string | null;
  duration: number | null;
  source: string;
  source_url: string | null;
  problems: Problem[];
  gone_since: string | null;
  gone_note: "removed" | "private" | null;
  /** One fix, or versions that disagree. */
  choices: Choice[];
  /** Other copies to play a removed song from. */
  copies: Choice[];
  /** What the song's own source says now, when that changed. */
  site: Choice | null;
  /** The catalogs were asked about it. */
  asked: boolean;
}

export interface Dismissed {
  track_id: number;
  title: string;
  artist: string | null;
  problems: Problem[];
}

export interface Changed {
  track_id: number;
  title: string;
  artist: string | null;
  what: "details" | "copy";
  rows: { field: Field; current: string | null; new: string | null }[];
  source_label: string | null;
  /** Songs changed together share one, undone together. */
  batch: string | null;
  at: string;
}

export interface Progress {
  running: boolean;
  done: number;
  total: number;
  error: string | null;
  /** Songs asked for one by one, not answered yet. */
  waiting: number[];
}

interface Page {
  items: Troubled[];
  dismissed: Dismissed[];
  changed: Changed[];
  progress: Progress;
}

const IDLE: Progress = { running: false, done: 0, total: 0, error: null, waiting: [] };

/** How often the panel's counts are read again. */
const COUNT_MS = 5 * 60_000;
/** How often a running search is followed. */
const FOLLOW_MS = 1500;
/** After the library changed, so a burst of changes is one read. */
const SETTLE_MS = 800;

/** Where a song streams from, by name. */
export function placeName(source: string): string {
  return source === "soundcloud" ? "SoundCloud" : "YouTube";
}

/** A problem in a few plain words. */
export function problemText(p: Problem, t: Pick<Troubled, "source" | "artist" | "gone_note">): string {
  switch (p.kind) {
    case "gone":
      return t.gone_note === "private" ? `Made private on ${placeName(t.source)}` : `Removed from ${placeName(t.source)}`;
    case "changed":
      return `${placeName(t.source)} has other details now`;
    case "reupload":
      return `Uploaded by ${t.artist ?? "someone else"}`;
    case "artist":
      return "No artist";
    case "album":
      return "No album";
    case "date":
      if (!p.detail) return "No release date";
      return p.detail.length === 4 ? `Only a year (${p.detail})` : `Only a month (${p.detail})`;
  }
}

/** The song's details as fixes can change them (not where it plays from). */
export function detailProblems(t: Pick<Troubled, "problems">): Problem[] {
  return t.problems.filter((p) => p.kind !== "gone" && p.kind !== "changed");
}

/** The one fix that can be taken together with other songs': a catalog has
 * the song and there's no other version to pick from. */
export function plainFix(t: Pick<Troubled, "choices">): Choice | null {
  return t.choices.length === 1 && t.choices[0].confirmed ? t.choices[0] : null;
}

/** The names read from a reupload's own title, when that's all there is: taken
 * together with others only from a list the user went through. */
export function titleFix(t: Pick<Troubled, "choices" | "site">): Choice | null {
  return !t.site && t.choices.length === 1 && t.choices[0].id === "title" ? t.choices[0] : null;
}

/** "Apple Music", "Apple Music and Deezer", "MusicBrainz, Apple Music and Deezer". */
export function listed(names: string[]): string {
  if (names.length <= 1) return names[0] ?? "";
  return `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
}

export interface Bunch {
  key: string;
  /** The album these songs share; null for a song by itself. */
  album: string | null;
  songs: Troubled[];
}

/** Songs of one album together (the same album name and first artist), in the
 * place of the first, so an album is one line and one look-up. */
export function byAlbum(items: Troubled[]): Bunch[] {
  const out: Bunch[] = [];
  const at = new Map<string, Bunch>();
  for (const t of items) {
    const album = t.album?.trim();
    const key = album ? `${album.toLowerCase()}\n${(t.artist ?? "").split(", ")[0].toLowerCase()}` : `song ${t.track_id}`;
    const known = at.get(key);
    if (known) {
      known.songs.push(t);
      continue;
    }
    const b: Bunch = { key, album: album ?? null, songs: [t] };
    at.set(key, b);
    out.push(b);
  }
  for (const b of out) if (b.songs.length === 1) b.album = null;
  return out;
}

/** About how long looking up this many songs takes. */
export function howLong(songs: number): string {
  const min = Math.ceil((songs * 3.5) / 60);
  if (min <= 1) return "about a minute";
  if (min < 60) return `about ${min} minutes`;
  const h = Math.round(min / 60);
  return h <= 1 ? "about an hour" : `about ${h} hours`;
}

/** A removed song another copy is being looked for, by hand. */
export interface Missing {
  track_id: number;
  title: string;
  artist: string | null;
  duration: number | null;
}

/** What a search for another copy found. */
export interface CopySearch {
  lookup_id: number;
  /** What was searched for. */
  query: string;
  results: Candidate[];
  /** Sites that didn't answer. */
  missed: string[];
}

/** How a copy's length compares with the song's. */
export function lengthNote(song: number | null, copy: number | null | undefined): string | null {
  if (song == null || copy == null) return null;
  const off = Math.round(copy - song);
  if (Math.abs(off) <= 3) return "Same length";
  const secs = Math.abs(off);
  const by = secs < 60 ? `${secs} s` : `${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, "0")}`;
  return `${by} ${off > 0 ? "longer" : "shorter"}`;
}

export class Resolve {
  /** The song whose "Find another copy" window is open. */
  finding = $state<Missing | null>(null);
  items = $state<Troubled[]>([]);
  dismissed = $state<Dismissed[]>([]);
  changed = $state<Changed[]>([]);
  progress = $state<Progress>(IDLE);
  /** The page was read at least once. */
  loaded = $state(false);
  error = $state<string | null>(null);
  /** For the library panel: songs with a problem, and with something to decide. */
  count = $state({ songs: 0, ready: 0 });
  #timer: ReturnType<typeof setInterval> | null = null;
  #settle: ReturnType<typeof setTimeout> | null = null;
  #follow: ReturnType<typeof setTimeout> | null = null;
  #open = false;
  #loads = 0;
  /** How far the search was when the page was last read for it. */
  #shown = 0;
  /** When the page was last read, and how long that took. */
  #read = { at: 0, took: 0 };

  constructor(
    private library: Library,
    private undo: Undo,
  ) {}

  start() {
    void this.#count();
    this.#timer = setInterval(() => void this.#count(), COUNT_MS);
  }

  stop() {
    if (this.#timer) clearInterval(this.#timer);
    if (this.#settle) clearTimeout(this.#settle);
    this.#timer = null;
    this.close();
  }

  async #count() {
    if (this.#open) return;
    try {
      this.count = await get<{ songs: number; ready: number }>("/api/metadata/resolve/count");
    } catch {
      /* said elsewhere; the panel stays as it was */
    }
  }

  /** The library changed somewhere: read again once it settles. */
  libraryChanged() {
    if (this.#settle) clearTimeout(this.#settle);
    this.#settle = setTimeout(() => void (this.#open ? this.load() : this.#count()), SETTLE_MS);
  }

  /** The page is on screen. */
  async open() {
    this.#open = true;
    await this.load();
  }

  close() {
    this.#open = false;
    if (this.#follow) clearTimeout(this.#follow);
    this.#follow = null;
  }

  async load() {
    const n = ++this.#loads;
    const began = performance.now();
    try {
      const p = await get<Page>("/api/metadata/resolve");
      this.#read = { at: performance.now(), took: performance.now() - began };
      // An answer overtaken by a newer one is old news.
      if (n !== this.#loads) return;
      this.items = p.items;
      this.dismissed = p.dismissed;
      this.changed = p.changed;
      this.count = {
        songs: p.items.length,
        ready: p.items.filter((t) => t.choices.length || t.site || t.problems.some((x) => x.kind === "gone")).length,
      };
      this.error = null;
      this.#followed(p.progress);
    } catch (e) {
      this.error = e instanceof Error ? e.message : String(e);
    } finally {
      this.loaded = true;
    }
  }

  #followed(p: Progress) {
    this.progress = p;
    if (this.#follow) clearTimeout(this.#follow);
    this.#follow = p.running && this.#open ? setTimeout(() => void this.#check(), FOLLOW_MS) : null;
  }

  async #check() {
    try {
      const before = this.progress;
      const p = await get<Progress>("/api/metadata/resolve/progress");
      const over = p.running !== before.running;
      // With thousands of songs the page takes a while to read: only now and
      // then while the search goes on. `#shown` keeps what it's behind by.
      const due = performance.now() - this.#read.at > this.#read.took * 20;
      if (over || (p.done !== this.#shown && due)) {
        this.#shown = p.done;
        await this.load();
      } else this.#followed(p);
    } catch {
      this.#followed(this.progress);
    }
  }

  async #act(fn: () => Promise<unknown>, songs = true) {
    try {
      await fn();
      if (songs) this.library.changed();
    } catch (e) {
      this.library.say(e);
    }
    await this.load();
  }

  /** Asks the catalogs about these songs, in the background. */
  find(ids: number[], first = false) {
    return this.#act(() => post("/api/metadata/resolve/find", { track_ids: ids, first }), false);
  }

  stopFinding() {
    return this.#act(() => post("/api/metadata/resolve/stop"), false);
  }

  /** Takes one fix; Undo on the toast and Ctrl+Z. */
  apply(t: Troubled, c: Choice) {
    return this.#act(async () => {
      const r = await post<{ note: string | null }>(`/api/metadata/resolve/${t.track_id}/apply`, { choice: c.id });
      const cover = c.rows.some((x) => x.field === "cover");
      if (cover) bumpCover(t.track_id);
      this.undo.push(`Updated details of ${t.title}`, () => this.#undoDetails([t.track_id], `/api/metadata/${t.track_id}/undo`));
      if (r.note) this.library.say(r.note);
    });
  }

  /** Takes the plain fixes of these songs together, one Undo for all. */
  applyAll(songs: Troubled[]) {
    return this.#applyThese(
      songs.flatMap((t) => {
        const c = plainFix(t);
        return c ? [{ track_id: t.track_id, choice: c.id }] : [];
      }),
    );
  }

  /** Takes the names the user went through, exactly as they were listed. */
  applyNames(songs: Troubled[]) {
    return this.#applyThese(
      songs.flatMap((t) => {
        const c = titleFix(t);
        return c ? [{ track_id: t.track_id, choice: c.id, read: { title: c.candidate.title, artists: c.candidate.artists } }] : [];
      }),
    );
  }

  #applyThese(list: { track_id: number; choice: string; read?: { title: string; artists: string[] } }[]) {
    return this.#act(async () => {
      const r = await post<{ applied: number[]; batch: string }>("/api/metadata/resolve/apply", { songs: list });
      const missed = list.length - r.applied.length;
      if (missed) this.library.say(`${missed} ${missed === 1 ? "song" : "songs"} changed in the meantime, so nothing was changed there`);
      if (!r.applied.length) return;
      r.applied.forEach(bumpCover);
      this.undo.push(`Updated ${r.applied.length} ${r.applied.length === 1 ? "song" : "songs"}`, () =>
        this.#undoDetails(r.applied, `/api/metadata/batch/${encodeURIComponent(r.batch)}/undo`),
      );
    });
  }

  async #undoDetails(ids: number[], path: string) {
    const r = await post<{ changed_since?: number } | null>(path);
    ids.forEach(bumpCover);
    this.library.changed();
    const kept = r?.changed_since ?? 0;
    if (kept) this.library.say(`${kept} ${kept === 1 ? "song was" : "songs were"} changed again since, so ${kept === 1 ? "it stays as it is" : "they stay as they are"}`);
    if (this.#open) await this.load();
  }

  /** Plays the song from another copy from now on. */
  useCopy(t: Troubled, c: Choice) {
    return this.#switch(t, `/api/metadata/resolve/${t.track_id}/copy`, { choice: c.id });
  }

  #switch(t: { track_id: number; title: string }, path: string, body: unknown) {
    return this.#act(async () => {
      await post(path, body);
      bumpCover(t.track_id);
      this.undo.push(`${t.title} plays from another copy now`, () =>
        this.#undoDetails([t.track_id], `/api/metadata/resolve/${t.track_id}/copy/undo`),
      );
    });
  }

  /** Searches the sites for copies of a removed song. `query` left out: by
   * its title and artist; a link is looked up by itself. Changes nothing. */
  searchCopies(trackId: number, query?: string) {
    return post<CopySearch>(`/api/metadata/resolve/${trackId}/search`, query == null ? {} : { query });
  }

  /** Plays the song from the copy the user picked in that search. */
  pickCopy(t: Missing, lookup: number, c: Candidate) {
    return this.#switch(t, `/api/metadata/resolve/${t.track_id}/pick`, { lookup_id: lookup, candidate: c.id });
  }

  /** Fine as they are: not shown again until it's about something else. */
  dismiss(songs: Troubled[], kinds: ProblemKind[]) {
    return this.#act(async () => {
      for (const t of songs) await post(`/api/metadata/resolve/${t.track_id}/dismiss`, { kinds });
      const what = songs.length === 1 ? songs[0].title : `${songs.length} songs`;
      this.undo.push(`Marked ${what} as fine`, async () => {
        for (const t of songs) await post(`/api/metadata/resolve/${t.track_id}/show`, { kinds });
        await this.load();
      });
    }, false);
  }

  showAgain(d: Dismissed) {
    return this.#act(() => post(`/api/metadata/resolve/${d.track_id}/show`, { kinds: d.problems.map((p) => p.kind) }), false);
  }

  /** Takes back something under Recently changed. */
  takeBack(c: Changed) {
    const path =
      c.what === "copy"
        ? `/api/metadata/resolve/${c.track_id}/copy/undo`
        : `/api/metadata/${c.track_id}/undo`;
    return this.#act(async () => {
      await post(path);
      bumpCover(c.track_id);
    });
  }
}
