// The checkboxes of "Add to playlist" (Playlists.checklist).
import { waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Library } from "./library.svelte";
import { Playlists } from "./playlists.svelte";
import { Undo } from "./undo.svelte";

const GYM = { id: 3, name: "Gym" };

/** Gym's songs, by library id, as the backend would hold them. */
let songs: number[] = [];
let posts: string[] = [];

beforeEach(() => {
  songs = [];
  posts = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const b = init?.body ? JSON.parse(String(init.body)) : {};
      if (init?.method === "POST") posts.push(url.slice(url.indexOf("/api/playlists") + 15));
      let body: unknown = {};
      if (url.includes("/membership")) {
        const ids = new URL(url, "http://x").searchParams.get("tracks")!.split(",").map(Number);
        body = { tracks: Object.fromEntries(ids.filter((i) => songs.includes(i)).map((i) => [i, [GYM]])) };
      } else if (url.endsWith("/3/tracks")) {
        const added = (b.track_ids as number[]).filter((i) => !songs.includes(i));
        songs.push(...added);
        body = { added: added.length, already: b.track_ids.length - added.length, added_ids: added, playlist: GYM };
      } else if (url.endsWith("/3/entries/remove")) {
        const gone = songs.filter((id) => b.entry_ids.includes(id + 100));
        songs = songs.filter((id) => !gone.includes(id));
        body = { removed: gone.length };
      } else if (url.endsWith("/3/entries/restore")) {
        for (const i of b.items as { track_id: number; position: number }[]) songs.splice(i.position, 0, i.track_id);
        body = { restored: b.items.length };
      } else if (url.endsWith("/api/playlists/3")) {
        body = { ...GYM, entries: songs.map((id) => ({ entry_id: id + 100, added_at: "", track: { id } })) };
      } else if (url.endsWith("/api/playlists")) {
        body = { playlists: [GYM] };
      }
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => vi.unstubAllGlobals());

async function setup() {
  const undo = new Undo();
  const playlists = new Playlists(new Library(false), undo);
  await playlists.load();
  return { playlists, undo };
}

describe("Add to playlist checkboxes", () => {
  it("ticks and unticks, and ticking again puts the song back where it was", async () => {
    songs = [1, 2, 3];
    const { playlists, undo } = await setup();
    const [gym] = playlists.checklist(async () => [], [2]);
    await waitFor(() => expect(gym.box!().state).toBe("on"));

    gym.run!();
    expect(gym.box!().state).toBe("off");
    await waitFor(() => expect(songs).toEqual([1, 3]));
    gym.run!();
    await waitFor(() => expect(songs).toEqual([1, 2, 3]));
    await waitFor(() => expect(gym.box!().state).toBe("on"));

    // Undo walks back through both.
    await undo.undo();
    expect(songs).toEqual([1, 3]);
    await undo.undo();
    expect(songs).toEqual([1, 2, 3]);
  });

  it("shows a dash for part of a selection and adds the rest first", async () => {
    songs = [1];
    const { playlists } = await setup();
    const [gym] = playlists.checklist(async () => [], [1, 2]);
    await waitFor(() => expect(gym.box!()).toEqual({ state: "some", text: "1 of 2" }));
    gym.run!();
    await waitFor(() => expect(songs).toEqual([1, 2]));
    expect(posts).toEqual(["3/tracks"]);
  });

  it("knows a streaming song once it's added, so it can be unticked", async () => {
    const { playlists } = await setup();
    const add = vi.fn(async () => {
      songs.push(9);
      return [9];
    });
    const [gym] = playlists.checklist(add, [null]);
    gym.run!();
    await waitFor(() => expect(songs).toEqual([9]));
    await waitFor(() => expect(gym.box!().state).toBe("on"));
    gym.run!();
    await waitFor(() => expect(songs).toEqual([]));
    expect(add).toHaveBeenCalledTimes(1);
  });

  it("just adds when it can't tell what's in a playlist", async () => {
    const { playlists } = await setup();
    const add = vi.fn(async () => []);
    const [gym] = playlists.checklist(add, []);
    expect(gym.box).toBeUndefined();
    expect(gym.stay).toBeUndefined();
    gym.run!();
    expect(add).toHaveBeenCalledOnce();
  });
});

describe("Add to playlist on a slow disk", () => {
  it("asks as the menu opens, and a box never flicks back while saving", async () => {
    const { playlists } = await setup();
    const [gym] = playlists.checklist(async () => [], [2]);
    const real = globalThis.fetch;
    // Answers about what's where now take a while.
    vi.stubGlobal("fetch", async (input: RequestInfo | URL, init?: RequestInit) => {
      const res = await real(input, init);
      if (String(input).includes("/membership")) await new Promise((r) => setTimeout(r, 20));
      return res;
    });
    const seen: string[] = [];
    gym.run!();
    for (let i = 0; i < 40; i++) {
      seen.push(gym.box!().state);
      await new Promise((r) => setTimeout(r, 2));
    }
    expect(new Set(seen)).toEqual(new Set(["on"]));
    expect(songs).toEqual([2]);
  });
});
