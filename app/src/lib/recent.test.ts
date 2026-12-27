import { describe, expect, it } from "vitest";
import { Recent } from "./recent";

describe("Recent", () => {
  it("keeps the newest and drops the oldest unused", () => {
    const r = new Recent<number>(2);
    r.set("a", 1);
    r.set("b", 2);
    expect(r.get("a")).toBe(1); // a is now the newest
    r.set("c", 3);
    expect(r.get("b")).toBeUndefined();
    expect(r.get("a")).toBe(1);
    expect(r.get("c")).toBe(3);
    expect(r.size).toBe(2);
  });
});
