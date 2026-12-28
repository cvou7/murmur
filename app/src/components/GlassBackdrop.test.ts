import { render } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import GlassBackdrop from "./GlassBackdrop.svelte";

/** Pictures that load when the test says so. */
let asked: { src: string; onload?: () => void; onerror?: () => void }[] = [];

beforeEach(() => {
  asked = [];
  vi.stubGlobal(
    "Image",
    class {
      onload?: () => void;
      onerror?: () => void;
      src = "";
      constructor() {
        asked.push(this);
      }
    },
  );
  // jsdom has no canvas to paint on.
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const layers = (c: HTMLElement) => c.querySelectorAll(".layer").length;
const pictures = (c: HTMLElement) => c.querySelectorAll("canvas").length;

describe("the glass theme's backdrop", () => {
  it("shows its plain look with nothing playing", async () => {
    const { container } = render(GlassBackdrop, { art: null });
    await tick();
    expect(layers(container)).toBe(1);
    expect(pictures(container)).toBe(0);
  });

  it("waits for a cover to load, and lays the next one over the old", async () => {
    const { container, rerender } = render(GlassBackdrop, { art: "/a" });
    await tick();
    expect(layers(container)).toBe(0);
    asked[0].onload!();
    await tick();
    expect(pictures(container)).toBe(1);

    await rerender({ art: "/b" });
    expect(pictures(container)).toBe(1);
    asked[1].onload!();
    await tick();
    expect(pictures(container)).toBe(2);
    // The new one has faded in: the old one goes.
    container.querySelectorAll(".layer")[1].dispatchEvent(new Event("animationend"));
    await tick();
    expect(pictures(container)).toBe(1);
  });

  it("loads a cover once, however often the player reports the same song", async () => {
    const { rerender } = render(GlassBackdrop, { art: "/a" });
    await tick();
    await rerender({ art: "/a" });
    expect(asked.length).toBe(1);
  });

  it("ignores a cover that loads after the song has changed", async () => {
    const { container, rerender } = render(GlassBackdrop, { art: "/a" });
    await tick();
    await rerender({ art: "/b" });
    asked[0].onload!();
    await tick();
    expect(layers(container)).toBe(0);
  });

  it("falls back to its plain look when a cover won't load", async () => {
    const { container } = render(GlassBackdrop, { art: "/a" });
    await tick();
    asked[0].onerror!();
    await tick();
    expect(layers(container)).toBe(1);
    expect(pictures(container)).toBe(0);
  });
});
