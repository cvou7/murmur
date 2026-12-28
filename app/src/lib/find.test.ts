import { describe, expect, it } from "vitest";
import { isReversed, matches, normalize, query, sortBy, sortKeys, startSort, type Sortable } from "./find";

const m = (q: string, ...fields: (string | null)[]) => matches(query(q)!, fields);

describe("normalize", () => {
  it("drops case, accents and punctuation", () => {
    expect(normalize("Don't Stop — Beyoncé!")).toBe("dont stop beyonce");
  });
});

describe("matches", () => {
  it("ignores punctuation both ways", () => {
    expect(m("dont", "Don't")).toBe(true);
    expect(m("don't", "Dont Leave")).toBe(true);
    expect(m("acdc", "AC/DC")).toBe(true);
  });
  it("ignores accents and case", () => {
    expect(m("beyonce", "BEYONCÉ")).toBe(true);
  });
  it("needs every word, in any field", () => {
    expect(m("lucy rage", "Rage Song", "Lucy Bedroque")).toBe(true);
    expect(m("lucy jazz", "Rage Song", "Lucy Bedroque")).toBe(false);
  });
  it("finds part of a word", () => {
    expect(m("bedro", "Lucy Bedroque")).toBe(true);
  });
  it("forgives one typo in longer words", () => {
    expect(m("bedrqoue", "Lucy Bedroque")).toBe(false);
    expect(m("bedrogue", "Lucy Bedroque")).toBe(true);
    expect(m("shoegase", "shoegaze")).toBe(true);
    expect(m("abc", "abd")).toBe(false);
  });
  it("an empty query is no query", () => {
    expect(query("  ' ")).toBeNull();
  });
});

describe("startSort", () => {
  it("starts names at A and counts and dates at the most", () => {
    expect(startSort("title")).toEqual({ key: "title", desc: false });
    expect(startSort("artist")).toEqual({ key: "artist", desc: false });
    expect(startSort("added")).toEqual({ key: "added", desc: true });
    expect(startSort("plays")).toEqual({ key: "plays", desc: true });
    expect(startSort("downloaded")).toEqual({ key: "downloaded", desc: true });
    expect(isReversed(startSort("added"))).toBe(false);
    expect(isReversed({ key: "added", desc: false })).toBe(true);
    expect(isReversed({ key: "title", desc: true })).toBe(true);
  });

  it("offers Plays and Rating only with their modules", () => {
    expect(sortKeys({ plays: false, ratings: false })).not.toContain("plays");
    expect(sortKeys({ plays: false, ratings: false })).not.toContain("rating");
    expect(sortKeys({ plays: true, ratings: true })).toContain("rating");
    expect(sortKeys({ plays: false, ratings: false })).toContain("artist");
  });
});

describe("sorting by where a song is from, its file type, and whether it's downloaded", () => {
  const t = (title: string, source: string | null, format: string | null, downloaded: boolean): Sortable => ({
    title,
    artist: null,
    album: null,
    duration: null,
    added: "2026-12-01T00:00:00Z",
    source,
    format,
    downloaded,
  });
  const items = [t("a", "YouTube", null, false), t("b", "Local", "opus", true), t("c", "SoundCloud", "mp3", true), t("d", "Local", null, false)];
  const titles = (sort: Parameters<typeof sortBy>[1]) => sortBy(items, sort, (x) => x).map((x) => x.title);

  it("groups by source, then by title", () => {
    expect(titles({ key: "source", desc: false })).toEqual(["b", "d", "c", "a"]);
  });
  it("puts songs with no file type last either way", () => {
    expect(titles({ key: "format", desc: false })).toEqual(["c", "b", "a", "d"]);
    expect(titles({ key: "format", desc: true })).toEqual(["b", "c", "a", "d"]);
  });
  it("puts downloaded songs first, keeping the list's order inside each group", () => {
    expect(titles(startSort("downloaded"))).toEqual(["b", "c", "a", "d"]);
    expect(titles({ key: "downloaded", desc: false })).toEqual(["a", "d", "b", "c"]);
  });
});

describe("sortBy", () => {
  const s = (title: string, artist: string | null, duration: number | null, added = "2026-12-01T00:00:00Z"): Sortable => ({
    title,
    artist,
    album: null,
    duration,
    added,
  });
  const items = [s("b", "Zed", 200), s("a", null, null), s("C", "amy", 100, "2026-12-03T00:00:00Z")];

  it("keeps the list's own order with no sort", () => {
    expect(sortBy(items, null, (x) => x).map((x) => x.title)).toEqual(["b", "a", "C"]);
  });
  it("sorts names without case, empty names last both ways", () => {
    expect(sortBy(items, { key: "title", desc: false }, (x) => x).map((x) => x.title)).toEqual(["a", "b", "C"]);
    expect(sortBy(items, { key: "artist", desc: false }, (x) => x).map((x) => x.title)).toEqual(["C", "b", "a"]);
    expect(sortBy(items, { key: "artist", desc: true }, (x) => x).map((x) => x.title)).toEqual(["b", "C", "a"]);
  });
  it("keeps an album together under its main artist, in track order", () => {
    const on = (title: string, artist: string, at: number) => ({
      ...s(title, artist, null),
      place: { artist: "Otuka", album: "Tides", group: 0, at },
    });
    const list = [on("z", "Otuka", 0), s("m", "Otuka, Ana", null), on("a", "Otuka, Zed", 1), on("k", "Otuka", 2), s("q", "Ana", null)];
    const run = (desc: boolean) => sortBy<Sortable>(list, { key: "artist", desc }, (x) => x).map((x) => x.title);
    // "m" has no place known: its own artist line, after Otuka's.
    expect(run(false)).toEqual(["q", "z", "a", "k", "m"]);
    expect(run(true)).toEqual(["m", "z", "a", "k", "q"]);
  });
  it("sorts lengths and dates, unknown last", () => {
    expect(sortBy(items, { key: "length", desc: true }, (x) => x).map((x) => x.title)).toEqual(["b", "C", "a"]);
    expect(sortBy(items, { key: "added", desc: true }, (x) => x).map((x) => x.title)).toEqual(["C", "b", "a"]);
  });
});

describe("sorting by release date", () => {
  const items = [
    { title: "none", released: null },
    { title: "b", released: "2020-05-02" },
    { title: "a", released: "2020" },
    { title: "c", released: "2020-05" },
  ].map((x) => ({ ...x, artist: null, album: null, duration: null, added: "" }));
  it("starts a partial date at the start of its period; unknown goes last", () => {
    const up = sortBy(items, { key: "year", desc: false }, (x) => x).map((x) => x.title);
    expect(up).toEqual(["a", "c", "b", "none"]);
    const down = sortBy(items, { key: "year", desc: true }, (x) => x).map((x) => x.title);
    expect(down).toEqual(["b", "c", "a", "none"]);
  });
});
