import { describe, expect, it } from "vitest";
import { edgeAt, partAt, withEdge, withoutPart, withPart, type Part } from "./parts";

const two: Part[] = [
  [10, 20],
  [40, 50],
];

describe("highlights", () => {
  it("marks a part either way round, joining what overlaps", () => {
    expect(withPart([], 30, 12)).toEqual([[12, 30]]);
    expect(withPart(two, 15, 45)).toEqual([[10, 50]]);
    expect(withPart(two, 25, 30)).toEqual([[10, 20], [25, 30], [40, 50]]);
  });

  it("moves an end without crossing the other", () => {
    expect(withEdge(two, 0, 1, 30)).toEqual([[10, 30], [40, 50]]);
    expect(withEdge(two, 0, 0, 90)).toEqual([[18, 20], [40, 50]]);
  });

  it("finds and removes the part under the pointer", () => {
    expect(partAt(two, 45)).toBe(1);
    expect(partAt(two, 30)).toBe(-1);
    expect(edgeAt(two, 41, 2)).toEqual({ index: 1, edge: 0 });
    expect(edgeAt(two, 30, 2)).toBeNull();
    expect(withoutPart(two, 0)).toEqual([[40, 50]]);
  });
});
