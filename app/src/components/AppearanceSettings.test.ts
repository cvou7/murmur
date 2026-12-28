import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { View } from "../lib/view.svelte";
import AppearanceSettings from "./AppearanceSettings.svelte";

// jsdom has no ResizeObserver, which reading a width needs.
vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });

beforeEach(() => {
  localStorage.clear();
  // jsdom has no canvas to paint on.
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
});

afterEach(cleanup);

const show = (props: Partial<{ playbackOn: boolean; soundOn: boolean }> = {}) => {
  const view = new View();
  render(AppearanceSettings, { view, playbackOn: true, soundOn: true, ...props });
  return view;
};
const card = (name: string) => screen.getByRole("button", { name });

describe("Appearance's cards", () => {
  it("mark what is picked, and pick on a click", async () => {
    const view = show();
    expect(card("Dark").getAttribute("aria-pressed")).toBe("true");
    await fireEvent.click(card("Light"));
    await fireEvent.click(card("Outline"));
    await fireEvent.click(card("Rounder"));
    await fireEvent.click(card("Mosaic"));
    await fireEvent.click(card("Peaks"));
    expect([view.theme, view.surface, view.corners, view.coverLook, view.waveMeasure]).toEqual(["light", "outline", "rounder", "mosaic", "tops"]);
    expect(card("Light").getAttribute("aria-pressed")).toBe("true");
    expect(card("Dark").getAttribute("aria-pressed")).toBe("false");
  });

  it("show only the picked surface's sliders, and Reset once one has moved", async () => {
    const view = show();
    expect(screen.queryAllByRole("slider")).toHaveLength(0);
    await fireEvent.click(card("Liquid glass"));
    expect(screen.getAllByRole("slider")).toHaveLength(4);
    expect(screen.queryByRole("button", { name: "Reset" })).toBeNull();
    await fireEvent.input(screen.getByLabelText("Edge bend"), { target: { value: "20" } });
    expect(view.tuning).toEqual({ liquid: { bend: 20 } });
    await fireEvent.click(card("Seamless"));
    expect(screen.getAllByRole("slider")).toHaveLength(1);
    await fireEvent.click(card("Liquid glass"));
    await fireEvent.click(screen.getByRole("button", { name: "Reset" }));
    expect(view.tuning).toEqual({});
  });

  it("leave out what belongs to a module that's off", () => {
    show({ playbackOn: false, soundOn: false });
    for (const gone of ["Match the cover", "Mosaic", "Peaks"]) expect(screen.queryByRole("button", { name: gone })).toBeNull();
    expect(card("Light")).toBeTruthy();
  });

  it("the picker changes the custom colors as it's used", async () => {
    const view = show();
    expect(screen.queryByRole("button", { name: /^Main color/ })).toBeNull();
    await fireEvent.click(card("Custom"));
    await fireEvent.click(screen.getByRole("button", { name: /^Main color/ }));
    await fireEvent.input(screen.getByLabelText("Color code"), { target: { value: "#20406" } });
    expect(view.customMain).toBe("#12343b");
    await fireEvent.input(screen.getByLabelText("Color code"), { target: { value: "#204060" } });
    expect(view.customMain).toBe("#204060");
    await fireEvent.keyDown(screen.getByRole("slider", { name: "Vividness and brightness" }), { key: "ArrowUp", shiftKey: true });
    expect(view.customMain).not.toBe("#204060");
    await fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Use the cover's color" }));
    expect(view.customAccent).toBeNull();
    await tick();
    expect(screen.queryByRole("button", { name: "Use the cover's color" })).toBeNull();
  });
});
