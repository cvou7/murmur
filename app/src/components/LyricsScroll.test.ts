import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { tick } from "svelte";
import LyricsCard from "./LyricsCard.svelte";
import { LyricsStore } from "../lib/lyrics.svelte";
import { Player } from "../lib/player.svelte";
import type { PlayerView, QueueItem } from "../lib/types";

// Lyrics the user scrolled by hand stay there until they ask to go back.

const SONG = { kind: "track", track_id: 7, title: "Song seven", artist: "Someone", duration: 100, uid: 1, cover_url: null } as QueueItem & { kind: "track" };
const synced = [
  { time: 10, text: "first" },
  { time: 20, text: "second" },
];
let position = 0;

beforeEach(() => {
  position = 12;
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => {
      const lyrics = { synced, plain: "first\nsecond", instrumental: false, source: "lrclib", note: null };
      return new Response(JSON.stringify({ state: "found", lyrics, want_search: false }), { status: 200 });
    }),
  );
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

async function scrolled(big: boolean) {
  const player = new Player();
  player.view = { current: SONG, playing: true, loading: false, position: 12, duration: 100, stop_after: false } as PlayerView;
  player.positionNow = () => position;
  const props = { player, item: SONG, lyrics: new LyricsStore(false), big };
  const view = render(LyricsCard, { props });
  const line = await screen.findByText("first");
  await fireEvent.wheel(line.closest(".lines")!);
  await screen.findByRole("button", { name: "Back to current" });
  return { view, props, line };
}
const back = () => screen.queryByRole("button", { name: "Back to current" });

describe("lyrics scrolled by hand", () => {
  for (const [name, big] of [["the panel", false], ["full screen", true]] as const) {
    it(`stay put in ${name} until Back to current`, async () => {
      const { view, props } = await scrolled(big);
      vi.useFakeTimers();
      await fireEvent.wheel(document.querySelector(".lines")!);
      await vi.advanceTimersByTimeAsync(60_000);
      expect(back()).not.toBeNull();
      // The backend's next update: the same song, as a new object.
      await view.rerender({ ...props, item: { ...SONG } });
      await vi.advanceTimersByTimeAsync(500);
      expect(back()).not.toBeNull();
      await fireEvent.click(back()!);
      await tick();
      expect(back()).toBeNull();
    });
  }

  it("follow again for a new song", async () => {
    const { view, props } = await scrolled(false);
    await view.rerender({ ...props, item: { ...SONG, track_id: 8, uid: 2 } });
    await screen.findByText("first");
    expect(back()).toBeNull();
  });

  it("offer the way back before the first line is sung", async () => {
    position = 2;
    await scrolled(false);
    expect(back()).not.toBeNull();
  });
});
