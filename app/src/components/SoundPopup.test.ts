import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import SoundPopup from "./SoundPopup.svelte";
import { SoundStore } from "../lib/sound.svelte";

let sent: any[] = [];
let state: any;

beforeEach(() => {
  sent = [];
  state = { eq_on: false, eq: Array(10).fill(0), speed: 1, keep_pitch: true, normalizing: false, target_lufs: -18, crossfade: false, crossfade_secs: 4 };
  vi.stubGlobal(
    "fetch",
    vi.fn(async (_: RequestInfo | URL, init?: RequestInit) => {
      if (init?.body) {
        const change = JSON.parse(String(init.body));
        sent.push(change);
        state = { ...state, ...change };
      }
      return new Response(JSON.stringify(state), { status: 200 });
    }),
  );
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  document.body.innerHTML = "";
});

function open() {
  const anchor = document.body.appendChild(document.createElement("button"));
  const onClose = vi.fn();
  const onAll = vi.fn();
  render(SoundPopup, { props: { sound: new SoundStore(), anchor, onAll, onClose } });
  return { anchor, onClose, onAll };
}

describe("sound popup", () => {
  it("changes the equalizer, speed and crossfade", async () => {
    open();
    expect(screen.queryByLabelText("31 Hz")).toBeNull();
    await fireEvent.click(screen.getByRole("checkbox", { name: /Equalizer/ }));
    await fireEvent.change(await screen.findByLabelText("31 Hz"), { target: { value: "6" } });
    expect(screen.queryByText("Preserve pitch")).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "1.25×" }));
    await screen.findByText("Preserve pitch");
    await fireEvent.click(screen.getByRole("checkbox", { name: /Crossfade/ }));
    await fireEvent.change(await screen.findByLabelText("Fade length"), { target: { value: "8" } });
    await waitFor(() => expect(sent).toHaveLength(5));
    expect(sent[0]).toEqual({ eq_on: true });
    expect(sent[2]).toEqual({ speed: 1.25 });
    expect(sent[4]).toEqual({ crossfade_secs: 8 });
  });

  it("closes on Escape and on a press elsewhere, not on one inside or on its button", async () => {
    const { anchor, onClose } = open();
    await fireEvent.pointerDown(screen.getByRole("dialog"));
    await fireEvent.pointerDown(anchor);
    expect(onClose).not.toHaveBeenCalled();
    await fireEvent.pointerDown(document.body);
    expect(onClose).toHaveBeenCalledTimes(1);
    await fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  it("leaves Escape to the preset list while that is open", async () => {
    state.eq_on = true;
    const { onClose } = open();
    await fireEvent.click(await screen.findByRole("button", { name: "Preset: Flat" }));
    await fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    expect(screen.queryByRole("menu")).toBeNull();
    expect(onClose).not.toHaveBeenCalled();
  });
});
