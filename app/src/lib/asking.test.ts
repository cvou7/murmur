import { afterEach, describe, expect, it, vi } from "vitest";
import { get } from "./api";
import { Asking, urgent } from "./asking";

/** A backend whose lookups never answer until dropped. */
function hanging() {
  const started: string[] = [];
  vi.stubGlobal("fetch", (path: string, init?: RequestInit) => {
    started.push(path);
    return new Promise<Response>((_, fail) => init?.signal?.addEventListener("abort", () => fail(new Error("aborted"))));
  });
  return started;
}

const settle = () => new Promise((r) => setTimeout(r, 0));

describe("lookups for the song on screen", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("run two at a time, and leaving drops the running and the waiting", async () => {
    const started = hanging();
    const leave = new AbortController();
    const all = [1, 2, 3, 4].map((n) => get(`/slow/${n}`, leave.signal).catch((e: Error) => e.name));
    await settle();
    expect(started).toEqual(["/slow/1", "/slow/2"]);
    leave.abort();
    expect(await Promise.all(all)).toEqual(["AbortError", "AbortError", "AbortError", "AbortError"]);
    expect(started).toHaveLength(2);
    // Both places are free again.
    const next = new AbortController();
    void get("/slow/5", next.signal).catch(() => {});
    await settle();
    expect(started).toContain("/slow/5");
    next.abort();
  });

  it("never make what's being watched, or an ordinary request, wait", async () => {
    const started = hanging();
    const leave = new AbortController();
    const watched = urgent();
    for (const n of [1, 2, 3]) void get(`/slow/${n}`, leave.signal).catch(() => {});
    void get("/lyrics", watched.signal).catch(() => {});
    void get("/local").catch(() => {});
    await settle();
    expect(started).toContain("/lyrics");
    expect(started).toContain("/local");
    expect(started).not.toContain("/slow/3");
    leave.abort();
    watched.abort();
  });

  it("go on while anyone still waits for them", async () => {
    const started = hanging();
    const first = new AbortController();
    const second = new AbortController();
    const asking = new Asking((stop) => get("/shared", stop), first.signal);
    const answers = [asking.join(first.signal), asking.join(second.signal)];
    answers.forEach((a) => a.catch(() => {}));
    await settle();
    first.abort();
    expect(asking.dropped).toBe(false);
    second.abort();
    expect(asking.dropped).toBe(true);
    expect(started).toEqual(["/shared"]);
  });

  it("are kept by a page that opened on them, which doesn't wait a turn", async () => {
    const started = hanging();
    const leave = new AbortController();
    for (const n of [1, 2]) void get(`/slow/${n}`, leave.signal).catch(() => {});
    const asking = new Asking((stop) => get("/shared", stop), leave.signal);
    asking.join(leave.signal).catch(() => {});
    await settle();
    expect(started).not.toContain("/shared");
    asking.join().catch(() => {});
    await settle();
    expect(started).toContain("/shared");
    leave.abort();
    expect(asking.dropped).toBe(false);
  });
});
