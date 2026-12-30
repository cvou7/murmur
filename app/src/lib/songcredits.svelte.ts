// Song credits as the UI sees them: who produced, wrote and
// engineered a song. The backend's `song_credits` module finds them and says
// who says so; a song is only asked about when its credits are on screen,
// unless the user has every song looked up. Producers are known by the songs
// they made too, so they can have a page and be searched for.

import { getContext, setContext } from "svelte";
import { del, get, post, put } from "./api";
import { nameKey, type Artists } from "./artists.svelte";
import { Asking } from "./asking";
import type { Library } from "./library.svelte";
import type { ArtistKey, QueueItem, Track } from "./types";
import type { Undo } from "./undo.svelte";

const KEY = Symbol("songcredits");

export function provideSongCredits(c: SongCreditsStore) {
  setContext(KEY, c);
}

/** Song credits, or null when the module is off: no credits anywhere then. */
export function useSongCredits(): SongCreditsStore | null {
  return getContext<SongCreditsStore | undefined>(KEY) ?? null;
}

export interface CreditedPerson {
  name: string;
  detail: string | null;
  /** Who says so, ready to show ("MusicBrainz", "the title"). */
  sources: string[];
  /** Their ID on MusicBrainz, when it came from there. */
  mbid: string | null;
  /** Added by the user: its ID, to take it back. */
  own?: number;
}

/** A producer of library songs. */
export interface Producer {
  name: string;
  mbid: string | null;
  tracks: number[];
  /** Several people go by this name. */
  shared: boolean;
  /** Nothing says a library artist with this name is someone else. */
  same_artist: boolean;
}

/** What one page's person produced in the library. */
export interface Produced {
  tracks: Track[];
  /** Songs that give only a name several people go by. */
  unsure: Track[];
  /** The other producers with this name. */
  others: Producer[];
}

/** How far looking up every song is. */
export interface LookAll {
  on: boolean;
  total: number;
  left: number;
}

interface CreditsSettings {
  enabled: boolean;
  look_all?: boolean;
  total?: number;
  left?: number;
}

export interface CreditGroup {
  role: string;
  people: CreditedPerson[];
}

export interface SongCreditsAnswer {
  roles: CreditGroup[];
  /** Sources that couldn't be asked. */
  unreachable: string[];
}

/** A library song, or a stream by its link and names. */
export type CreditsSong =
  | { kind: "track"; track_id: number }
  | { kind: "stream"; url: string; title: string | null; artist: string | null; duration: number | null };

export function creditsSong(item: QueueItem): CreditsSong {
  return item.kind === "track"
    ? { kind: "track", track_id: item.track_id }
    : { kind: "stream", url: item.url, title: item.title, artist: item.artist, duration: item.duration };
}

export function creditsKey(song: CreditsSong): string {
  return song.kind === "track" ? `t:${song.track_id}` : `u:${song.url}`;
}

/** Between looks while the library's own details are being read. */
const READING_MS = 2000;

export class SongCreditsStore {
  /** The switch in Settings; null until read. */
  enabled = $state<boolean | null>(null);
  /** Looking up every library song in the background; null until read. */
  lookAll = $state<LookAll | null>(null);
  /** Everyone who produced a library song. */
  producers = $state.raw<Producer[]>([]);
  /** Goes up when the producers change, so what shows them reloads. */
  version = $state(0);
  /** The songs a producer is being added to, and where the panel opens. */
  adding = $state<{ ids: number[]; x: number; y: number } | null>(null);
  #library: Library | null;
  #undo: Undo | null;
  #last = "";
  #again: ReturnType<typeof setTimeout> | null = null;

  constructor(library: Library | null = null, undo: Undo | null = null) {
    this.#library = library;
    this.#undo = undo;
  }

