import { describe, expect, it } from "vitest";
import { bassLine, colourNext, GREY, HOLD, TRAVEL } from "./basswave";

/** A second of silence, then a second of loud bass, in 20 ms steps. */
const curve = Float32Array.from({ length: 100 }, (_, i) => (i < 50 ? 0 : 1));

describe("bass line", () => {
  it("is flat where the song has no bass", () => {
    const out = new Float32Array(101);
    expect(bassLine(out, curve, 0.02, 0.5, 800, 1, 1)).toBe(0);
    expect(out.every((v) => v === 0)).toBe(true);
  });

  it("stands with the bass, pinned at both ends", () => {
    const out = new Float32Array(101);
    expect(bassLine(out, curve, 0.02, 1.5, 800, 1, 1)).toBeCloseTo(1);
    expect(Math.abs(out[0])).toBeLessThan(0.001);
    expect(Math.abs(out[100])).toBeLessThan(0.001);
    expect(out.some((v) => Math.abs(v) > 0.8)).toBe(true);
  });

  it("starts a hit in the middle, before it reaches the ends", () => {
    const out = new Float32Array(101);
    bassLine(out, curve, 0.02, 1 + TRAVEL / 3, 800, 1, 1);
    const tall = (from: number, to: number) => Math.max(...Array.from(out.slice(from, to), Math.abs));
    expect(tall(40, 61)).toBeGreaterThan(0.5);
    expect(tall(0, 10)).toBe(0);
    expect(tall(91, 101)).toBe(0);
  });

  it("has no corner in the middle", () => {
    const out = new Float32Array(201);
    bassLine(out, curve, 0.02, 1.5, 800, 1, 1);
    // The slope either side of the middle is near level, not a jump from down to up.
    expect(Math.abs(out[101] - out[100])).toBeLessThan(0.02);
    expect(Math.abs(out[100] - out[99])).toBeLessThan(0.02);
  });

  it("fades as a whole", () => {
    const out = new Float32Array(101);
    expect(bassLine(out, curve, 0.02, 1.5, 800, 1, 0.5)).toBeCloseTo(0.5);
  });
});

describe("the line's colour", () => {
  it("comes in with the bass and stays through a short gap", () => {
    expect(colourNext(0, true, 0, 1)).toBe(1);
    expect(colourNext(1, true, HOLD - 0.5, 0.1)).toBe(1);
  });

  it("eases to grey in a long silence or when the sound stops", () => {
    expect(colourNext(1, true, HOLD + 0.1, GREY / 2)).toBeCloseTo(0.5);
    expect(colourNext(1, false, 0, GREY / 2)).toBeCloseTo(0.5);
    expect(colourNext(0.1, false, 0, GREY)).toBe(0);
  });
});
