import { beforeEach, describe, expect, it, vi } from "vitest";

const calls: { method: string; path: string }[] = [];
vi.mock("./api", async (orig) => {
  const real = await orig<typeof import("./api")>();
  let n = 100;
  return {
    ...real,
    del: vi.fn(async (path: string) => {
      calls.push({ method: "DELETE", path });
      return { undo: ++n, recycled: path.includes("recycle_file") };
    }),
    post: vi.fn(async (path: string) => {
      calls.push({ method: "POST", path });
      // The first binned file was emptied from the Recycle Bin meanwhile.
      return { file_back: path.endsWith("/201") ? false : path.includes("/20") ? true : null };
    }),
  };
});

import { Library } from "./library.svelte";
import { Undo } from "./undo.svelte";

describe("removing songs from the library", () => {
  beforeEach(() => void calls.splice(0));

  it("is one undo step that restores every song and reloads what hangs on them", async () => {
    const lib = new Library(false);
    const undo = new Undo();
    lib.undo = undo;
    let reloaded = 0;
    lib.onRestored(() => reloaded++);
    await lib.removeMany([1, 2, 3], true);
    expect(calls.filter((c) => c.method === "DELETE").map((c) => c.path)).toEqual([
      "/api/tracks/1?keep_file=true",
      "/api/tracks/2?keep_file=true",
      "/api/tracks/3?keep_file=true",
    ]);
    expect(undo.toast?.text).toBe("Removed 3 songs from the library");
    await undo.undo();
    expect(calls.filter((c) => c.method === "POST").map((c) => c.path)).toEqual([
      "/api/tracks/restore/103",
      "/api/tracks/restore/102",
      "/api/tracks/restore/101",
    ]);
    expect(reloaded).toBe(1);
  });

  it("can send their files to the Recycle Bin, after the player lets go, and Undo says which didn't come back", async () => {
    const lib = new Library(false);
    const undo = new Undo();
    lib.undo = undo;
    const released: number[][] = [];
    lib.releaseFiles = async (ids) => void released.push(ids);
    const api = await import("./api");
    let n = 200;
    vi.mocked(api.del).mockImplementation(async (path: string) => {
      calls.push({ method: "DELETE", path });
      return { undo: ++n, recycled: true };
    });
    await lib.removeMany([7, 8], false, true);
    expect(released).toEqual([[7, 8]]);
    expect(calls.map((c) => c.path)).toEqual(["/api/tracks/7?recycle_file=true", "/api/tracks/8?recycle_file=true"]);
    expect(undo.toast?.text).toBe("Removed 2 songs; 2 files went to the Recycle Bin");
    await undo.undo();
    expect(lib.notice).toBe(
      "The songs are back, but 1 file wasn't in the Recycle Bin any more. Those songs play from their links if they have one.",
    );
  });
});
