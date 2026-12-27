// Discover (the discovery module). The backend answers at once with what it
// has kept and looks further in the background, so a page asks again while
// it says it's still looking.

import { get, post } from "./api";
import { nameKey, type Artists } from "./artists.svelte";
import type { Library } from "./library.svelte";
import type { ArtistResults, ItemSpec, SearchResult, Site } from "./types";
import type { View } from "./view.svelte";

/** A song to play, as the backend sends it. */
export interface DiscoverSong {
  url: string;
  title: string;
  artist: string | null;
  duration: number | null;
  cover_url: string | null;
  artist_page: { site: Site; id: string } | null;
  release_page: { site: Site; id: string } | null;
}

export function songSpec(s: DiscoverSong): ItemSpec {
  const pages = { artist: s.artist_page, release: s.release_page, artists: [] };
  return {
    url: s.url,
    title: s.title,
    artist: s.artist,
    cover_url: s.cover_url,
    duration: s.duration,
    pages: pages.artist || pages.release ? pages : undefined,
  };
}

/** The same song as search shows it, for the song menu. */
export function asResult(s: DiscoverSong): SearchResult {
  return {
    url: s.url,
    source_id: "",
    title: s.title,
    artist: s.artist,
    album: null,
    duration: s.duration,
    cover_url: s.cover_url,
    library: null,
    artist_page: s.artist_page,
    artists: [],
    release_page: s.release_page,
    plays: null,
    track_number: null,
  };
}

export type DiscoverTab = "artists" | "mixes" | "releases";

/** Which tab was open, while the app runs. */
export const discoverView = $state<{ tab: DiscoverTab; mix: number | null }>({ tab: "artists", mix: null });

/** What a mix can be built from. */
export type MixSeed =
  | { kind: "artist"; name: string; site?: Site; id?: string; cover_url?: string | null }
  | { kind: "song"; track_id: number }
  | { kind: "song"; url: string; title: string; artist: string | null; cover_url: string | null };

export async function startMix(seed: MixSeed): Promise<void> {
  const r = await post<{ id: number }>("/api/discovery/mixes", { seed });
  discoverView.tab = "mixes";
  discoverView.mix = r.id;
}

const AGAIN = 1500;

/** One answer that may still be filling in: asked again until it isn't. */
export class Live<T extends { refreshing: boolean }> {
  data = $state<T | null>(null);
  error = $state<string | null>(null);
  #timer: ReturnType<typeof setTimeout> | undefined;
  #asked = 0;
  #stopped = false;

  constructor(private path: () => string) {}

  async load(): Promise<void> {
    clearTimeout(this.#timer);
    const asked = ++this.#asked;
    try {
      const data = await get<T>(this.path());
      if (asked !== this.#asked || this.#stopped) return;
      this.data = data;
      this.error = null;
      if (data.refreshing) this.#timer = setTimeout(() => void this.load(), AGAIN);
    } catch (e) {
      if (asked !== this.#asked || this.#stopped) return;
      this.error = e instanceof Error ? e.message : String(e);
    }
  }

  stop() {
    this.#stopped = true;
    clearTimeout(this.#timer);
  }
}

/** Opens an artist a suggested song names but gave no page for: the site's
 *  artist of exactly that name. False when it has none. */
async function openNamed(view: View, name: string, songUrl: string): Promise<boolean> {
  const site: Site = /^https?:\/\/([^/]*\.)?soundcloud\.com\//i.test(songUrl) ? "soundcloud" : "youtube";
  const found = await get<ArtistResults>(`/api/search/artists?site=${site}&q=${encodeURIComponent(name)}`);
  const hit = found.results.find((a) => nameKey(a.name) === nameKey(name));
  if (hit) view.openArtist({ site, id: hit.id, name: hit.name });
  return !!hit;
}

/** The artists a reason names, by the sentences the backend writes. */
const REASONS = [
  /^(From your library\. )?By (?<a>.+)(, your pick|, from your library)$/d,
  /^(From your library\. )?Plays alongside (?<a>.+)$/d,
  /^(From your library\. )?More by (?<a>.+)$/d,
  /^(From your library\. )?(?<a>.+?) is close to (?<b>.+)$/d,
];

/** A reason ("By Korn, your pick") cut so each artist in it can be a link. */
export function reasonParts(reason: string): { text: string; artist: boolean }[] {
  for (const pattern of REASONS) {
    const found = pattern.exec(reason);
    if (!found?.indices?.groups) continue;
    const out: { text: string; artist: boolean }[] = [];
    let at = 0;
    for (const [from, to] of Object.values(found.indices.groups).sort((x, y) => x[0] - y[0])) {
      out.push({ text: reason.slice(at, from), artist: false }, { text: reason.slice(from, to), artist: true });
      at = to;
    }
    out.push({ text: reason.slice(at), artist: false });
    return out.filter((p) => p.text);
  }
  return [{ text: reason, artist: false }];
}

/** Opens an artist known only by name: the library's, else the site's (the
 *  one `songUrl` is on). Says so when there's none. */
export async function openByName(view: View, library: Library, artists: Artists | null, name: string, songUrl: string) {
  const own = artists?.known(name);
  if (own) return view.openArtist({ site: "local", id: own, name: own });
  try {
    if (!(await openNamed(view, name, songUrl))) library.notice = `No artist page found for ${name}.`;
  } catch (e) {
    library.say(e);
  }
}
