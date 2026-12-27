import { afterEach, describe, expect, it, vi } from "vitest";
import { Player } from "./player.svelte";

const song = (uid: number) => ({ uid, kind: "track", track_id: uid, title: `Song ${uid}`, artist: null, cover_url: null, duration: 100 });
const view = (uid: number, position: number, fade: number | null) =>
  ({ current: song(uid), position, duration: 100, playing: false, volume: 50, speed: 1, fade }) as any;

afterEach(() => vi.unstubAllGlobals());

describe("seeking while one song fades into the next", () => {
  it("stays with the song going out until the fade is over", async () => {
    const sent: any[] = [];
    let state: any;
    vi.stubGlobal(
      "fetch",
      vi.fn(async (_: RequestInfo | URL, init?: RequestInit) => {
        if (init?.body) sent.push(JSON.parse(String(init.body)));
        return init?.body ? new Response(null, { status: 204 }) : new Response(JSON.stringify(state));
      }),
    );
    const player = new Player();
    // What the backend says now.
    const update = async (v: any) => {
      state = { ...v, queue: [] };
      await player.load();
    };
    await update(view(1, 97, null));
    await update(view(2, 0, 4));
    expect(player.seekSong?.uid).toBe(1);
    expect(player.seekPosition()).toBeCloseTo(97, 0);
    await player.seekShown(40);
    expect(sent.at(-1)).toEqual({ position: 40, uid: 1 });
    // Keys go by the same bar.
    await player.seekBy(5);
    expect(sent.at(-1).uid).toBe(1);
    // Lyrics are the new song's, and seek in it.
    await player.seek(12);
    expect(sent.at(-1)).toEqual({ position: 12 });
    await update(view(2, 4, null));
    expect(player.seekSong?.uid).toBe(2);
    await player.seekShown(30);
    expect(sent.at(-1)).toEqual({ position: 30 });
  });
});
