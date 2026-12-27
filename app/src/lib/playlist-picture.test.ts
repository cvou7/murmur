// a playlist's own picture, through the store.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Playlists } from "./playlists.svelte";
import { Undo } from "./undo.svelte";
import type { Library } from "./library.svelte";
import type { PlaylistSummary } from "./types";

vi.mock("./picture", () => ({ preparePicture: async (b: Blob) => b }));

const summary = (picture: number | null): PlaylistSummary => ({
  id: 3,
  name: "Gym",
  description: null,
  folder_id: null,
  track_count: 0,
  downloaded_count: 0,
  duration: 0,
  covers: [],
  picture,
  created_at: "",
  updated_at: "",
});

let calls: { method: string; url: string; body: unknown }[] = [];
let picture: number | null = null;

beforeEach(() => {
  calls = [];
  picture = null;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      calls.push({ method, url, body: init?.body });
      if (url.includes("/api/playlists/3/picture")) {
        if (method === "GET") return picture == null ? new Response("{}", { status: 404 }) : new Response(new Uint8Array([1, 2, 3]), { headers: { "Content-Type": "image/jpeg" } });
        picture = method === "PUT" ? (picture ?? 0) + 1 : null;
        return new Response(JSON.stringify(summary(picture)), { status: 200, headers: { "Content-Type": "application/json" } });
      }
      return new Response(JSON.stringify({ playlists: [summary(picture)], folders: [] }), { status: 200, headers: { "Content-Type": "application/json" } });
    }),
  );
});

afterEach(() => vi.unstubAllGlobals());

function store() {
  const undo = new Undo();
  const p = new Playlists({ say() {}, notice: null } as unknown as Library, undo);
  p.list = [summary(null)];
  return { p, undo };
}

describe("a playlist's own picture", () => {
  it("is sent as the body of the request and shows in the list", async () => {
    const { p } = store();
    const file = new Blob(["png"], { type: "image/png" });
    const r = await p.setPicture(3, file);
    expect(r?.picture).toBe(1);
    expect(calls.find((c) => c.method === "PUT")?.body).toBe(file);
    expect(p.list[0].picture).toBe(1);
  });

  it("goes back to the cover from the songs", async () => {
    const { p } = store();
    await p.setPicture(3, new Blob(["x"]));
    const r = await p.clearPicture(3);
    expect(r?.picture).toBeNull();
    expect(calls.some((c) => c.method === "DELETE")).toBe(true);
    expect(p.list[0].picture).toBeNull();
  });

  it("undo puts the old picture back, or removes a new one", async () => {
    const { p, undo } = store();
    await p.setPicture(3, new Blob(["first"]));
    await undo.undo();
    expect(picture).toBeNull();
    await p.setPicture(3, new Blob(["first"]));
    calls = [];
    await p.setPicture(3, new Blob(["second"]));
    // The old one was fetched first, so undo can send it back.
    expect(calls.map((c) => c.method).slice(0, 2)).toEqual(["GET", "PUT"]);
    calls = [];
    await undo.undo();
    expect(calls.some((c) => c.method === "PUT")).toBe(true);
  });
});
