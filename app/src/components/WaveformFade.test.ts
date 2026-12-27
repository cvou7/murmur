import { cleanup, render, waitFor } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { Player } from "../lib/player.svelte";
import Waveform from "./Waveform.svelte";

const song = (uid: number) => ({ uid, kind: "track", track_id: uid, title: `Song ${uid}`, artist: null, cover_url: null, duration: 100 });

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

/** The waveforms fetched while one song fades into the next. */
async function fetched(variant: "wide" | "plain") {
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  const asked: string[] = [];
  let state: any;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url.includes("waveform")) asked.push(url);
      return new Response(JSON.stringify(url.includes("waveform") ? { peaks: [10, 200] } : state));
    }),
  );
  const player = new Player();
  const update = async (uid: number, fade: number | null) => {
    state = { current: song(uid), position: 1, duration: 100, playing: false, volume: 50, speed: 1, fade, queue: [] };
    await player.load();
  };
  await update(1, null);
  render(Waveform, { player, variant });
  await update(2, 4);
  // More reports during the fade ask for nothing more.
  await update(2, 4);
  return asked;
}

describe("the waveform during a crossfade", () => {
  it("gets the next song's shape once, to blend into", async () => {
    const asked = await fetched("wide");
    await waitFor(() => expect(asked.filter((u) => u.endsWith("/waveform/2"))).toHaveLength(1));
  });

  it("leaves the player bar's plain line alone", async () => {
    expect(await fetched("plain")).toEqual([]);
  });
});
