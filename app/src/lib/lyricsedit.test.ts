import { describe, expect, it } from "vitest";
import { count, linesOf, nextLine, nudge, parseLrc, pauseAt, retext, shift, stamp, stampText, type OwnLine } from "./lyricsedit";

const l = (text: string, time: number | null = null): OwnLine => ({ text, time });

describe("writing own lyrics", () => {
  it("reads pasted synced lyrics", () => {
    expect(parseLrc("[ar:Someone]\n[00:10.50]one\n[00:12.00][00:20.00]again\n[00:15]")).toEqual([
      l("one", 10.5),
      l("again", 12),
      l("", 15),
      l("again", 20),
    ]);
    expect(parseLrc("[offset:+500]\n[01:00.00]<01:00.00>a <01:00.50>b\n[01:02.00]c")).toEqual([l("a b", 59.5), l("c", 61.5)]);
    expect(parseLrc("[Chorus]\nplain words")).toBeNull();
  });

  it("keeps the times of lines that stayed or were only corrected", () => {
    const old = [l("one", 1), l("too", 2), l("", null), l("three", 3), l("four", 4)];
    expect(retext(old, "one\ntwo\n\nthree\nfour")).toEqual([l("one", 1), l("two", 2), l(""), l("three", 3), l("four", 4)]);
    expect(retext(old, "one\nnew\ntoo\n\nthree\n")).toEqual([l("one", 1), l("new"), l("too", 2), l(""), l("three", 3)]);
    expect(retext([], "\n a  b \n")).toEqual([l("a b")]);
  });

  it("starts from the lyrics that show", () => {
    expect(linesOf({ synced: [{ time: 1, text: "a" }], plain: "a" })).toEqual([l("a", 1)]);
    expect(linesOf({ synced: null, plain: "a\n\nb" })).toEqual([l("a"), l(""), l("b")]);
    expect(linesOf(null)).toEqual([]);
  });
});

describe("timing", () => {
  it("stamps lines and drops the times that no longer fit", () => {
    const lines = [l("a", 1), l("b", 5), l("c", 6), l("d", 9)];
    expect(stamp(lines, 1, 7.004)).toEqual([l("a", 1), l("b", 7), l("c"), l("d", 9)]);
    expect(stamp(lines, 2, 3)).toEqual([l("a", 1), l("b"), l("c", 3), l("d", 9)]);
  });

  it("marks where the singing stops", () => {
    const r = pauseAt([l("a", 1), l("b")], 1, 4);
    expect(r).toEqual({ lines: [l("a", 1), l("", 4), l("b")], next: 2 });
    // A gap between verses that's there already gets the time.
    expect(pauseAt([l("a", 1), l(""), l("b")], 2, 4)).toEqual({ lines: [l("a", 1), l("", 4), l("b")], next: 2 });
    expect(pauseAt([l("a", 1)], -1, 4).lines).toEqual([l("a", 1), l("", 4)]);
  });

  it("moves one line only as far as its neighbours, and all together", () => {
    const lines = [l("a", 1), l("b", 1.05), l("c", 9)];
    expect(nudge(lines, 1, -0.1)[1].time).toBe(1);
    expect(nudge(lines, 2, 0.1)[2].time).toBe(9.1);
  });

  it("shifts picked lines together without crossing the others", () => {
    const times = (x: OwnLine[]) => x.map((v) => v.time);
    const lines = [l("a", 1), l("b"), l("c", 3), l("d", 5), l("e", 9)];
    const all = new Set([0, 1, 2, 3, 4]);
    expect(times(shift(lines, all, 2))).toEqual([3, null, 5, 7, 11]);
    // Spacing is kept at the top of the song too.
    expect(times(shift(lines, all, -2))).toEqual([0, null, 2, 4, 8]);
    const middle = new Set([2, 3]);
    expect(times(shift(lines, middle, -1))).toEqual([1, null, 2, 4, 9]);
    expect(times(shift(lines, middle, -5))).toEqual([1, null, 1, 3, 9]);
    expect(times(shift(lines, middle, 10))).toEqual([1, null, 7, 9, 9]);
  });

  it("finds the next line to tap and counts", () => {
    const lines = [l("a", 1), l(""), l("b"), l("c", 4)];
    expect(nextLine(lines, 1)).toBe(2);
    expect(nextLine(lines, 3, true)).toBe(-1);
    expect(count(lines)).toEqual({ all: 3, timed: 2 });
    expect(stampText(62.55)).toBe("1:02.6");
    expect(stampText(59.96)).toBe("1:00.0");
  });
});
