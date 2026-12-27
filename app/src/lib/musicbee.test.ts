import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as mb from "./musicbee";

const PREVIEW: mb.Preview = {
  xml: "D:\\Music\\iTunes Music Library.xml",
  playlists_dir: "D:\\Music\\Playlists",
  songs: 3,
  matched: 2,
  not_found: ["D:\\Gone.mp3"],
  not_found_count: 1,
  ratings: [
    { track_id: 1, rating: 9 },
    { track_id: 2, rating: 6 },
  ],
  counts: [{ track_id: 1, plays: 12, skips: 1, last_played: null }],
  dates: [{ track_id: 1, date_added: "2021-03-04T05:06:07Z" }],
  playlists: [
    { name: "Gym", folder: null, track_ids: [2, 1], missing: 1, file: "Gym.m3u" },
    { name: "Chill", folder: "Moods", track_ids: [2], missing: 0, file: "Moods/Chill.m3u" },
    { name: "Empty", folder: null, track_ids: [], missing: 3, file: "Empty.m3u" },
    { name: "favourites", folder: null, track_ids: [1], missing: 0, file: "favourites.m3u" },
  ],
  auto_playlists: ["Top rated.xautopf"],
  problems: [],
};

const ON: mb.Modules = { ratings: true, playlists: true, playback: true };

let calls: { method: string; url: string; body: unknown }[] = [];
let failOn: string | null = null;
let nextId = 100;

beforeEach(() => {
  calls = [];
  failOn = null;
  nextId = 100;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, url, body });
      const json = (v: unknown, status = 200) => new Response(JSON.stringify(v), { status });
      if (failOn && url.endsWith(failOn)) return json({ error: "nope" }, 500);
      if (url === "/api/ratings") return json({ ratings: [{ track_id: 1, rating: 9, counts: true }] });
      if (url === "/api/playlists" || url === "/api/playlists/folders")
        return json({ id: nextId++, name: body.name, folder_id: null }, 201);
      if (url === "/api/musicbee/imports") return json({ id: 1, imported_at: "x", undone_at: null, record: body }, 201);
      return json({});
    }),
  );
});

afterEach(() => vi.unstubAllGlobals());

describe("MusicBee import", () => {
  it("leaves Murmur's own ratings and same-named playlists alone", () => {
    const p = mb.plan(PREVIEW, new Set([2]), new Set(["Favourites"]));
    expect(p.ratings).toEqual([{ track_id: 1, rating: 9 }]);
    expect(p.kept).toBe(1);
    expect(p.playlists.map((l) => l.name)).toEqual(["Gym", "Chill"]);
    expect(p.sameName).toEqual(["favourites"]);
  });

  it("says stars the way MusicBee shows them", () => {
    expect(mb.stars(9)).toBe("4½★");
    expect(mb.stars(10)).toBe("5★");
    expect(mb.stars(1)).toBe("½★");
  });

  it("saves each part through its own module, then records it", async () => {
    const pl = mb.plan(PREVIEW, new Set(), new Set());
    const all = { ratings: true, counts: true, dates: true, playlists: true };
    const imp = await mb.run(PREVIEW, pl, all, ON);
    const urls = calls.map((c) => `${c.method} ${c.url}`);
    expect(urls[0]).toBe("POST /api/ratings/each");
    expect(urls).toContain("POST /api/playback/plays/imported");
    expect(urls).toContain("POST /api/playlists/folders");
    expect(urls.at(-1)).toBe("POST /api/musicbee/imports");
    const added = calls.filter((c) => c.url.endsWith("/tracks")).map((c) => c.body);
    expect(added).toEqual([{ track_ids: [2, 1] }, { track_ids: [2] }, { track_ids: [1] }]);
    expect(imp.record.playlist_ids.length).toBe(3);
    expect(imp.record.folder_ids.length).toBe(1);
    expect(imp.record.dates).toEqual(PREVIEW.dates);
  });

  it("takes back what it saved when a step fails", async () => {
    failOn = "/api/musicbee/imports";
    const pl = mb.plan(PREVIEW, new Set(), new Set());
    await expect(mb.run(PREVIEW, pl, { ratings: true, counts: true, dates: true, playlists: true }, ON)).rejects.toThrow();
    const urls = calls.map((c) => `${c.method} ${c.url}`);
    expect(urls).toContain("POST /api/playback/plays/imported/remove");
    expect(urls.filter((u) => u.startsWith("DELETE /api/playlists/")).length).toBe(4);
    const cleared = calls.find((c) => c.url === "/api/ratings" && c.method === "POST");
    expect(cleared?.body).toEqual({ track_ids: [1, 2], rating: null });
  });

  it("undo keeps ratings changed since", async () => {
    const imp: mb.Import = {
      id: 4,
      imported_at: "x",
      undone_at: null,
      record: {
        ratings: [
          { track_id: 1, rating: 9 },
          { track_id: 2, rating: 6 },
        ],
        playlist_ids: [7],
        folder_ids: [],
        counts: false,
        dates: [],
      },
    };
    await mb.undo(imp, ON);
    const cleared = calls.find((c) => c.url === "/api/ratings" && c.method === "POST");
    // Song 2 isn't 6 any more (the fake has no rating for it): it stays.
    expect(cleared?.body).toEqual({ track_ids: [1], rating: null });
    expect(calls.some((c) => c.method === "DELETE" && c.url === "/api/playlists/7")).toBe(true);
    expect(calls.at(-1)?.url).toBe("/api/musicbee/imports/4/undo");
  });
});
