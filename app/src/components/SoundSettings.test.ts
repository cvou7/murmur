import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import SoundSettings from "./SoundSettings.svelte";
import { SOUND_KEY, SoundStore } from "../lib/sound.svelte";

let sent: any[] = [];
let state: any;

beforeEach(() => {
  sent = [];
  state = { eq_on: false, eq: Array(10).fill(0), speed: 1, keep_pitch: false, normalizing: false, target_lufs: -18, crossfade: false, crossfade_secs: 4 };
  vi.stubGlobal(
    "fetch",
    vi.fn(async (_: RequestInfo | URL, init?: RequestInit) => {
      if (init?.body) {
        const change = JSON.parse(String(init.body));
        sent.push(change);
        state = { ...state, ...change, normalizing: change.normalize ?? state.normalizing };
      }
      return new Response(JSON.stringify(state), { status: 200 });
    }),
  );
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("sound settings", () => {
  it("keeps the bands and the target out of sight until switched on", async () => {
    render(SoundSettings, { context: new Map([[SOUND_KEY, new SoundStore()]]) });
    await screen.findByText("Equalizer");
    expect(screen.queryByLabelText("31 Hz")).toBeNull();
    expect(screen.queryByLabelText("Your loudness target")).toBeNull();
    await fireEvent.click(screen.getByRole("checkbox", { name: /Equalizer/ }));
    const bass = await screen.findByLabelText("31 Hz");
    await fireEvent.change(bass, { target: { value: "6" } });
    await fireEvent.click(screen.getByRole("button", { name: "1.25×" }));
    await fireEvent.click(screen.getByRole("checkbox", { name: /Normalize volume/ }));
    await screen.findByLabelText("Your loudness target");
    await waitFor(() => expect(sent).toHaveLength(4));
    expect(sent[0]).toEqual({ eq_on: true });
    expect(sent[2]).toEqual({ speed: 1.25 });
    expect(sent[3]).toEqual({ normalize: true });
    expect(screen.queryByLabelText("Fade length")).toBeNull();
    await fireEvent.click(screen.getByRole("checkbox", { name: /Crossfade/ }));
    await fireEvent.change(await screen.findByLabelText("Fade length"), { target: { value: "8" } });
    await waitFor(() => expect(sent.at(-1)).toEqual({ crossfade_secs: 8 }));
  });

  it("doesn't move a slider that's being dragged when an earlier answer arrives", async () => {
    const sound = new SoundStore();
    await sound.load();
    const first = sound.set({ speed: 1.25 });
    // The next drag starts before the answer is back.
    sound.holding = true;
    sound.eq[0] = 9;
    await first;
    expect(sound.eq[0]).toBe(9);
    await sound.set({ eq: [...sound.eq] });
    expect(sound.holding).toBe(false);
    expect(sound.eq[0]).toBe(9);
  });

  it("shows nothing with the module off", () => {
    render(SoundSettings);
    expect(screen.queryByText("Equalizer")).toBeNull();
  });
});
