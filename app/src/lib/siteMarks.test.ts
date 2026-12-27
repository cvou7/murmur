import { describe, expect, it } from "vitest";
import { siteMark } from "./siteMarks";

describe("the marks beside artist links", () => {
  it("knows a site by its link's name, also with a page's own name after it", () => {
    expect(siteMark("Tidal")).toBeTruthy();
    expect(siteMark("Apple Music (old name)")).toBe(siteMark("Apple Music"));
    expect(siteMark("YouTube Music")).not.toBe(siteMark("YouTube"));
  });
  it("has none for other sites", () => {
    for (const l of ["Website", "otuka.example", "constructor"]) expect(siteMark(l)).toBeNull();
  });
});
