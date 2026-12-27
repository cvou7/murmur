import { describe, expect, it, vi } from "vitest";
import { countLine, loadTotals, noteTotal } from "./albumcounts.svelte";

describe("an album's song count in a list", () => {
  it("says what's yours until the full count is known", () => {
    expect(countLine([1, 2])).toBe("2 in your library");
    noteTotal([1, 2], 17);
    expect(countLine([1, 2])).toBe("2 of 17 songs");
    // A song added later is on the same album.
    expect(countLine([3, 1, 2])).toBe("3 of 17 songs");
    expect(countLine([3, 1, 2], false)).toBe("3 in your library");
  });

  it("knows the counts kept from an earlier run", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => new Response(JSON.stringify({ "40": 12 }), { headers: { "Content-Type": "application/json" } })));
    await loadTotals();
    expect(countLine([40, 41])).toBe("2 of 12 songs");
    vi.unstubAllGlobals();
  });

  it("just counts when you have them all", () => {
    noteTotal([8], 1);
    expect(countLine([8])).toBe("1 song");
  });
});
