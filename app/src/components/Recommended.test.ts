import { render } from "@testing-library/svelte";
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
  render(Recommended, { playlist: { id: 1, name: "Gym" }, trackIds: [1], view: { recommendedFolded } as never });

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
});
