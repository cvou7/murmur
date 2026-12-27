import { describe, expect, it } from "vitest";
import { albumKey, mergeRanked, RANKED, sameOnce } from "./rank";

const n = (x: string) => [x];

describe("mergeRanked", () => {
  it("puts exact names first (spaces and case aside), then names that start with the words, then the rest", () => {
    const yt = ["Lucy Bedroque Archive", "Something else", "Lucy Bedroque"];
    const sc = ["lucybedroque", "Unrelated", "Mauj's Archive"];
    expect(mergeRanked("lucy bedroque", [yt, sc], n)).toEqual([
      "lucybedroque",
      "Lucy Bedroque",
      "Lucy Bedroque Archive",
      "Something else",
      "Unrelated",
      "Mauj's Archive",
    ]);
  });

  it("matches albums by title or artist, albums before singles", () => {
    type A = { title: string; artist: string; single: boolean };
    const yt: A[] = [
      { title: "Lucy Bedroque", artist: "BIG SLIME RUSH", single: true },
      { title: "c", artist: "Lucy Bedroque", single: false },
    ];
    const out = mergeRanked("lucy bedroque", [yt, []], (a) => [a.title, a.artist], (a) => (a.single ? 1 : 0));
    expect(out.map((a) => a.title)).toEqual(["c", "Lucy Bedroque"]);
  });

  it("keeps results past the first page in their order, after the ranked ones", () => {
    const yt = Array.from({ length: RANKED + 2 }, (_, i) => `other ${i}`);
    yt[RANKED + 1] = "otuka";
    const out = mergeRanked("otuka", [yt, []], n);
    expect(out.at(-1)).toBe("otuka");
    expect(out[0]).toBe("other 0");
  });
});

describe("sameOnce", () => {
  it("shows an album both sites have once, keeping the other", () => {
    const items = [
      { id: "yt", title: "Unmusique", artist: "Lucy Bedroque" },
      { id: "sc", title: "unmusique", artist: "lucybedroque" },
      { id: "x", title: "Unmusique", artist: "Someone Else" },
    ];
    const out = sameOnce(items, (a) => albumKey(a.title, a.artist));
    expect(out.map((e) => [e.item.id, e.also.map((a) => a.id)])).toEqual([
      ["yt", ["sc"]],
      ["x", []],
    ]);
  });
});
