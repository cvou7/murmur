// The player's buttons, on a connection of their own.
//
// A browser keeps at most six requests to one address open and lines up the
// rest. An artist page or the Now Playing panel can fill those for seconds
// while it waits for slow sites, and a click on a song would wait in that
// line with the old song playing on. A WebSocket isn't part of it.

import { ApiError, openSocket, post, toApiError } from "./api";

const REOPEN_MS = 2000;

export class Commands {
  #socket: WebSocket | null = null;
  #stopped = true;
  #retry: ReturnType<typeof setTimeout> | undefined;
  #next = 1;
  #waiting = new Map<number, { done: () => void; failed: (e: ApiError) => void }>();

  /** `base`: the API path the commands are under, such as `/api/playback`. */
  constructor(private base: string) {}

  start() {
    this.#stopped = false;
    this.#open();
  }

  stop() {
    this.#stopped = true;
    clearTimeout(this.#retry);
    this.#socket?.close();
    this.#socket = null;
  }

  #open() {
    if (this.#stopped || typeof WebSocket === "undefined") return;
    let socket: WebSocket;
    try {
      socket = openSocket(`${this.base}/commands`);
    } catch {
      return; // Plain requests do.
    }
    this.#socket = socket;
    socket.onmessage = (e) => {
      const { id, status, body } = JSON.parse(e.data as string) as { id: number; status: number; body: unknown };
      const w = this.#waiting.get(id);
      this.#waiting.delete(id);
      if (status < 400) w?.done();
      else w?.failed(toApiError(status, body));
    };
    socket.onclose = () => {
      if (this.#socket !== socket && !this.#stopped) return;
      for (const w of this.#waiting.values()) w.failed(new ApiError(0, "Murmur's backend isn't answering."));
      this.#waiting.clear();
      if (!this.#stopped) this.#retry = setTimeout(() => this.#open(), REOPEN_MS);
    };
  }

  /** Runs one; they're taken in the order they're sent. */
  send(path: string, body?: unknown): Promise<void> {
    const socket = this.#socket;
    // Still connecting, or the backend is older: as a plain request.
    if (socket?.readyState !== 1) return post<void>(`${this.base}${path}`, body);
    const id = this.#next++;
    return new Promise((done, failed) => {
      this.#waiting.set(id, { done, failed });
      socket.send(JSON.stringify({ id, path, body: body ?? null }));
    });
  }
}
