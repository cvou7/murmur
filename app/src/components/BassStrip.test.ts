import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/svelte";
import BassStrip from "./BassStrip.svelte";
import type { Player } from "../lib/player.svelte";

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

/** Just what the strip reads. */
const player = (current: object | null) =>
  ({ current, view: null, accent: null, waveformReady: {}, positionNow: () => 0 }) as unknown as Player;

const STREAM = { uid: 1, kind: "stream", url: "https://youtu.be/abcdefghijk" };
const TRACK = { uid: 2, kind: "track", track_id: 7 };

function answer(status: number, body: object) {
  const fetch = vi.fn(async () => new Response(JSON.stringify(body), { status }));
  vi.stubGlobal("fetch", fetch);
  return fetch;
}

beforeEach(() => vi.stubGlobal("ResizeObserver", FakeResizeObserver));
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("bass strip", () => {
  it("says a stream isn't analysed yet", async () => {
    answer(202, { status: "computing" });
    render(BassStrip, { player: player(STREAM) });
    expect(await screen.findByText("Waiting for this stream to be analysed")).toBeTruthy();
  });

  it("says when a song has no bass data", async () => {
    answer(200, { peaks: [1, 2, 3], duration: 10 });
    render(BassStrip, { player: player(TRACK) });
    expect(await screen.findByText("No bass data for this song")).toBeTruthy();
  });

  it("says a protected song can't be read", async () => {
    answer(410, { error: "protected" });
    render(BassStrip, { player: player(STREAM) });
    expect(await screen.findByText("Protected song: its bass can't be read")).toBeTruthy();
  });

  it("asks for nothing and runs no frames under reduced motion", async () => {
    vi.stubGlobal("matchMedia", () => ({ matches: true, addEventListener() {}, removeEventListener() {} }));
    const frames = vi.fn(() => 1);
    vi.stubGlobal("requestAnimationFrame", frames);
    const fetch = answer(200, {});
    render(BassStrip, { player: player(TRACK) });
    await new Promise((r) => setTimeout(r, 20));
    expect(fetch).not.toHaveBeenCalled();
    expect(frames).not.toHaveBeenCalled();
  });
});
