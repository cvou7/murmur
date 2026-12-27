import { beforeEach, describe, expect, it, vi } from "vitest";
import * as lf from "./lastfm";

const item = (i: number, match: lf.HistoryItem["match"] = "matched"): lf.HistoryItem => ({
  uts: 1_700_000_000 + i,
  played_at: "2023-11-14T22:13:20Z",
  artist: "A",
  title: `T${i}`,
  album: null,
  track_id: match === "matched" ? i : null,
  match,
});

let calls: { method: string; url: string; body: any }[] = [];
let total = 2500;
let failPlaysAt: number | null = null;
let sent = 0;

beforeEach(() => {
  calls = [];
  total = 2500;
  failPlaysAt = null;
  sent = 0;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, url, body });
      const json = (v: unknown, status = 200) => new Response(JSON.stringify(v), { status });
      if (url.startsWith("/api/lastfm/import/history")) {
        const q = new URL(url, "http://x").searchParams;
        const off = Number(q.get("offset"));
        const lim = Number(q.get("limit"));
        const n = Math.max(0, Math.min(lim, total - off));
        return json({ items: Array.from({ length: n }, (_, i) => item(off + i, (off + i) % 5 === 0 ? "unmatched" : "matched")), total });
      }
      if (url === "/api/playback/plays/imported/plays") {
        if (!body.dry_run && failPlaysAt != null && ++sent === failPlaysAt) return json({ error: "disk full" }, 500);
        const un = body.items.filter((i: any) => i.track_id == null).length;
        return json({ added: body.items.length, unmatched: un, in_own_log: 1, already_imported: 0, songs_with_other_totals: 0 });
      }
      if (url === "/api/lastfm/import/record") return json({ last_import: { id: 1, imported_at: "x", undone_at: null, ...body } });
      return json({});
    }),
  );
});

describe("importing Last.fm history", () => {
  it("previews in pieces without saving, and adds the pieces up", async () => {
    const seen: number[] = [];
    const o = await lf.preview("lastfm", (done) => seen.push(done));
    expect(o).toMatchObject({ added: 2500, unmatched: 500, in_own_log: 3 });
    const sends = calls.filter((c) => c.url === "/api/playback/plays/imported/plays");
    expect(sends).toHaveLength(3);
    expect(sends.every((c) => c.body.dry_run === true && c.body.source === "lastfm")).toBe(true);
    expect(sends[0].body.items).toHaveLength(1000);
    expect(seen).toEqual([1000, 2000, 2500]);
  });

  it("sends the match with each play, and none for plays that didn't match", async () => {
    total = 5;
    await lf.preview("lastfm");
    const items = calls.find((c) => c.url === "/api/playback/plays/imported/plays")!.body.items;
    expect(items[0]).toEqual({ played_at: "2023-11-14T22:13:20Z", track_id: null, artist: "A", title: "T0", album: null });
    expect(items[1].track_id).toBe(1);
  });

  it("saves, then records what it did", async () => {
    const r = await lf.run("lastfm", false);
    const saved = calls.filter((c) => c.url === "/api/playback/plays/imported/plays");
    expect(saved.every((c) => c.body.dry_run === false)).toBe(true);
    const rec = calls.find((c) => c.url === "/api/lastfm/import/record")!;
    expect(rec.body).toEqual({ added: 2500, unmatched: 500, in_own_log: 3 });
    expect(r.added).toBe(2500);
  });

  it("takes back a half-done import, so nothing is half saved", async () => {
    failPlaysAt = 2;
    await expect(lf.run("lastfm", false)).rejects.toThrow("Disk full");
    const last = calls[calls.length - 1];
    expect(last.url).toBe("/api/playback/plays/imported/plays/remove");
    expect(calls.some((c) => c.url === "/api/lastfm/import/record")).toBe(false);
  });

  it("leaves an earlier import alone when a later one fails", async () => {
    failPlaysAt = 2;
    await expect(lf.run("lastfm", true)).rejects.toThrow();
    expect(calls.some((c) => c.url.endsWith("/remove"))).toBe(false);
  });

  it("undoes by removing the plays, then marking it undone", async () => {
    await lf.undo("lastfm");
    expect(calls.map((c) => c.url)).toEqual(["/api/playback/plays/imported/plays/remove", "/api/lastfm/import/undo"]);
    expect(calls[0].body).toEqual({ source: "lastfm" });
  });
});
