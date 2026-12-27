// An album shows before its music videos are swapped for their songs
// (`quick`). Whatever adds or saves one of its songs in that gap waits for
// the swap, so the song goes in, not the video (PR 40).

import type { Release, SearchResult } from "./types";

type Get = <T>(path: string) => Promise<T>;

/** Full releases being read now, by their query. */
const reading = new Map<string, Promise<Release>>();
/** A shown row's link, and the row it turns into. */
const held = new Map<string, Promise<SearchResult | null>>();
/** Rows drawn before the swap can still be dragged just after it. */
const KEEP_AFTER = 30_000;

/** A release page. `quick` gives it before the swap and starts the swap. */
export async function getRelease(get: Get, query: string, quick = false): Promise<Release> {
  const path = `/api/search/release?${query}`;
  if (!quick) return reading.get(query) ?? get<Release>(path);
  const first = await get<Release>(`${path}&quick=true`);
  if (first.videos_pending) {
    const full = get<Release>(path).finally(() => reading.delete(query));
    reading.set(query, full);
    hold(first, full);
  }
  return first;
}

function hold(first: Release, full: Promise<Release>) {
  first.tracks.forEach((t, i) => {
    // The swap keeps every song in its place.
    const song = full.then(
      (r) => r.tracks[i] ?? null,
      () => null,
    );
    held.set(t.url, song);
    void song.then(() =>
      setTimeout(() => {
        if (held.get(t.url) === song) held.delete(t.url);
      }, KEEP_AFTER),
    );
  });
}

export const holding = () => held.size > 0;

/** A request body with every held row replaced by its song. */
export async function settled(body: unknown): Promise<unknown> {
  if (Array.isArray(body)) return Promise.all(body.map(settled));
  if (!body || typeof body !== "object") return body;
  const out: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(body)) out[k] = await settled(v);
  const link = out.url;
  const song = typeof link === "string" ? await held.get(link) : null;
  if (!song || song.url === link) return out;
  out.url = song.url;
  if ("source_id" in out) out.source_id = song.source_id;
  if ("duration" in out) out.duration = song.duration;
  return out;
}
