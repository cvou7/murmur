import { describe, expect, it } from "vitest";
import { blocksAt, cellAt, hueTurn } from "./coverlooks";

describe("cover looks", () => {
  it("start as the old cover and end as the new one", () => {
    for (const order of [0, 0.5, 0.999]) {
      expect(cellAt(order, 0)).toBe(0);
      expect(cellAt(order, 1)).toBe(1);
    }
    expect(blocksAt(0)).toBeNull();
    expect(blocksAt(1)).toBeNull();
  });

  it("make the mosaic coarsest half-way", () => {
    expect(blocksAt(0.5)).toBe(9);
    expect(blocksAt(0.1)).toBe(blocksAt(0.9));
    expect(blocksAt(0.1)!).toBeGreaterThan(blocksAt(0.4)!);
  });

  it("turn the colors the short way round, or not at all without a color", () => {
    expect(hueTurn("hsl(350 60% 70%)", "hsl(30 40% 60%)")).toBe(40);
    expect(hueTurn("hsl(30 60% 70%)", "hsl(350 40% 60%)")).toBe(-40);
    expect(hueTurn(null, "hsl(30 40% 60%)")).toBe(0);
  });
});
