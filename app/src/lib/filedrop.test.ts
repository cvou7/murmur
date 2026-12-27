import { describe, expect, it } from "vitest";
import { importedMessage, musicFiles } from "./filedrop";

const f = (name: string) => new File(["x"], name);

describe("dropped files", () => {
  it("keeps only the formats the library plays", () => {
    const names = musicFiles([f("a.MP3"), f("b.txt"), f("c.flac"), f("d.mp4")]).map((x) => x.name);
    expect(names).toEqual(["a.MP3", "c.flac"]);
  });

  it("says what happened", () => {
    expect(importedMessage({ ids: [1], skipped: 0 })).toBe("Added 1 file to your library.");
    expect(importedMessage({ ids: [1, 2], skipped: 1 }, "Demos")).toBe("Added 2 files to Demos. 1 skipped.");
    expect(importedMessage({ ids: [], skipped: 1, error: "Nope." })).toBe("Nope.");
  });
});
