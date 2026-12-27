import { beforeEach, describe, expect, it, vi } from "vitest";
import { localAlbum, localAlbumId, withWholeRelease, wholeRelease } from "./pages";
import type { ArtistKey, Release, SearchResult } from "./types";

const get = vi.hoisted(() => vi.fn());
vi.mock("./api", () => ({ get }));

const a: ArtistKey = { site: "youtube", id: "MPREb_a" };
const b: ArtistKey = { site: "youtube", id: "MPREb_b" };

const song = (title: string, trackId?: number): SearchResult =>
  ({ title, duration: 100, library: trackId == null ? null : { track_id: trackId, downloaded: false } }) as SearchResult;

const release = (tracks: SearchResult[], whole?: ArtistKey[]) =>
  ({ site: "youtube", id: "x", title: "Idols", tracks, track_count: tracks.length, whole }) as unknown as Release;

beforeEach(() => {
  get.mockReset();
});

describe("a library album naming more than one site release", () => {
  it("picks the release most songs are on", () => {
    expect(wholeRelease([{ release_page: a }, { release_page: b }, { release_page: b }, {}])).toEqual([b]);
    expect(wholeRelease([{ release_page: a }, { release_page: b }])).toEqual([a, b]);
    expect(wholeRelease([{}])).toEqual([]);
  });

  it("shows every song, a song from the other listing in its own place", async () => {
    get.mockResolvedValue(release([song("shiro"), song("flying dutchman", 2), song("overdose")]));
    const whole = await withWholeRelease(release([song("shiro", 1), song("flying dutchman", 2)], [b]), true);
    expect(whole.tracks.map((t) => [t.title, t.library?.track_id])).toEqual([
      ["shiro", 1],
      ["flying dutchman", 2],
      ["overdose", undefined],
    ]);
    expect(whole.track_count).toBe(3);
  });

  it("takes the fuller of two level releases", async () => {
    get.mockImplementation(async (url: string) =>
      url.includes("MPREb_a") ? release([song("one")]) : release([song("one"), song("two")]),
    );
    const whole = await withWholeRelease(release([song("one", 1)], [a, b]), true);
    expect(whole.tracks).toHaveLength(2);
    expect(whole.whole).toEqual([b]);
  });
});

describe("a library album's first load", () => {
  it("shows the songs without asking the sites who the artist is", async () => {
    const identity = vi.fn().mockResolvedValue({ partial: true, local_names: ["Osa"], name: "Osa" });
    const artists = {
      identity,
      local: async () => ({ name: "Osa", tracks: [] }),
      creditsOf: () => [],
    } as never;
    const page = await localAlbum(artists, localAlbumId("Osa", "Idols"));
    expect(identity).toHaveBeenCalledWith("local", "Osa", null, false, true);
    expect(page.partial).toBe(true);
  });
});
