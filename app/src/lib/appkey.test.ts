// The key the app and the backend share: every request carries it, and only
// the half that may read is ever in an address.

import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { coverUrl, del, get, listen, openSocket, post, postBytes, setBaseUrl, setKey, url, whenRefused } from "./api";

const KEY = "0123456789abcdef".repeat(4);
const HALF = KEY.slice(0, 32);
const BASE = "http://127.0.0.1:8643";

let answer: () => Response;
const fetched = vi.fn(async (_url: string, _init?: RequestInit) => answer());

beforeEach(() => {
  setBaseUrl(BASE);
  setKey(KEY);
  answer = () => new Response("{}", { status: 200 });
  vi.stubGlobal("fetch", fetched);
  fetched.mockClear();
});
afterEach(() => {
  setBaseUrl("");
  setKey("");
  whenRefused(() => {});
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

it("addresses carry the half that may only read", async () => {
  expect(url("/api/x")).toBe(`${BASE}/api/x?murmur_key=${HALF}`);
  expect(url("/api/x?v=1")).toBe(`${BASE}/api/x?v=1&murmur_key=${HALF}`);
  expect(coverUrl(5)).toContain(`murmur_key=${HALF}`);
  await get("/api/x");
  // No header: the browser would ask first, doubling every read.
  expect(fetched).toHaveBeenCalledWith(`${BASE}/api/x?murmur_key=${HALF}`, undefined);
});

it("changes send the whole key in a header, never in the address", async () => {
  await post("/api/a", { b: 1 });
  await post("/api/a");
  await postBytes("/api/a", new Blob(["x"]));
  await del("/api/a");
  expect(fetched).toHaveBeenCalledTimes(4);
  for (const [at, init] of fetched.mock.calls) {
    expect(at).toBe(`${BASE}/api/a`);
    expect(init?.headers).toMatchObject({ "x-murmur-key": KEY });
  }
  expect(fetched.mock.calls[0][1]?.headers).toMatchObject({ "content-type": "application/json" });
});

it("a socket sends the key with its protocols", () => {
  const made: unknown[][] = [];
  vi.stubGlobal(
    "WebSocket",
    class {
      constructor(...args: unknown[]) {
        made.push(args);
      }
    },
  );
  openSocket("/api/playback/commands");
  expect(made).toEqual([["ws://127.0.0.1:8643/api/playback/commands", ["murmur", `murmur-key.${KEY}`]]]);
});

it("says so when the key isn't taken, and only then", async () => {
  const refused = vi.fn();
  whenRefused(refused);
  answer = () => new Response(JSON.stringify({ error: "no", code: "other" }), { status: 401 });
  await expect(get("/api/x")).rejects.toMatchObject({ status: 401 });
  expect(refused).not.toHaveBeenCalled();
  answer = () => new Response(JSON.stringify({ error: "no", code: "app_key" }), { status: 401 });
  await expect(get("/api/x")).rejects.toMatchObject({ status: 401 });
  expect(refused).toHaveBeenCalledTimes(1);
});

it("an event stream that's refused finds out through a plain request", async () => {
  vi.useFakeTimers();
  const refused = vi.fn();
  whenRefused(refused);
  answer = () => new Response(JSON.stringify({ code: "app_key" }), { status: 401 });
  let last: { url: string; readyState: number; onerror: () => void } | undefined;
  vi.stubGlobal(
    "EventSource",
    class {
      static CLOSED = 2;
      readyState = 2;
      onerror = () => {};
      constructor(public url: string) {
        last = this;
      }
      addEventListener() {}
      close() {}
    },
  );
  const stop = listen("/api/x/events", "e", () => {});
  expect(last?.url).toContain(`murmur_key=${HALF}`);
  last?.onerror();
  await vi.advanceTimersByTimeAsync(10);
  expect(refused).toHaveBeenCalledTimes(1);
  stop();
});
