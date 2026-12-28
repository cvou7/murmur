// The HTTP client for the backend. The UI keeps no data of its own; every
// screen asks the backend.

import { holding, settled } from "./albumsongs";
import { letGo, turn } from "./asking";
import { plainError } from "./plainerror";

let baseUrl = "";

export function setBaseUrl(url: string) {
  baseUrl = url.replace(/\/+$/, "");
}

/**
 * What every request has to carry, so nothing but the app can use the backend
 * (`crates/core/src/app_key.rs`). A request that changes something sends all of
 * it in a header. An address carries the first half, which may only read.
 * Empty until connected.
 */
let key = "";

export function setKey(k: string) {
  key = k;
}

/** The backend's address for a path, with what's needed to read it: for
 *  pictures, videos, event streams and plain GETs. */
export function url(path: string): string {
  if (!key) return `${baseUrl}${path}`;
  return `${baseUrl}${path}${path.includes("?") ? "&" : "?"}murmur_key=${key.slice(0, key.length / 2)}`;
}

/** Opens a WebSocket to the backend. It can't send a header, so the key goes
 *  with the protocols it asks for; the address doesn't have it. */
export function openSocket(path: string): WebSocket {
  const at = new URL(`${baseUrl}${path}`, location.href).href.replace(/^http/, "ws");
  return key ? new WebSocket(at, ["murmur", `murmur-key.${key}`]) : new WebSocket(at);
}

/** Runs when the backend doesn't take the key (see `lib/backend.ts`). */
let onRefused: () => void = () => {};

export function whenRefused(fn: () => void) {
  onRefused = fn;
}

export class ApiError extends Error {
  /** The technical text, when `message` says it in plain words instead. */
  raw: string | null = null;

  constructor(
    public status: number,
    message: string,
  ) {
    super(message);
  }
}

/** A GET carries the key in its address and anything else in a header: a
 *  header makes the browser ask first, which it does for the others anyway. */
function call(path: string, init?: RequestInit): Promise<Response> {
  if (!key || !init?.method || init.method === "GET") return fetch(url(path), init);
  return fetch(`${baseUrl}${path}`, { ...init, headers: { ...init.headers, "x-murmur-key": key } });
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  let res: Response;
  let text: string;
  try {
    res = await call(path, init);
    text = await res.text();
  } catch {
    if (init?.signal?.aborted) throw letGo();
    throw new ApiError(0, "Murmur's backend isn't answering.");
  }
  let body: unknown = undefined;
  try {
    body = text ? JSON.parse(text) : undefined;
  } catch {
    /* not JSON */
  }
  if (!res.ok) {
    if (res.status === 401 && (body as { code?: string } | undefined)?.code === "app_key") onRefused();
    throw toApiError(res.status, body);
  }
  return body as T;
}

/** The backend's error answer. Its messages start in lower case; they're shown as sentences. */
export function toApiError(status: number, body: unknown): ApiError {
  const msg = (body as { error?: string } | null | undefined)?.error ?? `The backend answered ${status}.`;
  const said = plainError(msg.charAt(0).toUpperCase() + msg.slice(1));
  const error = new ApiError(status, said.text);
  error.raw = said.raw;
  return error;
}

/** A request that waits its turn and can be dropped (see `lib/asking.ts`). */
async function inTurn<T>(path: string, leave: AbortSignal, init?: RequestInit): Promise<T> {
  const done = await turn(leave);
  try {
    return await request<T>(path, { ...init, signal: leave });
  } finally {
    done();
  }
}

/** `leave` is for a lookup on sites outside, made for what's on screen now. */
export function get<T>(path: string, leave?: AbortSignal): Promise<T> {
  return leave ? inTurn<T>(path, leave) : request<T>(path);
}

function send<T>(method: "POST" | "PUT", path: string, body: unknown, leave?: AbortSignal): Promise<T> {
  const go = (b: unknown) => {
    const init = { method, headers: { "content-type": "application/json" }, body: JSON.stringify(b) };
    return leave ? inTurn<T>(path, leave, init) : request<T>(path, init);
  };
  // Playing doesn't wait; anything that keeps a song does.
  return holding() && !path.startsWith("/api/playback") ? settled(body).then(go) : go(body);
}

export function post<T>(path: string, body?: unknown, leave?: AbortSignal): Promise<T> {
  if (body === undefined) return request<T>(path, { method: "POST" });
  return send<T>("POST", path, body, leave);
}

export function put<T>(path: string, body: unknown): Promise<T> {
  return send<T>("PUT", path, body);
}

/** Sends raw bytes (a picture) as the whole body. */
export function putBytes<T>(path: string, body: Blob): Promise<T> {
  return request<T>(path, { method: "PUT", body });
}

