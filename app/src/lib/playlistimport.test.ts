import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as pi from "./playlistimport";
import type { SearchResult } from "./types";

const lib = (id: number, title: string, downloaded = true): pi.LibSong => ({
  track_id: id,
  title,
  artist: "A",
  duration: 100,
  downloaded,
});

function item(i: number, over: Partial<pi.Item> = {}): pi.Item {
  return {
    index: i,
    title: `Song ${i}`,
    artists: ["A"],
    artist: "A",
    album: null,
    duration: 100,
    cover: null,
    stream: null,
    unavailable: false,
    protected: false,
    library: { kind: "none" },
    ...over,
  };
}

const REVIEW = (items: pi.Item[]): pi.Review => ({
  link: { site: "spotify", kind: "playlist", url: "https://open.spotify.com/playlist/37i9dQZF1DX0XUsuxWHRQd" },
  site_name: "Spotify",
  title: "Rap",
  owner: "someone",
  cover: null,
  total: null,
  notice: null,
  items,
});

const result = (url: string, title: string, over: Partial<SearchResult> = {}): SearchResult => ({
  url,
  source_id: url,
  title,
  artist: "A",
  album: null,
  duration: 100,
  cover_url: null,
  library: null,
  artist_page: null,
  plays: null,
  track_number: null,
  ...over,
});

let calls: { method: string; url: string; body: unknown }[] = [];
let ytm: SearchResult[] = [];
let sc: SearchResult[] = [];
let judged: { exact: number | null; close: number[] }[] = [];

beforeEach(() => {
  calls = [];
  ytm = [];
  sc = [];
  judged = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, url, body });
      const json = (v: unknown, status = 200) => new Response(JSON.stringify(v), { status });
      if (url.startsWith("/api/search?source=songs")) return json({ results: ytm });
      if (url.startsWith("/api/search?source=soundcloud")) return json({ results: sc });
      if (url === "/api/playlist_import/song")
        return json(result("https://www.youtube.com/watch?v=fffffffffff", "asaco nasu - 魔法の庭", { duration: 201 }));
      if (url === "/api/playlist_import/judge") return json(judged.shift() ?? { exact: null, close: [] });
      if (url === "/api/playlists" && method === "POST") return json({ id: 50, name: body.name }, 201);
      if (url === "/api/playlist_import/imports") return json({ id: 1, imported_at: "x", undone_at: null, record: body }, 201);
      if (url.startsWith("/api/playlists/membership")) return json({ tracks: { "8": [{ id: 3, name: "Gym" }] } });
      if (method === "DELETE" && url === "/api/tracks/9?undo_add=true") return new Response(null, { status: 204 });
      return json({});
    }),
  );
});

afterEach(() => vi.unstubAllGlobals());

