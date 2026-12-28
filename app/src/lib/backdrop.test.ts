import { afterEach, describe, expect, it } from "vitest";
import { bentFrom, sheetsOf } from "./backdrop";

afterEach(() => (document.body.innerHTML = ""));

describe("liquid glass", () => {
  it("bends most at the edge, less further in, and leaves the middle alone", () => {
    const moved = [0, 5, 10, 21].map((x) => bentFrom(x, 200, 22, 30) - x);
    expect(moved[0]).toBe(30);
    expect(moved[0]).toBeGreaterThan(moved[1]);
    expect(moved[1]).toBeGreaterThan(moved[2]);
    expect(moved[3]).toBeGreaterThan(0);
    expect(bentFrom(100, 200, 22, 30)).toBe(100);
  });
  it("is the same on both sides, and never takes from outside the pane", () => {
    for (let i = 0; i < 200; i++) expect(bentFrom(199 - i, 200, 22, 30)).toBeCloseTo(199 - bentFrom(i, 200, 22, 30));
    for (let i = 0; i < 12; i++) {
      const at = bentFrom(i, 12, 22, 50);
      expect(at).toBeGreaterThanOrEqual(0);
      expect(at).toBeLessThanOrEqual(11);
    }
  });
  it("finds the panels", () => {
    document.body.innerHTML = `<main class="sheet"></main><aside></aside><aside class="sheet"></aside>`;
    expect(sheetsOf(document).length).toBe(2);
  });
});