/** Sends raw bytes (a dropped music file) as the whole body of a POST. */
export function postBytes<T>(path: string, body: Blob): Promise<T> {
  return request<T>(path, { method: "POST", body });
}

/** Fetches a file the backend serves; null when there isn't one. */
export async function getBlob(path: string): Promise<Blob | null> {
  try {
    const res = await fetch(url(path));
    return res.ok ? await res.blob() : null;
  } catch {
    return null;
  }
}

export function patch<T>(path: string, body: unknown): Promise<T> {
  return request<T>(path, {
    method: "PATCH",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  });
}

export function del<T = void>(path: string): Promise<T> {
  return request<T>(path, { method: "DELETE" });
}

/** Songs whose cover changed while the app runs (Look up metadata), so the
 * browser asks for the picture again instead of showing the one it kept. */
const coverVersions = new Map<number, number>();

export function bumpCover(trackId: number) {
  coverVersions.set(trackId, (coverVersions.get(trackId) ?? 0) + 1);
}

export function coverUrl(trackId: number): string {
  const v = coverVersions.get(trackId);
  return url(`/api/tracks/${trackId}/cover${v ? `?v=${v}` : ""}`);
}

/** A playlist's own picture, when the user chose one (`version` is the
 * summary's `picture` number, which changes with it). */
export function playlistPictureUrl(playlistId: number, version: number): string {
  return url(`/api/playlists/${playlistId}/picture?v=${version}`);
}

/** An auto playlist's own picture, the same way. */
export function autoPictureUrl(id: number, version: number): string {
  return url(`/api/autoplaylists/${id}/picture?v=${version}`);
}

/** The video id in a YouTube or YouTube Music link, if it is one. */
export function youtubeId(link: string): string | null {
  try {
    const u = new URL(link);
    const host = u.hostname.toLowerCase().replace(/^(www|m|music)\./, "");
    const id = host === "youtu.be" ? u.pathname.slice(1) : host === "youtube.com" ? u.searchParams.get("v") : null;
    return id && /^[A-Za-z0-9_-]{11}$/.test(id) ? id : null;
  } catch {
    return null;
  }
}

/**
 * A song's art for a list row: its own, or for a SoundCloud song without one
 * (SoundCloud's lists don't carry art), the backend's lookup, which sends the
 * picture on. Only rows that come into view load it.
 */
export function songArt(song: { cover_url: string | null; url: string }): string | null {
  if (song.cover_url) return song.cover_url;
  try {
    const host = new URL(song.url).hostname.toLowerCase();
    if (host === "soundcloud.com" || host.endsWith(".soundcloud.com")) {
      return url(`/api/search/cover?url=${encodeURIComponent(song.url)}`);
    }
    // A YouTube video's own thumbnail, by its id; mqdefault has no black
    // bars (hqdefault's look squashed in a square), like the backend's.
    const id = youtubeId(song.url);
    if (id) return `https://i.ytimg.com/vi/${id}/mqdefault.jpg`;
  } catch {
    /* not a link */
  }
  return null;
}

/**
 * Listens to a server-sent event stream and keeps listening through drops,
 * for example while the backend restarts. After a drop, `onReconnect` runs so
 * the caller can reload what it missed. Returns a function that stops it.
 */
export function listen<T>(
  path: string,
  event: string,
  onData: (data: T) => void,
  onReconnect?: () => void,
): () => void {
  return listenAll(path, { [event]: (d) => onData(d as T) }, onReconnect);
}

/** Like `listen`, for a stream that sends several kinds of events. */
export function listenAll(
  path: string,
  handlers: Record<string, (data: unknown) => void>,
  onReconnect?: () => void,
): () => void {
  let es: EventSource | null = null;
  let stopped = false;
  let lost = false;
  let retry: ReturnType<typeof setTimeout> | undefined;

  const open = () => {
    if (stopped) return;
    es = new EventSource(url(path));
    for (const [event, onData] of Object.entries(handlers)) {
      es.addEventListener(event, (e) => onData(JSON.parse((e as MessageEvent).data)));
    }
    es.onopen = () => {
      if (lost) {
        lost = false;
        onReconnect?.();
      }
    };
    es.onerror = () => {
      lost = true;
      // The browser retries on its own unless it gave up (CLOSED).
      if (es?.readyState === EventSource.CLOSED) {
        es.close();
        retry = setTimeout(open, 2000);
        // An event stream doesn't say why; a plain request does.
        if (key) get("/api/modules").catch(() => {});
      }
    };
  };
  open();
  return () => {
    stopped = true;
    clearTimeout(retry);
    es?.close();
  };
}
