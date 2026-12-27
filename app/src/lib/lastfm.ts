// Last.fm and ListenBrainz. The backend's `lastfm` and
// `listenbrainz` modules do the talking to the services (they answer the same
// way, so one set of functions serves both): signing in, scrobbling, now playing and fetching the listening
// history. The history goes into the play log from here, through the playback
// module's own routes (modules never call each other), after the user has seen
// what would happen, and is then recorded with the lastfm module so Undo takes
// out exactly that.

import { del, get, post, put } from "./api";

/** The two services. Last.fm needs a Pro subscription for API keys; ListenBrainz is free. */
export type Service = "lastfm" | "listenbrainz";

export const NAMES: Record<Service, string> = { lastfm: "Last.fm", listenbrainz: "ListenBrainz" };

export interface NotSent {
  ts: number;
  artist: string;
  title: string;
  note: string | null;
}

export interface Fetch {
  state: "idle" | "running" | "done" | "failed";
  page: number;
  pages: number;
  fetched: number;
  error: string | null;
}

export interface LastImport {
  id: number;
  imported_at: string;
  undone_at: string | null;
  added: number;
  unmatched: number;
  in_own_log: number;
}

export interface Status {
  configured: boolean;
  connected: boolean;
  user: string | null;
  scrobble: boolean;
  now_playing: boolean;
  queue: { pending: number; not_sent: number };
  not_sent: NotSent[];
  error: string | null;
  history: { count: number; newest: number | null };
  fetch: Fetch;
  last_import: LastImport | null;
}

export interface TopSong {
  artist: string;
  title: string;
  plays: number;
}

export interface Summary {
  total: number;
  matched: number;
  ambiguous: number;
  unmatched: number;
  songs: number;
  first: string | null;
  last: string | null;
  unmatched_top: TopSong[];
  ambiguous_top: TopSong[];
}

export interface HistoryItem {
  uts: number;
  played_at: string;
  artist: string;
  title: string;
  album: string | null;
  track_id: number | null;
  match: "matched" | "ambiguous" | "unmatched";
}

/** What the play log would do with the history. */
export interface Outcome {
  added: number;
  unmatched: number;
  in_own_log: number;
  already_imported: number;
  songs_with_other_totals: number;
}

export const EMPTY: Outcome = { added: 0, unmatched: 0, in_own_log: 0, already_imported: 0, songs_with_other_totals: 0 };

/** Plays are sent to the play log this many at a time. */
export const CHUNK = 1000;

const base = (svc: Service) => `/api/${svc}`;

export const status = (svc: Service) => get<Status>(base(svc));
export const saveCredentials = (api_key: string, api_secret: string) =>
  put<Status>("/api/lastfm/credentials", { api_key, api_secret });
export const connectStart = () => post<{ url: string }>("/api/lastfm/connect/start");
export const connectFinish = () => post<Status>("/api/lastfm/connect/finish");
/** ListenBrainz: the user token from listenbrainz.org/settings (checked before it's kept). */
export const saveToken = (token: string) => put<Status>("/api/listenbrainz/token", { token });
export const disconnect = (svc: Service) => post<Status>(`${base(svc)}/disconnect`);
export const setSettings = (svc: Service, s: { scrobble?: boolean; now_playing?: boolean }) =>
  put<Status>(`${base(svc)}/settings`, s);
export const flush = (svc: Service) => post<Status>(`${base(svc)}/flush`);
export const fetchHistory = (svc: Service, full = false) => post<Status>(`${base(svc)}/import/fetch`, { full });
export const stopFetch = (svc: Service) => del<Status>(`${base(svc)}/import/fetch`);
export const summary = (svc: Service) => get<Summary>(`${base(svc)}/import/summary`);

/** Adds up what each chunk of plays did. */
export function sum(parts: Outcome[]): Outcome {
  return parts.reduce(
    (a, p) => ({
      added: a.added + p.added,
      unmatched: a.unmatched + p.unmatched,
      in_own_log: a.in_own_log + p.in_own_log,
      already_imported: a.already_imported + p.already_imported,
      songs_with_other_totals: a.songs_with_other_totals + p.songs_with_other_totals,
    }),
    EMPTY,
  );
}

/** Walks the fetched history in pieces and gives each piece to `each`. */
async function eachChunk(svc: Service, each: (items: HistoryItem[]) => Promise<void>, onProgress?: (done: number, total: number) => void) {
  let offset = 0;
  for (;;) {
    const page = await get<{ items: HistoryItem[]; total: number }>(`${base(svc)}/import/history?offset=${offset}&limit=${CHUNK}`);
    if (!page.items.length) return;
    await each(page.items);
    offset += page.items.length;
    onProgress?.(offset, page.total);
    if (offset >= page.total) return;
  }
}

const playsOf = (items: HistoryItem[]) =>
  items.map((i) => ({ played_at: i.played_at, track_id: i.track_id, artist: i.artist, title: i.title, album: i.album }));

function sendPlays(svc: Service, items: HistoryItem[], dry_run: boolean) {
  return post<Outcome>("/api/playback/plays/imported/plays", { source: svc, items: playsOf(items), dry_run });
}

/** What importing would do, worked out by the play log; nothing is saved. */
export async function preview(svc: Service, onProgress?: (done: number, total: number) => void): Promise<Outcome> {
  const parts: Outcome[] = [];
  await eachChunk(svc, async (items) => void parts.push(await sendPlays(svc, items, true)), onProgress);
  // A play can't be in two chunks, so the chunks add up exactly, except for
  // "songs with other totals", which is counted per chunk: an estimate.
  return sum(parts);
}

/** Saves the history in the play log and records it. A failure part way
 *  takes back what was saved, so nothing is half done (unless an earlier
 *  import is still in place: then it can simply be run again). */
export async function run(svc: Service, hadBefore: boolean, onProgress?: (done: number, total: number) => void): Promise<LastImport> {
  const parts: Outcome[] = [];
  try {
    await eachChunk(svc, async (items) => void parts.push(await sendPlays(svc, items, false)), onProgress);
    const t = sum(parts);
    const s = await post<Status>(`${base(svc)}/import/record`, { added: t.added, unmatched: t.unmatched, in_own_log: t.in_own_log });
    return s.last_import as LastImport;
  } catch (e) {
    if (parts.length && !hadBefore) await post("/api/playback/plays/imported/plays/remove", { source: svc }).catch(() => {});
    throw e;
  }
}

/** Takes the imported plays out of the play log again. Murmur's own plays stay. */
export async function undo(svc: Service): Promise<void> {
  await post("/api/playback/plays/imported/plays/remove", { source: svc });
  await post(`${base(svc)}/import/undo`);
}
