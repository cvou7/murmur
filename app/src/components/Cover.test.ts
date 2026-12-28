import { fireEvent, render } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import { blendHsl } from "../lib/accent";
import Cover from "./Cover.svelte";

const sources = (el: HTMLElement) => [...el.querySelectorAll("img")].map((i) => i.getAttribute("src"));

describe("blending along a crossfade", () => {
  it("keeps the old cover under the new one only while fading", async () => {
    const { container, rerender } = render(Cover, { src: "a.jpg", blend: 0 });
    await rerender({ src: "b.jpg", blend: 4 });
    expect(sources(container)).toEqual(["a.jpg", "b.jpg"]);
    await rerender({ src: "b.jpg", blend: 0 });
    expect(sources(container)).toEqual(["b.jpg"]);
    // A skip is a plain swap.
    await rerender({ src: "c.jpg", blend: 0 });
    expect(sources(container)).toEqual(["c.jpg"]);
  });

  it("falls back to the plain fade when a look can't be drawn", async () => {
    const { container, rerender } = render(Cover, { src: "a.jpg", blend: 0, look: "onion" });
    // No picture ever loads here, so there's nothing to draw from.
    HTMLImageElement.prototype.decode = () => Promise.reject(new Error("no picture"));
    await rerender({ src: "b.jpg", blend: 4, look: "onion" });
    await vi.waitFor(() => expect(container.querySelector("img.coming")).not.toBeNull());
    expect(container.querySelector("canvas")).toBeNull();
    expect(sources(container)).toEqual(["a.jpg", "b.jpg"]);
  });

  it("leaves out an old cover that never loaded", async () => {
    const { container, rerender } = render(Cover, { src: "missing.jpg", blend: 0 });
    await fireEvent.error(container.querySelector("img")!);
    await rerender({ src: "b.jpg", blend: 4 });
    expect(sources(container)).toEqual(["b.jpg"]);
  });

  it("turns the accent the short way round", () => {
    expect(blendHsl("hsl(350 60% 70%)", "hsl(30 40% 60%)", 0.5)).toBe("hsl(10 50% 65%)");
    expect(blendHsl("hsl(350 60% 70%)", "hsl(30 40% 60%)", 1)).toBe("hsl(30 40% 60%)");
  });
});
