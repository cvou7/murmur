import { describe, expect, it } from "vitest";
import { fitRow } from "./rowfit";

const all = { plays: true, rating: true, site: true, question: false };

describe("song rows in a narrow window", () => {
  it("keeps everything with room, or before the width is known", () => {
    for (const width of [0, 900]) {
      expect(fitRow(width, all)).toEqual({ plays: true, rating: true, site: true, tight: false, length: true });
    }
  });

  it("closes the status up and lets the source go first", () => {
    // A 1280 window with both side panels open.
    expect(fitRow(598, all)).toEqual({ plays: true, rating: true, site: false, tight: true, length: true });
  });

  it("then lets plays and rating go", () => {
    expect(fitRow(520, all)).toMatchObject({ plays: false, rating: true });
    expect(fitRow(440, all)).toEqual({ plays: false, rating: false, site: false, tight: true, length: true });
  });

  it("drops the length last, so the title can still be read", () => {
    // History in a 900 window with both side panels open.
    expect(fitRow(350, all)).toMatchObject({ length: false });
  });

  it("keeps the site mark over plays and rating where the list asks (History)", () => {
    expect(fitRow(598, { ...all, keepSite: true })).toMatchObject({ plays: true, rating: false, site: true });
  });
});
