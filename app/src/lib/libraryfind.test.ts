import { describe, expect, it } from "vitest";
import { findInLibrary, foundBy, findOwnAlbums, findOwnArtists, findOwnPlaylists, inLibrary, LIBRARY_LIMIT, libraryKeys, meantProducers, playlistKey } from "./libraryfind";
import type { Track } from "./types";

const t = (id: number, title: string, artist = "A", album: string | null = null): Track => ({
  id,
  source: "local",
  source_id: null,
  source_url: null,
  title,
  artist,
  file_path: null,
  format: null,
  added_at: "",
  album,
  duration: null,
  cover_url: null,
});

describe("findInLibrary", () => {
  it("is forgiving about punctuation and case, and looks at artist and album too", () => {
    const all = [t(1, "Don't Stop", "Fleetwood Mac"), t(2, "Other", "X", "Rumours")];
    expect(findInLibrary(all, "dont stop").found.map((x) => x.id)).toEqual([1]);
    expect(findInLibrary(all, "rumours").found.map((x) => x.id)).toEqual([2]);
  });

  it("puts exact and starting titles first", () => {
    const all = [t(1, "Love Me Do"), t(2, "Do"), t(3, "Doo Wop")];
    expect(findInLibrary(all, "do").found.map((x) => x.id)).toEqual([2, 3, 1]);
  });

  it("finds songs by who produced them, and says so only when nothing else does", () => {
    const all = [t(1, "Impossible", "Lucy"), t(2, "Beat (prod. m8i)", "Lucy"), t(3, "Other", "Lucy")];
    const by = new Map([[1, ["m8i", "jo"]], [2, ["m8i"]]]);
    expect(findInLibrary(all, "m8i", by).found.map((x) => x.id)).toEqual([1, 2]);
    expect(findInLibrary(all, "lucy m8i", by).found.map((x) => x.id)).toEqual([1, 2]);
    expect(foundBy(all[0], "m8i", by.get(1))).toEqual(["m8i"]);
    expect(foundBy(all[1], "m8i", by.get(2))).toEqual([]);
    expect(foundBy(all[2], "m8i", undefined)).toEqual([]);
  });

  it("knows which producer was meant", () => {
    const [a, b, c] = [{ name: "sorrow" }, { name: "Sorrow" }, { name: "sorrows" }];
    expect(meantProducers([a, b, c], "sorrow")).toEqual([a, b]);
    expect(meantProducers([c], "sorr")).toEqual([c]);
    expect(meantProducers([a, c], "sorr")).toEqual([]);
  });

  it("finds nothing for an empty search, and caps a long list", () => {
    expect(findInLibrary([t(1, "a")], "  ").total).toBe(0);
    const many = Array.from({ length: LIBRARY_LIMIT + 5 }, (_, i) => t(i, "same"));
    const r = findInLibrary(many, "same");
    expect(r.found).toHaveLength(LIBRARY_LIMIT);
    expect(r.total).toBe(LIBRARY_LIMIT + 5);
  });
});

describe("own artists, albums and playlists", () => {
  it("finds library artists by their credited names, starting ones first", () => {
    const credits = { 1: ["Lucy Bedroque"], 2: ["Lucy Bedroque", "Otuka"], 3: ["Bedroque Lucy Tribute"] };
    const r = findOwnArtists(credits, "lucy");
    expect(r.map((a) => a.name)).toEqual(["Lucy Bedroque", "Bedroque Lucy Tribute"]);
    expect(r[0].songs).toBe(2);
    expect(findOwnArtists(credits, " ")).toEqual([]);
  });

  it("groups albums by first artist and title", () => {
    const all = [t(1, "a", "X", "Rumours"), t(2, "b", "X", "Rumours"), t(3, "c", "Y", "Rumours"), t(4, "d", "X", null)];
    const r = findOwnAlbums(all, "rumors", (x) => x.artist);
    expect(r.map((a) => [a.artist, a.title, a.songs])).toEqual([
      ["X", "Rumours", 2],
      ["Y", "Rumours", 1],
    ]);
  });

  it("finds playlists by name", () => {
    const lists = [{ name: "internet rap" }, { name: "Rap" }, { name: "chill" }];
    expect(findOwnPlaylists(lists, "rap").map((p) => p.name)).toEqual(["Rap", "internet rap"]);
  });
});

describe("saved marks on online results", () => {
  const t = (id: number, album: string | null) => ({ id, album }) as unknown as Track;
  const keys = libraryKeys(
    { 1: ["Lucy Bedroque", "m8i"], 2: ["Otuka"] },
    [t(1, "Unalive"), t(2, null)],
    (tr) => (tr.id === 1 ? "Lucy Bedroque" : "Otuka"),
    ["https://music.youtube.com/playlist?list=PLabc123", "soundcloud.com/milly/sets/Digicore"],
  );

  it("marks an artist by exact name, ignoring case", () => {
    expect(inLibrary({ site: "youtube", id: "UC1", name: "lucy bedroque" }, keys, "artists")).toBe(true);
    expect(inLibrary({ site: "youtube", id: "UC2", name: "Lucy" }, keys, "artists")).toBe(false);
  });

  it("marks an album only with the same title and first artist", () => {
    expect(inLibrary({ site: "youtube", id: "M", title: "UNALIVE", artist: "Lucy Bedroque, m8i" }, keys, "albums")).toBe(true);
    expect(inLibrary({ site: "youtube", id: "M", title: "Unalive", artist: "Someone" }, keys, "albums")).toBe(false);
    expect(inLibrary({ site: "youtube", id: "M", title: "Unalive" }, keys, "albums")).toBe(false);
  });

  it("marks a playlist saved from the same link", () => {
    expect(inLibrary({ site: "youtube", id: "PLabc123" }, keys, "playlists")).toBe(true);
    expect(inLibrary({ site: "soundcloud", id: "milly/sets/digicore" }, keys, "playlists")).toBe(true);
    expect(inLibrary({ site: "youtube", id: "PLother" }, keys, "playlists")).toBe(false);
    expect(playlistKey("https://www.youtube.com/watch?v=x&list=PLz")).toBe("youtube:PLz");
  });
});
