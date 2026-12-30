import { fireEvent, render } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";

const post = vi.hoisted(() => vi.fn(async () => ({ songs: [], refreshing: false, error: null })));
vi.mock("../lib/api", async (real) => ({ ...(await real<object>()), post }));
vi.mock("../lib/library.svelte", () => ({ useLibrary: () => ({}) }));
vi.mock("../lib/player.svelte", () => ({ usePlayer: () => null }));
vi.mock("../lib/playlists.svelte", () => ({ usePlaylists: () => ({}) }));
vi.mock("../lib/ratings.svelte", () => ({ useRatings: () => null }));
vi.mock("../lib/privacy.svelte", () => ({ usePrivacy: () => null }));
vi.mock("../lib/battle.svelte", () => ({ useBattles: () => null }));
vi.mock("../lib/later.svelte", () => ({ useLater: () => null }));
vi.mock("../lib/artists.svelte", async (real) => ({ ...(await real<object>()), useArtists: () => null }));

import Recommended from "./Recommended.svelte";

// The list measures itself; jsdom can't.
globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
};

const show = (recommendedFolded: boolean) =>
  render(Recommended, { playlist: { id: 1, name: "Gym", created_at: "2026-01-02T03:04:05Z" }, trackIds: [1], view: { recommendedFolded } as never });

describe("recommended songs", () => {
  it("asks for nothing while folded away", async () => {
    show(true);
    await new Promise((r) => setTimeout(r, 10));
    expect(post).not.toHaveBeenCalled();
  });
  it("asks once open", async () => {
    show(false);
    await vi.waitFor(() => expect(post).toHaveBeenCalledOnce());
  });
  it("shows ten, then up to twenty", async () => {
    const songs = Array.from({ length: 20 }, (_, i) => ({ url: `u${i}`, title: `Song ${i}`, artist: null, reason: "Goes with it" }));
    post.mockResolvedValue({ songs, refreshing: false, error: null } as never);
    const { getByText, queryByText } = show(false);
    await vi.waitFor(() => getByText("Song 9"));
    expect(queryByText("Song 10")).toBeNull();
    await fireEvent.click(getByText("Show more"));
    getByText("Song 19");
  });
  it("asks again when the playlist changes, without asking for another list", async () => {
    post.mockClear();
    const { rerender } = show(false);
    await vi.waitFor(() => expect(post).toHaveBeenCalledOnce());
    await rerender({ trackIds: [1, 2] });
    await vi.waitFor(() => expect(post).toHaveBeenCalledTimes(2));
    expect(post).toHaveBeenLastCalledWith("/api/discovery/recommend", expect.objectContaining({ track_ids: [1, 2], refresh: false }));
  });
});
