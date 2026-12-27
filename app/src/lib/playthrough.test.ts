import { describe, expect, it, vi } from "vitest";
import { get } from "./api";
import type { Player } from "./player.svelte";
import { playThrough } from "./sitecopy";

vi.mock("./api", async (original) => ({ ...(await original<typeof import("./api")>()), get: vi.fn() }));

const song = (n: number, unavailable = false) => ({ url: `u${n}`, title: `t${n}`, artist: "a", unavailable });

function fake() {
  const sent: string[][] = [];
  let current = true;
  const player = {
    picking: () => () => current,
    playStart: (items: { url: string }[]) => {
      sent.push(items.map((i) => i.url));
      return {
        add: async (rest: { url: string }[]) => {
          if (current) sent.push(rest.map((i) => i.url));
          return current;
        },
      };
    },
  };
  return { player: player as unknown as Player, sent, pickElse: () => (current = false) };
}

const ref = { site: "youtube" as const, id: "PL1" };

describe("playing a long online playlist", () => {
  it("plays the first page before the next is read, then adds the rest", async () => {
    const f = fake();
    vi.mocked(get).mockImplementation(async (path: string) => {
      expect(f.sent.length).toBeGreaterThan(path.endsWith("offset=0") ? -1 : 0);
      return path.endsWith("offset=0")
        ? { tracks: [song(1), song(2, true)], more: true }
        : { tracks: [song(3)], more: false };
    });
    await playThrough(f.player, ref);
    expect(f.sent).toEqual([["u1"], ["u3"]]);
    expect(vi.mocked(get).mock.calls[1][0]).toContain("offset=2");
  });

  it("stops reading once something else is picked", async () => {
    const f = fake();
    vi.mocked(get).mockClear();
    vi.mocked(get).mockImplementation(async () => {
      f.pickElse();
      return { tracks: [song(3)], more: true };
    });
    await playThrough(f.player, ref, { have: { tracks: [song(1)] as never, more: true } });
    expect(f.sent).toEqual([["u1"]]);
    expect(get).toHaveBeenCalledTimes(1);
  });
});
