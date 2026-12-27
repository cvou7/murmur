import { beforeEach, describe, expect, it, vi } from "vitest";
import { Scrobbling } from "./scrobbling.svelte";
import type { Library } from "./library.svelte";

type St = { connected: boolean; scrobble: boolean };
let services: Record<string, St>;
let calls: { method: string; url: string; body: any }[] = [];
const library = { say: vi.fn() } as unknown as Library;

beforeEach(() => {
  services = { lastfm: { connected: false, scrobble: true }, listenbrainz: { connected: true, scrobble: true } };
  calls = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method: init?.method ?? "GET", url, body });
      const svc = url.split("/")[2];
      if (url.endsWith("/settings")) services[svc].scrobble = body.scrobble;
      return new Response(JSON.stringify(services[svc]), { status: 200 });
    }),
  );
});

describe("the player bar's scrobbling switch", () => {
  it("is for the connected services only, and on while any scrobbles", async () => {
    const s = new Scrobbling(["lastfm", "listenbrainz"], library);
    await s.load();
    expect(s.connected).toEqual(["listenbrainz"]);
    expect(s.on).toBe(true);
  });

  it("pauses and resumes the connected services and tells Settings", async () => {
    const s = new Scrobbling(["lastfm", "listenbrainz"], library);
    await s.load();
    await s.toggle();
    expect(calls.filter((c) => c.method === "PUT").map((c) => [c.url, c.body])).toEqual([["/api/listenbrainz/settings", { scrobble: false }]]);
    expect(s.on).toBe(false);
    expect(s.version).toBe(1);
    // Last.fm connects later, still on from before: any service on counts as on.
    services.lastfm.connected = true;
    await s.load();
    expect(s.on).toBe(true);
    await s.toggle();
    expect([services.listenbrainz.scrobble, services.lastfm.scrobble]).toEqual([false, false]);
    expect(s.on).toBe(false);
    await s.toggle();
    expect([services.listenbrainz.scrobble, services.lastfm.scrobble]).toEqual([true, true]);
    expect(s.version).toBe(3);
  });

  it("is off with nothing connected", async () => {
    services.listenbrainz.connected = false;
    const s = new Scrobbling(["lastfm", "listenbrainz"], library);
    await s.load();
    expect(s.connected).toEqual([]);
    expect(s.on).toBe(false);
  });
});
