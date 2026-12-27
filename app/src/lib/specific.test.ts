import { describe, expect, it } from "vitest";
import { byArtist, creditedNames, lengthFits, narrow, parseLength, parseYear, ready, siteQuery, titleFits } from "./specific";

const q = (o: Partial<{ artist: string; title: string; year: string; lyric: string }>) => ({
  artist: "",
  title: "",
  year: "",
  lyric: "",
  ...o,
});

describe("specific search", () => {
  it("asks the sites for the artist and the title guess, else the lyric words", () => {
    expect(siteQuery(q({ artist: "Lucy Bedroque", title: "unalive" }))).toBe("Lucy Bedroque unalive");
    expect(siteQuery(q({ artist: "Lucy Bedroque", lyric: "rock hard" }))).toBe("Lucy Bedroque rock hard");
    expect(siteQuery(q({ artist: "Lucy Bedroque", year: "2025" }))).toBe("Lucy Bedroque");
  });

  it("needs an artist and a real year", () => {
    expect(ready(q({ title: "x" }))).toBe(false);
    expect(ready(q({ artist: "a", year: "20" }))).toBe(false);
    expect(ready(q({ artist: "a", year: "2024" }))).toBe(true);
    expect(parseYear("1850")).toBeNull();
  });

  it("keeps only songs credited to the artist, spaces and case aside", () => {
    expect(creditedNames({ artist: "9lives, Lucy Bedroque", artists: [] })).toEqual(["9lives", "Lucy Bedroque"]);
    expect(byArtist(["lucybedroque"], "Lucy Bedroque")).toBe(true);
    expect(byArtist(["Lucy Bedroque Archive"], "Lucy Bedroque")).toBe(false);
    expect(titleFits("novocaine (prod. m8i)", "novocain")).toBe(true);
  });

  it("narrows by year, counting songs whose year isn't known", () => {
    const rows = [
      { a: "Lucy Bedroque", t: "one", y: 2025 },
      { a: "Lucy Bedroque", t: "two", y: 2024 },
      { a: "Lucy Bedroque", t: "three", y: null },
      { a: "Someone", t: "four", y: 2025 },
    ];
    const out = narrow(rows, q({ artist: "lucy bedroque", year: "2025" }), {
      names: (r) => [r.a],
      title: (r) => r.t,
      year: (r) => r.y,
    });
    expect(out.kept.map((r) => r.t)).toEqual(["one"]);
    expect(out.noYear).toBe(1);
  });
});

describe("specific search options", () => {
  it("keeps songs credited to every artist listed", () => {
    expect(byArtist(["9lives", "Lucy Bedroque"], "lucy bedroque, 9lives")).toBe(true);
    expect(byArtist(["Lucy Bedroque"], "lucy bedroque, 9lives")).toBe(false);
    expect(siteQuery(q({ artist: "Lucy Bedroque, 9lives", title: "novocaine" }))).toBe("Lucy Bedroque 9lives novocaine");
  });

  it("reads lengths as m:ss or minutes, and bounds them", () => {
    expect(parseLength("2:30")).toBe(150);
    expect(parseLength("3")).toBe(180);
    expect(parseLength("1:02:00")).toBe(3720);
    expect(parseLength("2:75")).toBeNull();
    expect(ready({ ...q({ artist: "a" }), minLength: "abc" })).toBe(false);
    expect(lengthFits(100, { minLength: "1:30", maxLength: "" })).toBe(true);
    expect(lengthFits(80, { minLength: "1:30" })).toBe(false);
    expect(lengthFits(null, { maxLength: "6:00" })).toBe(false);
    expect(lengthFits(null, {})).toBe(true);
  });
});
