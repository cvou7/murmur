import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import Shell from "../components/Shell.svelte";
import { View } from "../lib/view.svelte";

beforeEach(() => {
  vi.stubGlobal(
    "ResizeObserver",
    class {
      observe() {}
      unobserve() {}
      disconnect() {}
    },
  );
  vi.stubGlobal(
    "fetch",
    vi.fn(async () => new Response("{}", { status: 404 })),
  );
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const section = (id: string) => document.querySelector<HTMLElement>(`[data-section="${id}"]`);

describe("Settings", () => {
  it("lists only the sections of modules that are on, and shows one at a time", async () => {
    const view = new View();
    view.go("settings");
    render(Shell, { view, modules: ["library"] });
    const list = await screen.findByRole("navigation", { name: "Settings sections" });
    expect([...list.querySelectorAll("button")].map((b) => b.textContent)).toEqual(["Appearance", "Library", "Backup and about"]);
    expect([section("appearance")!.hidden, section("library")!.hidden]).toEqual([false, true]);
    await fireEvent.click(screen.getByRole("button", { name: "Library" }));
    expect([section("appearance")!.hidden, section("library")!.hidden]).toEqual([true, false]);
  });

  it("search shows matches from any section, and Escape ends it", async () => {
    const view = new View();
    view.go("settings");
    render(Shell, { view, modules: ["library"] });
    const box = await screen.findByRole("searchbox", { name: "Search settings" });
    await fireEvent.input(box, { target: { value: "corners" } });
    expect([section("appearance")!.hidden, section("library")!.hidden]).toEqual([false, true]);
    await fireEvent.input(box, { target: { value: "zebra" } });
    await screen.findByText("No settings match “zebra”.");
    await fireEvent.keyDown(box, { key: "Escape" });
    await waitFor(() => expect(section("appearance")!.hidden).toBe(false));
    expect(document.querySelector("[data-miss]")).toBeNull();
  });

  it("is left by anything in the library panel, or its own button", async () => {
    // Not 404: that would mean the playlist is gone, and the view would drop it.
    vi.stubGlobal("fetch", vi.fn(async () => new Response("{}", { status: 500 })));
    const view = new View();
    view.go("songs");
    view.openPlaylist({ id: 1, name: "Winter mix" });
    render(Shell, { view, modules: ["library", "playlists"] });
    const button = await screen.findByRole("button", { name: "Settings" });
    await fireEvent.click(button);
    expect(view.screen).toBe("settings");
    expect(document.querySelector('[data-tour="library"]')).not.toBeNull();
    // The playlist that was open before is opened again, not taken as already showing.
    view.openPlaylist({ id: 1, name: "Winter mix" });
    expect(view.screen).toBe("playlist");
    await fireEvent.click(button);
    await fireEvent.click(button);
    expect(view.screen).toBe("playlist");
  });
});