describe("playlist import review", () => {
  it("takes library matches and own streams as they are, and looks up the rest", () => {
    const own = { url: "https://www.youtube.com/watch?v=aaaaaaaaaaa", source: "youtube", source_id: "aaaaaaaaaaa" };
    const rows = pi.firstRows(
      REVIEW([
        item(0, { library: { kind: "matched", song: lib(1, "Song 0") } }),
        item(1, { stream: own }),
        item(2),
        item(3, { library: { kind: "choose", options: [lib(2, "Song 3"), lib(3, "Song 3", false)] } }),
        item(4, { unavailable: true, title: "[Private video]" }),
        item(5, { stream: { ...own, source: "soundcloud", url: "https://soundcloud.com/a/b" }, protected: true }),
      ]),
      true,
    );
    expect(rows.map(pi.status)).toEqual(["library", "youtube", "finding", "finding", "missing", "finding"]);
    // Search off: nothing to look up, so those wait for the user.
    const off = pi.firstRows(REVIEW([item(2)]), false);
    expect(pi.status(off[0])).toBe("missing");
  });

  it("an exact YouTube Music result is the choice; otherwise close results are offered", async () => {
    const rows = pi.firstRows(REVIEW([item(0), item(1)]), true);
    ytm = [result("https://www.youtube.com/watch?v=bbbbbbbbbbb", "Song 0")];
    judged = [{ exact: 0, close: [] }];
    await pi.find(rows[0]);
    expect(pi.status(rows[0])).toBe("youtube");
    // Only YouTube Music was asked: an exact match ends the lookup.
    expect(calls.filter((c) => c.url.startsWith("/api/search")).length).toBe(1);

    calls = [];
    ytm = [result("https://www.youtube.com/watch?v=ccccccccccc", "Song 1 (Remix)")];
    sc = [result("https://soundcloud.com/x/song-1", "Song 1", { duration: 140 })];
    judged = [
      { exact: null, close: [0] },
      { exact: null, close: [0] },
    ];
    await pi.find(rows[1]);
    expect(pi.status(rows[1])).toBe("pick");
    expect(rows[1].options.map((o) => (o.kind === "stream" ? o.site : o.kind))).toEqual(["youtube", "soundcloud"]);
    expect(pi.counts(rows)).toEqual({ matched: 1, pick: 1, missing: 0, skip: 0, finding: 0 });
  });

  it("never offers a protected SoundCloud song again", async () => {
    const url = "https://soundcloud.com/a/b";
    const rows = pi.firstRows(REVIEW([item(0, { stream: { url, source: "soundcloud", source_id: "1" }, protected: true })]), true);
    sc = [result(url, "Song 0")];
    await pi.find(rows[0]);
    const judgedBodies = calls.filter((c) => c.url === "/api/playlist_import/judge");
    expect(judgedBodies.length).toBe(0);
    expect(pi.status(rows[0])).toBe("missing");
  });

  it("a pasted link is the user's own match", async () => {
    const rows = pi.firstRows(REVIEW([item(0, { title: "Mahouno Niwa", artists: ["Asako Nasu"] })]), false);
    await pi.useLink(rows[0], " https://youtu.be/fffffffffff ");
    expect(calls.at(-1)?.body).toEqual({ url: "https://youtu.be/fffffffffff" });
    expect(pi.status(rows[0])).toBe("youtube");
    expect(rows[0].choice).toMatchObject({ kind: "stream", manual: true });
  });

  it("searching with other words offers every top result", async () => {
    const rows = pi.firstRows(REVIEW([item(0)]), true);
    ytm = [result("https://www.youtube.com/watch?v=g1", "Other"), result("https://www.youtube.com/watch?v=g2", "Else")];
    judged = [{ exact: null, close: [] }];
    await pi.find(rows[0], "my words", { all: true });
    expect(rows[0].options.length).toBe(2);
    expect(pi.status(rows[0])).toBe("pick");
  });

  it("names a new playlist so it doesn't clash", () => {
    expect(pi.freeName("Rap", ["rap", "Rap (2)"])).toBe("Rap (3)");
    expect(pi.freeName(" ", [])).toBe("Imported playlist");
  });
});

describe("saving and undo", () => {
  it("adds new songs through the library once, keeps the order, lists what's left out", async () => {
    const rows = pi.firstRows(
      REVIEW([item(0, { library: { kind: "matched", song: lib(7, "Song 0") } }), item(1), item(2), item(3)]),
      true,
    );
    const s1 = result("https://www.youtube.com/watch?v=ddddddddddd", "Song 1");
    rows[1].choice = { kind: "stream", site: "youtube", song: s1 };
    rows[1].finding = false;
    rows[2].choice = { kind: "stream", site: "youtube", song: s1 }; // the same song twice
    rows[2].finding = false;
    rows[3].finding = false; // not found
    const addMany = vi.fn(async (songs: SearchResult[]) => songs.map(() => ({ id: 9 })));
    const imp = await pi.save(REVIEW([]), rows, "Rap", { addMany, playlistNames: () => ["Rap"] });
    expect(addMany).toHaveBeenCalledTimes(1);
    expect(addMany.mock.calls[0][0].length).toBe(1);
    const made = calls.find((c) => c.url === "/api/playlists" && c.method === "POST");
    expect((made?.body as { name: string }).name).toBe("Rap (2)");
    const tracks = calls.find((c) => c.url === "/api/playlists/50/tracks");
    expect(tracks?.body).toEqual({ track_ids: [7, 9, 9] });
    expect(imp.record.added_track_ids).toEqual([9]);
    expect(imp.record.left_out).toMatchObject([{ index: 3, title: "Song 3", artist: "A", skipped: false }]);
  });

  it("undo removes the playlist and only the entries in no other playlist", async () => {
    await pi.undo({
      id: 4,
      imported_at: "x",
      undone_at: null,
      record: { link: "l", site: "Spotify", name: "Rap", playlist_id: 50, added_track_ids: [8, 9], songs: 2, left_out: [], placed: [] },
    });
    const dels = calls.filter((c) => c.method === "DELETE").map((c) => c.url);
    expect(dels).toEqual(["/api/playlists/50", "/api/tracks/9?undo_add=true"]);
    expect(calls.at(-1)?.url).toBe("/api/playlist_import/imports/4/undo");
  });
});
