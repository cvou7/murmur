// Artist identity as the UI sees it. The backend's `artists`
// module knows who is credited on each library song and who an artist is
// across the library, YouTube Music and SoundCloud; this keeps the credits
// so every library song's artist names can be links, and asks for an
// artist's identity when a page opens.

import { formatDate } from "./dates";
import { getContext, setContext } from "svelte";
import { del, get, post } from "./api";
import { Asking, letGo } from "./asking";
import type { Library, SongToAdd } from "./library.svelte";
import type { Undo } from "./undo.svelte";
import type { Artist, ArtistKey, ArtistResults, Credit, Discography, PageSite, QueueItem, Release, ReleaseKind, SearchResult, Site, Track } from "./types";

const KEY = Symbol("artists");

export function provideArtists(a: Artists) {
  setContext(KEY, a);
}

/** Artists, or null when the module is off: library names aren't links then. */
export function useArtists(): Artists | null {
  return getContext<Artists | undefined>(KEY) ?? null;
}

export interface ShownLink {
  label: string;
  url: string;
  /** The user's own link's ID, so it can be removed. */
  own: number | null;
}

export interface AkaPage {
  name: string;
  site: PageSite;
  id: string;
  own: number | null;
  /** Its names in the library, for "include songs by their other names". */
  library_names: string[];
}

export interface Identity {
  name: string;
  /** "found" (MusicBrainz knows the artist), "none", or "unreachable". */
  state: "found" | "none" | "unreachable";
  mbid: string | null;
  /** MusicBrainz IDs of names it had before. */
  old_mbids?: string[];
  disambiguation: string | null;
  sources: { local: string | null; youtube: string | null; soundcloud: string | null };
  local_names: string[];
  formerly: string[];
  credited_as: string[];
  /** Other acts of the same person: each its own page. `own` is set on
   *  ties the user added, so they can be removed. */
  aka: AkaPage[];
  genres: string[];
  links: ShownLink[];
  /** Some of the links, sources or names are from Discogs. */
  from_discogs?: boolean;
  /** A quick answer from saved links and memory only: the sites are still
   *  being asked. */
  partial?: boolean;
}

/** ListenBrainz's numbers for an artist. Null: it has none. */
export interface ArtistNumbers {
  connected: boolean;
  plays: number | null;
  /** Unix seconds: when ListenBrainz counted the plays. */
  plays_as_of: number | null;
  listeners: number | null;
}

/** The user's plays of an artist. ListenBrainz's count and the library's
 *  describe the same listening, so the larger is used, never the sum. */
export function yourPlays(library: number, lb: ArtistNumbers | null): { plays: number; from: string } | null {
  if (lb?.plays && lb.plays > library) {
    const at = lb.plays_as_of ? formatDate(lb.plays_as_of * 1000) : null;
    return { plays: lb.plays, from: `Counted by ListenBrainz${at ? `, as of ${at}` : ""}` };
  }
  return library > 0 ? { plays: library, from: "Plays of their songs in your library" } : null;
}

export interface LocalRelease {
  title: string;
  tracks: number[];
  kind: ReleaseKind | null;
  /** A song on no album at its source, shown on its own as a single. */
  loose?: boolean;
}

export interface LocalArtist {
  name: string;
  tracks: Track[];
  /** Their releases: albums, EPs and singles. `kind` is what the songs'
   *  sites say it is, null when no site says. */
  albums: LocalRelease[];
  /** Other artists' albums they're on. */
  appears_on: LocalRelease[];
}

/** A name's key, as the backend compares them: no case, spaces or punctuation. */
/** A song title without its credits ("(feat. X)", "prod. Y"), compacted:
 *  "Ultraviolet (prod. Z)" and "ULTRAVIOLET" are the same song title. */
export function titleKey(title: string): string {
  let t = title.toLowerCase();
  t = t.replace(/[([][^)\]]*\b(feat|ft|featuring|prod|produced|with|w\/)\b[^)\]]*[)\]]/g, " ");
  t = t.replace(/\s(feat\.?|ft\.?|featuring|prod\.?|produced by|w\/)\s.*$/, "");
  return nameKey(t);
}

/** A site account found for a library artist, and the song that confirmed it. */
export interface FoundSource {
  site: Site;
  id: string;
  url: string;
  song: string;
}

const SOURCE_URL: Record<Site, (id: string) => string> = {
  youtube: (id) => `https://music.youtube.com/channel/${id}`,
  soundcloud: (id) => `https://soundcloud.com/${id}`,
};

