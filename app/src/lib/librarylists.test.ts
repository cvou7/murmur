import { describe, expect, it } from "vitest";
import {
  albumPageId,
  albumScore,
  artistAlbums,
  artistScore,
  showAlbums,
  showArtists,
  type LibraryAlbum,
  type LibraryArtist,
  type LibraryLists,
  type SongFacts,
} from "./librarylists";

const album = (title: string, over: Partial<LibraryAlbum> = {}): LibraryAlbum => ({
  title,
  artist: "Ann",
  compilation: false,
  loose: false,
  kind: null,
  tracks: [1],
  added_at: "2026-01-01",
  released: null,
  ...over,
});
const artist = (name: string, over: Partial<LibraryArtist> = {}): LibraryArtist => ({
  name,
  tracks: [1],
  main: true,
  cover: 1,
  added_at: "2026-01-01",
  ...over,
});
const lists = (over: Partial<LibraryLists>): LibraryLists => ({ albums: [], artists: [], durations: {}, reading: false, ...over });
const facts = (ratings: Record<number, number> = {}, plays: Record<number, number> = {}): SongFacts => ({
  rating: (id) => ratings[id] ?? null,
  counts: () => true,
  plays: (id) => plays[id] ?? 0,
});
const titles = (all: LibraryAlbum[]) => all.map((a) => a.title);

describe("library lists", () => {
  const all = lists({
    albums: [
      album("Beta", { added_at: "2026-02-01", tracks: [2] }),
      album("Alpha", { released: "2020-01-01", tracks: [1] }),
      album("Gamma", { kind: "single", tracks: [3] }),
    ],
  });

  it("splits albums from singles and EPs", () => {
    const opts = { sort: "name" as const, find: "" };
    expect(titles(showAlbums(all, { ...opts, show: "albums" }, facts()))).toEqual(["Alpha", "Beta"]);
    expect(titles(showAlbums(all, { ...opts, show: "singles" }, facts()))).toEqual(["Gamma"]);
    expect(titles(showAlbums(all, { ...opts, show: "all" }, facts()))).toEqual(["Alpha", "Beta", "Gamma"]);
  });

  it("sorts with unknown values last and filters by title or artist", () => {
    const show = (sort: "added" | "year" | "rating" | "plays", f = facts(), find = "") =>
      titles(showAlbums(all, { show: "albums", sort, find }, f));
    expect(show("added")).toEqual(["Beta", "Alpha"]);
    expect(show("year")).toEqual(["Alpha", "Beta"]);
    expect(show("rating", facts({ 2: 3 }))).toEqual(["Beta", "Alpha"]);
    expect(show("plays", facts({}, { 2: 5 }))).toEqual(["Beta", "Alpha"]);
    expect(show("added", facts(), "alph")).toEqual(["Alpha"]);
  });

  it("weighs an album's score by song length", () => {
    expect(albumScore([1, 2], { 1: 300, 2: 100 }, facts({ 1: 10, 2: 2 }))).toBe(8);
    expect(albumScore([1], {}, facts())).toBeNull();
  });

  it("averages an artist's albums, not their songs", () => {
    const albums = [album("A", { tracks: [1, 2, 3] }), album("B", { tracks: [4] })];
    const a = artist("Ann", { tracks: [1, 2, 3, 4] });
    expect(artistScore(a, albums, { durations: {} }, facts({ 1: 4, 2: 4, 3: 4, 4: 8 }))).toBe(6);
  });

  it("hides featured-only artists until asked", () => {
    const l = lists({ artists: [artist("Zed", { main: false }), artist("Amy")] });
    const names = (featured: boolean) => showArtists(l, { featured, sort: "name", find: "" }, facts()).map((a) => a.name);
    expect(names(false)).toEqual(["Amy"]);
    expect(names(true)).toEqual(["Amy", "Zed"]);
  });

  it("opens a page of its own for a compilation", () => {
    expect(albumPageId(album("Mix", { compilation: true, tracks: [7] }))).toBe("\u001d7");
    expect(albumPageId(album("Solo"))).toBe("Ann\u001fSolo");
  });

  it("gathers an artist's albums newest first, and the songs on none", () => {
    const albums = [
      album("Old", { released: "2019-01-01", tracks: [1] }),
      album("New", { released: "2024-01-01", tracks: [2, 9] }),
      album("Upload", { loose: true, tracks: [3] }),
      album("Theirs", { tracks: [7] }),
    ];
    const got = artistAlbums(artist("Ann", { tracks: [1, 2, 3, 4] }), albums);
    expect(titles(got.albums)).toEqual(["New", "Old"]);
    expect(got.others).toEqual([3, 4]);
  });
});
