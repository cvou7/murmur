import { describe, expect, it, vi } from "vitest";

// Capture the event handlers the player registers, so the test can feed it backend events.
const handlers: Record<string, (d: unknown) => void> = {};
vi.mock("./api", async (orig) => {
  const real = await orig<typeof import("./api")>();
  return {
    ...real,
    get: vi.fn(async () => ({})),
    post: vi.fn(async () => ({})),
    listenAll: (_path: string, h: Record<string, (d: unknown) => void>) => {
      Object.assign(handlers, h);
      return () => {};
    },
  };
});

import { Player } from "./player.svelte";

const view = (position: number) => ({
  current: { uid: 1, kind: "stream", url: "https://music.youtube.com/watch?v=abc", title: "t", artist: null, duration: null, cover_url: null },
  index: 0,
  position,
  duration: 200,
  playing: false,
  loading: false,
  starting: false,
  volume: 80,
  muted: false,
  shuffle: false,
  repeat: "off",
  has_next: false,
  queue_length: 1,
  queue_version: 1,
  error: null,
});

describe("seeking", () => {
  it("doesn't flick back when the backend still reports the old position", () => {
    const p = new Player();
    p.start();
    handlers.player(view(10));
    p.seek(120);
    expect(p.position).toBe(120);
    // Events that crossed the seek request on their way carry the old spot.
    handlers.position({ position: 10, duration: 200 });
    handlers.player(view(10));
    expect(p.position).toBe(120);
    // The backend has caught up: it is followed again.
    handlers.position({ position: 120.2, duration: 200 });
    expect(p.position).toBeCloseTo(120.2);
    handlers.position({ position: 121, duration: 200 });
    expect(p.position).toBe(121);
  });

  it("follows the backend again for a new song, whatever was asked before", () => {
    const p = new Player();
    p.start();
    handlers.player(view(10));
    p.seek(120);
    const next = view(0);
    next.current = { ...next.current, uid: 2 };
    handlers.player(next);
    expect(p.position).toBe(0);
  });
});
