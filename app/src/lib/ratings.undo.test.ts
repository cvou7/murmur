import { describe, expect, it, vi } from "vitest";

const calls: { path: string; body: unknown }[] = [];
vi.mock("./api", () => ({
  get: vi.fn(),
  post: vi.fn(async (path: string, body: { track_ids: number[]; rating?: number | null; counts?: boolean }) => {
    calls.push({ path, body });
    return { ratings: body.track_ids.map((track_id) => ({ track_id, rating: body.rating ?? null, counts: body.counts ?? true })) };
  }),
}));

import { Ratings } from "./ratings.svelte";
import { Undo } from "./undo.svelte";

describe("Ratings undo", () => {
  it("puts songs back to the rating each had, grouped by old rating", async () => {
    const undo = new Undo();
    const r = new Ratings({ say: vi.fn() } as never, undo);
    r.byTrack = {
      1: { track_id: 1, rating: 7, counts: true },
      2: { track_id: 2, rating: 7, counts: true },
    };
    await r.set([1, 2, 3], 9);
    expect(r.rating(1)).toBe(9);
    calls.length = 0;
    await undo.undo();
    // Songs 1 and 2 were 7, song 3 was unrated: two calls.
    expect(calls.map((c) => c.body)).toEqual([
      { track_ids: [1, 2], rating: 7 },
      { track_ids: [3], rating: null },
    ]);
    expect(r.rating(1)).toBe(7);
    expect(r.rating(3)).toBeNull();
    // Undoing doesn't itself become something to undo.
    expect(undo.canUndo).toBe(false);
  });
});
