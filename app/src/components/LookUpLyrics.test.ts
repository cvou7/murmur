import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import LookUpLyrics from "./LookUpLyrics.svelte";
import { LyricsStore, type LyricsSong } from "../lib/lyrics.svelte";
import { Undo } from "../lib/undo.svelte";

const SONG: LyricsSong = { kind: "track", track_id: 7, title: "Messy name", artist: "Someone", duration: 100 };
const HIT = {
  source: "lrclib",
  id: "3",
  title: "Real name",
  artist: "Someone",
  album: null,
  duration: 101,
  kind: "line",
  lyrics: { synced: [{ time: 1, text: "made up line" }], plain: "made up line", instrumental: false },
};

let calls: { url: string; body: any }[] = [];

beforeEach(() => {
  calls = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ url, body });
      const answer = url.endsWith("/lookup") ? { results: body.as ? [HIT] : [], failed: [] } : { undo: 0 };
      return new Response(JSON.stringify(answer), { status: 200 });
    }),
  );
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("Look up lyrics", () => {
  it("searches the typed names, shows the words and uses the pick, with Undo", async () => {
    const lyrics = new LyricsStore(false);
    lyrics.undo = new Undo();
    lyrics.lookingUp = SONG;
    render(LookUpLyrics, { lyrics, song: SONG });
    await screen.findByText(/Nothing found/);

    await fireEvent.input(screen.getByLabelText("Title"), { target: { value: "Real name" } });
    await fireEvent.click(screen.getByRole("button", { name: "Search" }));
    await fireEvent.click(await screen.findByRole("button", { name: /Real name · Someone/ }));
    expect(screen.getByText("made up line")).toBeTruthy();
    expect(calls.at(-1)?.body).toEqual({ track_id: 7, as: { title: "Real name", artist: "Someone" } });

    await fireEvent.click(screen.getByRole("button", { name: "Use these" }));
    await waitFor(() => expect(lyrics.lookingUp).toBeNull());
    expect(calls.at(-1)?.body).toEqual({ track_id: 7, pick: { source: "lrclib", id: "3" } });

    await lyrics.undo.undo();
    expect(calls.at(-1)).toMatchObject({ url: expect.stringContaining("/pick/undo"), body: { track_id: 7, undo: 0 } });
  });
});
