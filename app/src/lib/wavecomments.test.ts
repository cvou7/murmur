import { describe, expect, it } from "vitest";
import { spread, type TimedComment } from "./wavecomments";

const c = (id: string, at: number | null): TimedComment => ({ id, at, text: id, author: id, avatar: null });

describe("waveform comments", () => {
  it("keeps one per spot, the first written, in song order", () => {
    // Newest first, as the site lists them.
    const got = spread([c("new", 51), c("late", 90), c("old", 50), c("untimed", null), c("past", 200)], 100, 100, 10);
    expect(got.map((x) => x.id)).toEqual(["old", "late"]);
  });

  it("draws nothing before the sizes are known", () => {
    expect(spread([c("a", 1)], 100, 0, 16)).toEqual([]);
  });
});