  #take(s: CreditsSettings) {
    this.enabled = s.enabled;
    this.lookAll = s.total == null ? null : { on: !!s.look_all, total: s.total, left: s.left ?? 0 };
  }

  #asked = new Map<string, Asking<SongCreditsAnswer>>();

  async load() {
    try {
      this.#take(await get<CreditsSettings>("/api/song_credits/settings"));
    } catch {
      this.enabled = null;
    }
  }

  async setEnabled(on: boolean) {
    this.#take(await put<CreditsSettings>("/api/song_credits/settings", { enabled: on }));
    await this.loadProducers();
  }

  async setLookAll(on: boolean) {
    this.#take(await put<CreditsSettings>("/api/song_credits/settings", { look_all: on }));
  }

  /** Reads who produced what; again in a moment while the backend is still
   *  going through the library. */
  async loadProducers() {
    if (this.#again) clearTimeout(this.#again);
    this.#again = null;
    let list: Producer[] = [];
    if (this.enabled) {
      try {
        const r = await get<{ producers?: Producer[]; reading?: boolean }>("/api/song_credits/producers");
        list = r.producers ?? [];
        if (r.reading) this.#again = setTimeout(() => void this.loadProducers(), READING_MS);
      } catch {
        // Pages and search are fine without them; the next change asks again.
        return;
      }
    }
    const now = JSON.stringify(list);
    if (now === this.#last) return;
    this.#last = now;
    this.producers = list;
    this.version++;
  }

  /** The people credited on each library song, to search songs by. Producers
   *  for now; other roles would join them here. */
  readonly names = $derived.by(() => {
    const by = new Map<number, string[]>();
    for (const p of this.producers) {
      for (const id of p.tracks) {
        const had = by.get(id);
        if (had) had.push(p.name);
        else by.set(id, [p.name]);
      }
    }
    return by;
  });

  /** The one producer these can be: by their MusicBrainz ID, else by a name
   *  only one producer has. */
  producer(name: string, mbid: string | null = null): Producer | null {
    if (mbid) return this.producers.find((p) => p.mbid === mbid) ?? null;
    const k = nameKey(name);
    const same = this.producers.filter((p) => nameKey(p.name) === k);
    return same.length === 1 ? same[0] : (same.find((p) => !p.mbid) ?? null);
  }

  /** A producer's page: their artist page in the library when nothing says
   *  those are two people, else their own. */
  pageOf(p: Producer, artists: Pick<Artists, "known">): ArtistKey {
    const own = p.same_artist ? artists.known(p.name) : null;
    if (own || !p.mbid) return { site: "local", id: own ?? p.name };
    return { site: "musicbrainz", id: p.mbid };
  }

  /** The library songs the person with these names and IDs produced. */
  produced(names: string[], mbids: string[]): Promise<Produced> {
    return post<Produced>("/api/song_credits/produced", { names: names.slice(0, 50), mbids: mbids.slice(0, 50) });
  }

  #x = 0;
  #y = 0;
  /** Where the pointer was last pressed: the panel opens there. */
  trackPointer(e: PointerEvent) {
    this.#x = e.clientX;
    this.#y = e.clientY;
  }

  /** Asks who produced these library songs. */
  askProducer(ids: number[]) {
    if (ids.length) this.adding = { ids, x: this.#x, y: this.#y };
  }

  async addProducer(ids: number[], name: string, mbid: string | null) {
    try {
      const r = await post<{ added: { id: number; name: string }[] }>("/api/song_credits/by-hand", {
        track_ids: ids,
        name,
        ...(mbid ? { mbid } : {}),
      });
      await this.#edited(ids);
      if (!r.added.length) return this.#library?.say(`${name} is already there`);
      const added = r.added.map((a) => a.id);
      this.#undo?.push(`Added ${r.added[0].name} as a producer`, () => this.#remove(added, ids));
    } catch (e) {
      this.#library?.say(e);
    }
  }

  /** Takes back a producer the user added to a song. */
  async removeProducer(trackId: number, p: CreditedPerson) {
    if (p.own == null) return;
    try {
      await this.#remove([p.own], [trackId]);
      this.#undo?.push(`Removed ${p.name} as a producer`, async () => {
        await post("/api/song_credits/by-hand", { track_ids: [trackId], name: p.name, ...(p.mbid ? { mbid: p.mbid } : {}) });
        await this.#edited([trackId]);
      });
    } catch (e) {
      this.#library?.say(e);
    }
  }

  async #remove(own: number[], ids: number[]) {
    await del(`/api/song_credits/by-hand?ids=${own.join(",")}`);
    await this.#edited(ids);
  }

  /** Goes up when the user changes a song's producers, so its credits show it. */
  edits = $state(0);

  async #edited(ids: number[]) {
    for (const id of ids) this.#asked.delete(`t:${id}`);
    this.edits++;
    await this.loadProducers();
  }

  /** A song's credits; `fresh` looks again. */
  credits(song: CreditsSong, fresh = false, leave?: AbortSignal): Promise<SongCreditsAnswer> {
    const key = creditsKey(song);
    const had = this.#asked.get(key);
    if (had && !had.dropped && !fresh) return had.join(leave);
    const q = new URLSearchParams();
    if (song.kind === "track") q.set("track_id", String(song.track_id));
    else {
      q.set("url", song.url);
      if (song.title) q.set("title", song.title);
      if (song.artist) q.set("artist", song.artist);
      if (song.duration != null) q.set("duration", String(song.duration));
    }
    if (fresh) q.set("refresh", "1");
    const asking = new Asking((stop) => get<SongCreditsAnswer>(`/api/song_credits/song?${q}`, stop), leave);
    this.#asked.set(key, asking);
    const drop = () => this.#asked.get(key) === asking && this.#asked.delete(key);
    // A failure, or an answer with a source missing, is asked for again next time.
    asking.answer.then((a) => {
      if (a.unreachable.length) drop();
      if (song.kind === "track") this.#learned(song.track_id, a);
    }, drop);
    return asking.join(leave);
  }

  /** A song's answer names a producer who isn't on the list with it yet. */
  #learned(id: number, a: SongCreditsAnswer) {
    const made = a.roles.find((g) => g.role === "Producer")?.people ?? [];
    const has = (p: CreditedPerson) =>
      this.producers.some((x) => x.tracks.includes(id) && (p.mbid ? x.mbid === p.mbid : nameKey(x.name) === nameKey(p.name)));
    if (this.enabled && !made.every(has)) void this.loadProducers();
  }
}
