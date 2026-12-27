import { describe, expect, it } from "vitest";
import { relative, runSummary, scopeLabel, type Run } from "./organize";

describe("organize helpers", () => {
  it("shows paths from inside their library folder", () => {
    expect(relative("D:\\Music\\Library\\Otuka\\Glass.mp3", "D:/Music/Library")).toBe("Otuka\\Glass.mp3");
    expect(relative("D:\\Other\\x.mp3", "D:\\Music")).toBe("D:\\Other\\x.mp3");
    expect(relative("D:\\x.mp3", null)).toBe("D:\\x.mp3");
  });

  it("names what a run covers", () => {
    expect(scopeLabel({ kind: "library" }, [])).toBe("Whole library");
    expect(scopeLabel({ kind: "songs", ids: [1, 2] }, [])).toBe("2 selected songs");
    expect(scopeLabel({ kind: "folder", path: "D:\\Music\\rap" }, [])).toBe("D:\\Music\\rap");
  });

  it("sums up a run", () => {
    const r: Run = {
      id: 1,
      started_at: "",
      finished_at: "",
      pattern: "",
      scope: "",
      moved: 12,
      failed: [{ title: "a", path: "p", reason: "in use" }],
      folders_removed: 3,
      undone_at: "2026-12-11T03:00:00Z",
      moved_back: 11,
      undo_left: [{ title: "a", path: "p", reason: "changed" }],
    };
    expect(runSummary(r)).toBe("12 files moved · 1 couldn't be · 3 empty folders removed · undone: 11 moved back · 1 left where it was");
  });
});
