import { describe, expect, it } from "vitest";
import { arranged } from "./columns";

describe("arranged", () => {
  it("keeps the saved order, drops what no longer exists, and adds the rest", () => {
    const a = arranged("playlist", ["length", "album", "artist" as never]);
    expect(a.slice(0, 2)).toEqual(["length", "album"]);
    expect(a).not.toContain("artist");
    expect(new Set(a).size).toBe(a.length);
    expect(a).toContain("source");
  });
  it("is the usual order with nothing saved", () => {
    expect(arranged("folder", undefined)[0]).toBe("album");
  });
});
