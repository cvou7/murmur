import { describe, expect, it } from "vitest";
import { ready, search, type Searchable } from "./palette";

const song = (title: string, sub = ""): Searchable => ({ kind: "song", title, sub });
const all = [
  { kind: "command", title: "Shuffle", keywords: "random order" } as Searchable,
  { kind: "command", title: "New playlist" } as Searchable,
  { kind: "page", title: "History", keywords: "recently played" } as Searchable,
  { kind: "playlist", title: "Rap internet" } as Searchable,
  song("Love Sosa", "Chief Keef"),
  song("Lovers Rock", "TV Girl · French Exit"),
  song("Glue Song", "beabadoobee"),
  song("Live and Let Die", "Wings"),
].map(ready);

const titles = (text: string) => search(all, text).flatMap((g) => g.items.map((i) => i.title));

describe("command palette matching", () => {
  it("finds by the start of words, the artist and hidden words", () => {
    expect(titles("lov")).toEqual(["Love Sosa", "Lovers Rock"]);
    expect(titles("keef love")).toEqual(["Love Sosa"]);
    expect(titles("random")).toEqual(["Shuffle"]);
    expect(titles("tv girl")).toEqual(["Lovers Rock"]);
  });

  it("forgives a typo or two swapped letters", () => {
    expect(titles("shufle")).toEqual(["Shuffle"]);
    expect(titles("histroy")).toEqual(["History"]);
    expect(titles("beabadobee")).toEqual(["Glue Song"]);
  });

  it("shows guesses only when nothing matches as typed", () => {
    // "love" is one letter from "Live", which stays out.
    expect(titles("love")).not.toContain("Live and Let Die");
  });

  it("puts the best kind first and counts what doesn't fit", () => {
    expect(search(all, "new play")[0].kind).toBe("command");
    const many = Array.from({ length: 20 }, (_, i) => ready(song(`Intro ${i}`)));
    const [g] = search(many, "intro");
    expect(g.items).toHaveLength(8);
    expect(g.more).toBe(12);
  });

  it("finds nothing for nothing", () => {
    expect(search(all, "  ")).toEqual([]);
    expect(titles("zzzzzz")).toEqual([]);
  });

  it("stays quick over a few thousand songs", () => {
    const big = Array.from({ length: 6000 }, (_, i) => ready(song(`Some song number ${i}`, `Artist ${i % 300} · Album ${i % 500}`)));
    const start = performance.now();
    for (const text of ["s", "so", "som", "somg", "number 42", "artsit 12"]) search(big, text);
    const each = (performance.now() - start) / 6;
    console.log(`palette search over 6,000 songs: ${each.toFixed(1)} ms a keystroke`);
    expect(each).toBeLessThan(500);
  });
});

describe("command palette odd input", () => {
  const odd = [
    song("!!!", "Chk Chk Chk"),
    song("???"),
    song("夜に駆ける", "YOASOBI"),
    song("Ça va? (Remix) [feat. Zoë]"),
    song("T.N.T.", "AC/DC"),
    song("Don’t Stop"),
    song("<script>alert(1)</script>"),
    song(""),
  ].map(ready);
  const found = (text: string) => search(odd, text).flatMap((g) => g.items.map((i) => i.title));

  it("finds names made of punctuation, other scripts and accents", () => {
    expect(found("!!!")[0]).toBe("!!!");
    expect(found("???")[0]).toBe("???");
    expect(found("駆")).toEqual(["夜に駆ける"]);
    expect(found("ca va zoe")).toEqual(["Ça va? (Remix) [feat. Zoë]"]);
    expect(found("acdc")).toEqual(["T.N.T."]);
    expect(found("dont stop")).toEqual(["Don’t Stop"]);
  });

  it("takes anything typed without failing", () => {
    for (const text of ["(", "[", "\\", ".*", "$^", "%", "🎵", "a".repeat(200), "a b c d e f g h i j"]) {
      expect(() => search(odd, text)).not.toThrow();
    }
  });

  it("stays usable over twenty thousand songs", () => {
    const big = Array.from({ length: 20000 }, (_, i) => ready(song(`Some song number ${i}`, `Artist ${i % 900} · Album ${i % 2000}`)));
    const texts = ["s", "somg", "number 4242", "artsit 12", "zzzzqqq"];
    const start = performance.now();
    for (const text of texts) search(big, text);
    const each = (performance.now() - start) / texts.length;
    console.log(`palette search over 20,000 songs: ${each.toFixed(1)} ms a keystroke`);
    expect(each).toBeLessThan(2000);
  });
});
