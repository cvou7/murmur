import { describe, expect, it } from "vitest";
import { Undo } from "./undo.svelte";

describe("Undo", () => {
  it("takes back the latest step first, and offers a toast for it", async () => {
    const u = new Undo();
    const done: string[] = [];
    u.push("one", async () => void done.push("one"));
    u.push("two", async () => void done.push("two"), false);
    expect(u.toast).toBeNull();
    expect(await u.undo()).toBe(true);
    expect(done).toEqual(["two"]);
    expect(await u.undo()).toBe(true);
    expect(done).toEqual(["two", "one"]);
    expect(await u.undo()).toBe(false);
    expect(u.canUndo).toBe(false);
  });
  it("reports a step that fails and moves on", async () => {
    const u = new Undo();
    const errors: unknown[] = [];
    u.onError = (e) => errors.push(e);
    u.push("bad", async () => {
      throw new Error("no");
    });
    expect(await u.undo()).toBe(true);
    expect(errors).toHaveLength(1);
    expect(u.toast).toBeNull();
  });
});