/**
 * A library artist's account on a site, found by the site's own artist
 * search and confirmed the same way MusicBrainz names are: the account has
 * exactly the artist's name AND one of the library's songs by them. Only a
 * single confirmed account counts; anything less finds nothing.
 */
export async function findSource(site: Site, name: string, titles: string[], leave?: AbortSignal): Promise<FoundSource | null> {
  // A part that can't be read is passed over, unless the whole look was dropped:
  // that must not pass for "looked, and found nothing".
  const none = () => {
    if (leave?.aborted) throw letGo();
    return null;
  };
  const want = new Map(titles.map((t) => [titleKey(t), t] as const).filter(([k]) => k.length > 0));
  if (!want.size || !nameKey(name)) return null;
  const found = await get<ArtistResults>(`/api/search/artists?site=${site}&q=${encodeURIComponent(name)}`, leave);
  const same = found.results.filter((r) => nameKey(r.name) === nameKey(name)).slice(0, 3);
  const hits: FoundSource[] = [];
  for (const c of same) {
    const q = `site=${site}&id=${encodeURIComponent(c.id)}`;
    const songs: string[] = [];
    const page = await get<Artist>(`/api/search/artist?${q}`, leave).catch(none);
    songs.push(...(page?.popular ?? []).map((r: SearchResult) => r.title));
    if (site === "soundcloud") {
      const all = await get<{ tracks: SearchResult[] }>(`/api/search/artist/tracks?${q}`, leave).catch(none);
      songs.push(...(all?.tracks ?? []).map((r) => r.title));
    }
    const match = (list: string[]) => list.map((t) => want.get(titleKey(t))).find((t) => t != null);
    let song = match(songs);
    if (!song && site === "youtube") {
      // Singles are named after their song; albums and EPs are opened to
      // look at their songs, a few at most.
      const d = await get<Discography>(`/api/search/artist/releases?${q}`, leave).catch(none);
      const releases = d?.releases ?? [];
      song = match(releases.map((r) => r.title));
      for (const r of releases.filter((r) => r.kind !== "single").slice(0, 12)) {
        if (song) break;
        const rel = await get<Release>(`/api/search/release?site=${site}&id=${encodeURIComponent(r.id)}`, leave).catch(none);
        song = match((rel?.tracks ?? []).map((t) => t.title));
      }
    }
    if (song) hits.push({ site, id: c.id, url: SOURCE_URL[site](c.id), song });
  }
  return hits.length === 1 ? hits[0] : null;
}

