import { describe, expect, it } from "vitest";
import { fitSize, isPicture, PICTURE_SIDE } from "./picture";

describe("playlist pictures", () => {
  it("scales a big picture down to the longest side and keeps its shape", () => {
    expect(fitSize(4000, 2000)).toEqual({ width: PICTURE_SIDE, height: PICTURE_SIDE / 2 });
    expect(fitSize(1000, 3000)).toEqual({ width: Math.round(PICTURE_SIDE / 3), height: PICTURE_SIDE });
  });
  it("leaves a small picture alone", () => {
    expect(fitSize(300, 200)).toEqual({ width: 300, height: 200 });
  });
  it("never makes a side zero", () => {
    expect(fitSize(10000, 1).height).toBe(1);
  });
  it("knows pictures by type or by name", () => {
    expect(isPicture({ type: "image/png", name: "a" })).toBe(true);
    expect(isPicture({ type: "", name: "cover.JPG" })).toBe(true);
    expect(isPicture({ type: "audio/mpeg", name: "a.mp3" })).toBe(false);
    expect(isPicture({ type: "image/svg+xml", name: "a.svg" })).toBe(false);
  });
});
