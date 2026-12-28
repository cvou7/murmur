import { cleanup, fireEvent, render } from "@testing-library/svelte";
import { afterEach, expect, it, vi } from "vitest";
import { Player } from "../lib/player.svelte";
import Waveform from "./Waveform.svelte";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it("can't be clicked while the loading dots show", async () => {
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  const state = { current: { uid: 1, kind: "track", track_id: 1, title: "Song", artist: null, cover_url: null, duration: 100 }, position: 1, duration: 100, playing: false, volume: 50, speed: 1, fade: null, queue: [] };
  // The shape never arrives.
  vi.stubGlobal(
    "fetch",
    vi.fn((input: RequestInfo | URL) =>
      String(input).includes("waveform") ? new Promise<Response>(() => {}) : Promise.resolve(new Response(JSON.stringify(state))),
    ),
  );
  const player = new Player();
  await player.load();
  const seek = vi.spyOn(player, "seekShown");
  const { getByRole } = render(Waveform, { player, variant: "wide" });
  const bar = getByRole("slider");
  expect(bar.dataset.shape).toBe("waiting");
  bar.setPointerCapture = () => {};
  await fireEvent.pointerDown(bar, { button: 0, clientX: 10 });
  await fireEvent.pointerUp(bar, { button: 0, clientX: 10 });
  expect(seek).not.toHaveBeenCalled();
  expect(bar.classList.contains("disabled")).toBe(true);
});