export function nameKey(s: string): string {
  return s
    .normalize("NFKC")
    .toLowerCase()
    .replace(/&/g, "and")
    .replace(/['’‘]/g, "")
    .replace(/[^\p{L}\p{N}]/gu, "");
}

/**
 * An artist line cut into pieces, each credited name linked to its library
 * page: "JID & Kenny Mason" with names ["JID", "Kenny Mason"] gives
 * "JID" (linked), " & ", "Kenny Mason" (linked). Names are found in the line
 * ignoring case; a name that can't be found is left out of the links.
 */
export function lineCredits(line: string, names: string[]): Credit[] {
  if (!names.length) return [];
  const lower = line.toLowerCase();
  const found: { at: number; end: number; name: string }[] = [];
  let from = 0;
  for (const n of names) {
    const at = lower.indexOf(n.toLowerCase(), from);
    if (at < 0) continue;
    found.push({ at, end: at + n.length, name: n });
    from = at + n.length;
  }
  if (!found.length) return [];
  const out: Credit[] = [];
  let i = 0;
  for (const f of found) {
    if (f.at > i) out.push({ text: line.slice(i, f.at), page: null });
    out.push({ text: line.slice(f.at, f.end), page: { site: "local", id: f.name } });
    i = f.end;
  }
  if (i < line.length) out.push({ text: line.slice(i), page: null });
  return out;
}

/** Between two artists on a line: ";", ", ", " & ", " x ", " / ", "feat.". */
const BETWEEN = /\s*;\s*|,\s+|\s+(?:&|x|×|\/|\+|feat\.?|ft\.?|featuring|with|w\/)\s+/i;
/** A piece of a line that is only what sits between names. */
const ONLY_BETWEEN = /^[\s,;&×/+]*$|^\s*(?:x|feat\.?|ft\.?|featuring|with|w\/)\s*$/i;

/**
 * A song's artists as one name per artist, the way every list shows them.
 * Takes what a site or the library says: names with pages stay as they are;
 * a stretch of text with no page ("A & B" when the site linked neither) is
 * cut at the separators, unless the library knows the whole of it as one
 * artist. Names the library has link to their library page in its spelling.
 */
export function artistNames(pieces: Credit[], lib: Pick<Artists, "known"> | null): Credit[] {
  const out: Credit[] = [];
  const add = (text: string, page: ArtistKey | null) => {
    const t = text.trim();
    if (!t) return;
    const own = lib?.known(t) ?? null;
    if (page) out.push({ text: own ?? t, page });
    else out.push({ text: own ?? t, page: own ? { site: "local", id: own } : null });
  };
  for (const p of pieces) {
    if (ONLY_BETWEEN.test(p.text)) continue;
    const parts = p.text.split(BETWEEN).filter((x) => x.trim());
    if (parts.length < 2 || lib?.known(p.text)) {
      add(p.text, p.page);
      continue;
    }
    // One page for several names (a site that linked only its uploader):
    // the page goes to the name it is, when that shows (a SoundCloud address
    // like "lucybedroque"); otherwise to none of them, rather than a guess.
    const owner = p.page ? parts.findIndex((x) => nameKey(x) === nameKey(p.page!.id)) : -1;
    parts.forEach((x, i) => add(x, i === owner ? p.page : null));
  }
  return out;
}

/** What's known about an artist after an answer that isn't the whole one (a
 *  quick look, or MusicBrainz not answering): it only adds to what's there. */
export function mergeIdentity(had: Identity, more: Identity): Identity {
  const plus = <T>(a: T[], b: T[], key: (x: T) => string) => [...a, ...b.filter((x) => !a.some((y) => key(y) === key(x)))];
  return {
    ...had,
    // Nothing whole came yet: the newer answer says how far it got.
    ...(had.partial ? { state: more.state, partial: more.partial } : {}),
    sources: {
      local: had.sources.local ?? more.sources.local,
      youtube: had.sources.youtube ?? more.sources.youtube,
      soundcloud: had.sources.soundcloud ?? more.sources.soundcloud,
    },
    local_names: plus(had.local_names, more.local_names, nameKey),
    genres: had.genres.length ? had.genres : more.genres,
    links: plus(had.links, more.links, (l) => l.url),
  };
}

/** How long a look for an artist's account that found none is believed. */
const SEARCHED_FOR = 7 * 24 * 3600 * 1000;

export class Artists {
  /** Each library song's credited names, by its ID. */
  credits = $state<Record<number, string[]>>({});
  /** Goes up whenever the user's links or other names change, so an open
   *  artist page asks again who the artist is. */
  changed = $state(0);
  #library: Library;
  #undo: Undo | null;
  #identities = new Map<string, Asking<Identity>>();
  /** Who each artist is as far as it's known now, by page: what the artist
   *  page and Now Playing both show, so they can't say different things. */
  #who = $state.raw<Record<string, Identity>>({});

  constructor(library: Library, undo: Undo | null = null) {
    this.#library = library;
    this.#undo = undo;
    library.onAdded((t, song) => void this.rememberSiteCredits(t.id, song));
  }

  #noted = new Set<number>();
  /** Site rows that are songs already in the library: keep what the site
   *  says about their artists too (songs saved before this was kept). */
  noteRows(rows: SearchResult[]) {
    for (const r of rows) {
      const id = r.library?.track_id;
      if (id == null || r.local || this.#noted.has(id)) continue;
      if (!r.artists?.some((c) => c.page) && !r.artist_page) continue;
      this.#noted.add(id);
      void this.rememberSiteCredits(id, r);
    }
  }

  /** Keeps which artist pages the site linked on a saved song, so each
   *  credited library name is tied to its account. */
  async rememberSiteCredits(trackId: number, song: SongToAdd) {
    const credits = (song.artists ?? [])
      .filter((c) => c.page && (c.page.site === "youtube" || c.page.site === "soundcloud"))
      .map((c) => ({ name: c.text.trim(), site: c.page!.site, id: c.page!.id }));
    if (!credits.length && song.artist_page && song.artist && (song.artist_page.site === "youtube" || song.artist_page.site === "soundcloud"))
      credits.push({ name: song.artist, site: song.artist_page.site, id: song.artist_page.id });
    if (!credits.length) return;
    try {
      await post("/api/artists/site-credits", { track_id: trackId, credits: credits.slice(0, 20) });
      this.forget();
    } catch {
      // Only a shortcut: the page can still find the account other ways.
    }
  }

  async load() {
    try {
      const r = await get<{ credits: Record<string, string[]> }>("/api/artists/credits");
      const next: Record<number, string[]> = {};
      for (const [id, names] of Object.entries(r.credits)) next[Number(id)] = names;
      this.credits = next;
    } catch (e) {
      this.#library.say(e);
    }
  }

  #wanted = new Set<number>();
  /** A song the credits don't have yet, such as a file a folder scan found
   *  since they were read: reads them again, once for each song. */
  want(trackId: number) {
    if (trackId in this.credits || this.#wanted.has(trackId)) return;
    this.#wanted.add(trackId);
    void this.load();
  }

  /** A library song's artist line, each credited artist linking to their page. */
  creditsOf(t: Pick<Track, "id" | "artist">): Credit[] {
    // The song's artists as the library index reads them, one per name, in
    // each artist's usual spelling. ArtistLine joins them.
    return (this.credits[t.id] ?? []).map((n) => ({ text: n, page: { site: "local", id: n } }));
  }

  /** Every library artist's usual spelling, by name key. */
  readonly #known = $derived.by(() => {
    const m = new Map<string, string>();
    for (const names of Object.values(this.credits)) for (const n of names) m.set(nameKey(n), n);
    return m;
  });

  /** The library's spelling of an artist name, when the library has them. */
  known(name: string): string | null {
    return this.#known.get(nameKey(name)) ?? null;
  }

  /** A queued library song's artist links, when it has none from the sites. */
  queueCredits(item: QueueItem | null): Credit[] {
    if (!item || item.kind !== "track" || item.pages?.artist || item.pages?.artists?.length) return [];
    return this.creditsOf({ id: item.track_id, artist: item.artist });
  }

  /** The library page of the first artist on a song, if any. */
  firstPage(t: Pick<Track, "id">): ArtistKey | null {
    const n = this.credits[t.id]?.[0];
    return n ? { site: "local", id: n } : null;
  }

  /** Who the artist on a page is. Remembered while the app runs; `fresh` looks again.
   *  `quick` answers at once from saved links and memory, asking no site:
   *  the answer says `partial` when the full one is still to come. */
  identity(site: PageSite, id: string, name?: string | null, fresh = false, quick = false, leave?: AbortSignal): Promise<Identity> {
    const key = this.#identityKey(site, id);
    const had = this.#identities.get(key);
    if (had && !had.dropped && !fresh) return had.join(leave);
    const q = new URLSearchParams({ site, id });
    if (name) q.set("name", name);
    if (fresh) q.set("refresh", "1");
    else if (quick) q.set("quick", "1");
    let whole = false;
    const ask = (stop?: AbortSignal) =>
      get<Identity>(`/api/artists/identity?${q}`, stop).then((i) => {
        // What this answer itself is, before what was known fills it up.
        whole = !i.partial && i.state !== "unreachable";
        return this.#take(key, i);
      });
    if (quick && !fresh) {
      const p = ask();
      // A whole answer (the backend knew it) is remembered like a full one.
      p.then((i) => {
        if (whole && !this.#identities.has(key)) this.#identities.set(key, new Asking(() => Promise.resolve(i)));
      }).catch(() => {});
      return p;
    }
    const asking = new Asking(ask, leave);
    this.#identities.set(key, asking);
    const drop = () => {
      if (this.#identities.get(key) === asking) this.#identities.delete(key);
    };
    // MusicBrainz not answering just now is no lasting answer: ask again next time.
    asking.answer.then(() => !whole && drop(), drop);
    return asking.join(leave);
  }

  /** Whether the full identity is already remembered. */
  knows(site: PageSite, id: string): boolean {
    return this.#identities.get(this.#identityKey(site, id))?.dropped === false;
  }

  /** Who the artist on a page is, as far as it's known now. */
  who(site: PageSite, id: string): Identity | null {
    return this.#who[this.#identityKey(site, id)] ?? null;
  }

  /** Takes an answer in, for every page that is this artist. A whole one
   *  replaces what was known; anything less only adds to it. */
  #take(key: string, i: Identity): Identity {
    const had = this.#who[key];
    const now = had && (i.partial || i.state === "unreachable") ? mergeIdentity(had, i) : i;
    const s = now.sources;
    const pages = [
      key,
      ...now.local_names.map((n) => this.#identityKey("local", n)),
      ...(s.youtube ? [this.#identityKey("youtube", s.youtube)] : []),
      ...(s.soundcloud ? [this.#identityKey("soundcloud", s.soundcloud)] : []),
    ];
    this.#who = { ...this.#who, ...Object.fromEntries((now.partial ? [key] : pages).map((k) => [k, now])) };
    return now;
  }

  #identityKey(site: PageSite, id: string): string {
    return `${site}:${site === "local" ? nameKey(id) : id}`;
  }

  /** Forgets every identity, after a link changed. */
  forget() {
    this.#identities.clear();
  }

  /** ListenBrainz's numbers for an artist MusicBrainz is sure about. */
  numbers(i: Identity, fresh = false): Promise<ArtistNumbers> {
    const q = new URLSearchParams({ mbid: i.mbid! });
    if (i.old_mbids?.length) q.set("old", i.old_mbids.slice(0, 20).join(","));
    if (fresh) q.set("refresh", "1");
    return get<ArtistNumbers>(`/api/listenbrainz/artist?${q}`);
  }

  /** Library songs credited to any of these names. */
  tracksBy(names: string[]): number[] {
    const want = new Set(names.map(nameKey));
    return Object.entries(this.credits)
      .filter(([, credited]) => credited.some((n) => want.has(nameKey(n))))
      .map(([id]) => Number(id));
  }

  local(names: string[]): Promise<LocalArtist> {
    return post<LocalArtist>("/api/artists/local", { names });
  }

  readonly #looking = new Map<string, Asking<void>>();

  /** Looks on a site for a library artist's account that neither MusicBrainz
   *  nor the user's downloads name (`findSource` says when one is sure). A
   *  find is saved as a link on the artist's page, removable like any other,
   *  and `changed` goes up. */
  findAccount(site: Site, pageId: string, name: string, titles: string[], leave?: AbortSignal): Promise<void> {
    // Looked for lately with the same songs: wait. New songs by them
    // (the user adding some) are new chances, so they look again.
    const mark = `strata.artist.searched.${site}.${nameKey(name)}`;
    const [at, count] = (localStorage.getItem(mark) ?? "0|0").split("|").map(Number);
    if (!titles.length || (Date.now() - at < SEARCHED_FOR && count === titles.length)) return Promise.resolve();
    // The artist's page and Now Playing may both want it.
    const had = this.#looking.get(mark);
    if (had && !had.dropped) return had.join(leave);
    const asking: Asking<void> = new Asking((stop) =>
      findSource(site, name, titles, stop)
        .then(async (f) => {
          localStorage.setItem(mark, `${Date.now()}|${titles.length}`);
          if (f) await this.addLink("local", pageId, f.url);
        })
        .catch(() => {})
        .finally(() => this.#looking.get(mark) === asking && this.#looking.delete(mark)),
      leave,
    );
    this.#looking.set(mark, asking);
    return asking.join(leave);
  }

  #edited() {
    this.forget();
    this.changed++;
  }

  /** Adds a link on a page; returns its ID. */
  async addLink(site: PageSite, id: string, url: string): Promise<number> {
    const r = await post<{ id: number }>("/api/artists/links", { site, id, url });
    this.#edited();
    return r.id;
  }

  async removeLink(id: number) {
    await del(`/api/artists/links/${id}`);
    this.#who = Object.fromEntries(Object.entries(this.#who).map(([k, i]) => [k, { ...i, links: i.links.filter((l) => l.own !== id) }]));
    this.#edited();
  }

  /** Links another site's artist as the same artist as this page:
   *  the pages join into one. Undo (the toast, Ctrl+Z) takes it back. */
  async linkSame(site: PageSite, id: string, url: string, name: string) {
    const linkId = await this.addLink(site, id, url);
    this.#undo?.push(`Added ${name} as a source`, () => this.removeLink(linkId));
  }

  /** Adds a plain web link (Bandcamp, Instagram…) to a page, with undo. */
  async addWebLink(site: PageSite, id: string, url: string, name: string) {
    const linkId = await this.addLink(site, id, url);
    this.#undo?.push(`Added the ${name} link`, () => this.removeLink(linkId));
  }

  /** Ties another page to this one: a library name, or a SoundCloud,
   *  YouTube or MusicBrainz link. Undo takes it back. */
  async addAlias(site: PageSite, id: string, name: string, other: string, otherName?: string) {
    const r = await post<{ id: number; name: string }>("/api/artists/aliases", {
      site,
      id,
      name,
      other,
      ...(otherName ? { other_name: otherName } : {}),
    });
    this.#edited();
    this.#undo?.push(`Added ${r?.name ?? otherName ?? other} as another name`, () => this.removeAlias(r.id));
  }

  async removeAlias(id: number) {
    await del(`/api/artists/aliases/${id}`);
    this.#edited();
  }
}
