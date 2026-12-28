// An album in the expanded library: the whole release is listed
// once its site answers, with the songs you don't have shown quietly.
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import ExpandedAlbum from "./ExpandedAlbum.svelte";
import type { Release, SearchResult } from "../lib/types";
import type { View } from "../lib/view.svelte";

const song = (title: string, id: number | null): SearchResult => ({
  url: `https://music.youtube.com/watch?v=${title}`,
  source_id: title,
  title,
  artist: "Ann",
  album: "Salt Hours",
  duration: 60,
  cover_url: null,
  library: id == null ? null : { track_id: id, downloaded: false },
  artist_page: null,
  artists: [],
  release_page: null,
  plays: null,
  track_number: null,
  local: false,
});

const release = (tracks: SearchResult[], link: string): Release => ({
  site: "local",
  id: "Ann\u001fSalt Hours",
  title: "Salt Hours",
  kind: "album",
  year: 2021,
  artist: "Ann",
  artist_page: null,
  cover_url: null,
  tracks,
  track_count: tracks.length,
  link,
  partial: false,
});

vi.mock("../lib/pages", async (actual) => ({
  ...(await actual<typeof import("../lib/pages")>()),
  localAlbum: vi.fn(async () => release([song("Fern", 1)], "")),
  withWholeRelease: vi.fn(async () => release([song("Fern", 1), song("Glass", null)], "https://music.youtube.com/browse/x")),
}));
const { addMany, playItems } = vi.hoisted(() => ({
  addMany: vi.fn(async (list: unknown[]) => list.map((_, i) => ({ id: 100 + i, file_path: null }))),
  playItems: vi.fn(),
}));
vi.mock("../lib/library.svelte", () => ({ useLibrary: () => ({ version: 0, downloads: {}, downloadsOn: false, say() {}, addMany, isGone: () => false }) }));
vi.mock("../lib/player.svelte", async (actual) => ({
  ...(await actual<typeof import("../lib/player.svelte")>()),
  usePlayer: () => ({ setShuffle() {}, playItems, isCurrentSong: () => false, current: null, playing: false }),
}));
vi.mock("../lib/artists.svelte", async (actual) => ({
  ...(await actual<typeof import("../lib/artists.svelte")>()),
  useArtists: () => ({ noteRows() {}, creditsOf: () => [], known: () => null }),
}));

// jsdom has no ResizeObserver, which reading a width needs.
vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
afterEach(cleanup);

describe("an expanded album", () => {
  it("lists the whole release and says how much of it is yours", async () => {
    render(ExpandedAlbum, {
      view: {} as View,
      album: {
        title: "Salt Hours",
        artist: "Ann",
        compilation: false,
        loose: false,
        kind: "album",
        tracks: [1],
        added_at: "",
        released: null,
      },
    });
    expect(await screen.findByRole("button", { name: "Add Glass to library" })).toBeTruthy();
    expect(screen.queryByText(/in your library\./)).toBeNull();
    expect(screen.getByText("Ann · 2021 · 2 songs")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Add Fern to library" })).toBeNull();

    // Play queues the whole release, yours and the rest.
    await fireEvent.click(screen.getByRole("button", { name: "Play Salt Hours" }));
    expect(playItems.mock.calls[0][0]).toMatchObject([{ url: expect.stringContaining("Fern") }, { url: expect.stringContaining("Glass") }]);

    await fireEvent.click(screen.getByRole("button", { name: "Add all to library" }));
    expect(addMany.mock.calls[0][0]).toHaveLength(1);
    await waitFor(() => expect(screen.queryByRole("button", { name: "Add all to library" })).toBeNull());
  });
});
