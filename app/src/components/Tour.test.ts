import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import Tour from "./Tour.svelte";
import { offerTour, placeCard, startTour, tour, tourSteps } from "../lib/tour.svelte";

const ALL = ["search", "downloads", "playlists", "playlist_import", "playback", "lyrics", "palette"];
const PAGES = ["Songs", "Listen later", "Discover"];
const props = { modules: ALL, pages: PAGES };
let welcome = { pending: false, tour: true };
let calls: string[] = [];

beforeEach(() => {
  calls = [];
  tour.open = false;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      calls.push(`${init?.method ?? "GET"} ${String(input)}`);
      return new Response(JSON.stringify(welcome), { status: 200 });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("tour", () => {
  it("is offered only when owed and the welcome is closed", async () => {
    for (const w of [{ pending: true, tour: true }, { pending: false, tour: false }]) {
      welcome = w;
      await offerTour();
      expect(tour.open).toBe(false);
    }
    welcome = { pending: false, tour: true };
    await offerTour();
    expect(tour.open).toBe(true);
  });

  it("leaves out what a switched-off module would show", () => {
    const ids = (m: string[]) => tourSteps(m, null, PAGES).map((s) => s.id);
    expect(ids(ALL)).toEqual(["search", "save", "nowplaying", "fullscreen", "playlists", "pages"]);
    expect(ids([])).toEqual([]);
    expect(ids(["playback"])).toEqual(["save", "nowplaying", "fullscreen", "pages"]);
    expect(tourSteps(["search"])[1].text).not.toContain("download");
  });

  it("leaves out a step whose every part is hidden", () => {
    const ids = (...gone: string[]) => tourSteps(ALL, "track", PAGES, gone).map((s) => s.id);
    expect(ids("search", "fullscreen-button")).toEqual(["save", "nowplaying", "playlists", "pages"]);
    // A closed panel is still pointed at by its button.
    expect(ids("library", "nowplaying")).toHaveLength(6);
    expect(ids("library", "library-toggle")).not.toContain("playlists");
  });

  it("speaks of the song only when there is one", () => {
    const save = (song: "stream" | "track" | null) => tourSteps(ALL, song)[1];
    expect(save(null).targets).toEqual([]);
    expect(save(null).text).toContain("any song");
    expect(save("stream")).toMatchObject({ targets: ["now-song"], text: expect.stringContaining("download it") });
    expect(save("track").text).not.toContain("download");
  });

  it("moves on from searching once a song starts, not for one already on", async () => {
    startTour();
    const view = render(Tour, { ...props, sounding: true });
    screen.getByRole("dialog", { name: "Tour, step 1 of 6" });
    await view.rerender({ sounding: false });
    await view.rerender({ sounding: true, song: "stream" });
    screen.getByRole("dialog", { name: "Tour, step 2 of 6" });
  });

  it("steps forward and back, and ends for good when done", async () => {
    startTour();
    render(Tour, props);
    expect(screen.queryByRole("button", { name: "Back" })).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Next" }));
    screen.getByRole("dialog", { name: "Tour, step 2 of 6" });
    await fireEvent.click(screen.getByRole("button", { name: "Back" }));
    for (let i = 0; i < 5; i++) await fireEvent.keyDown(screen.getByRole("dialog"), { key: "ArrowRight" });
    screen.getByRole("dialog", { name: "Tour, step 6 of 6" });
    expect(calls).toEqual([]);
    await fireEvent.click(screen.getByRole("button", { name: "Done" }));
    expect(tour.open).toBe(false);
    await waitFor(() => expect(calls).toEqual(["DELETE /api/welcome/tour"]));
  });

  it("is skipped by its button or Escape, and leaves shortcuts to the app", async () => {
    startTour();
    render(Tour, props);
    const behind = vi.fn();
    window.addEventListener("keydown", behind);
    await fireEvent.keyDown(screen.getByRole("dialog"), { key: "k", ctrlKey: true });
    expect(behind).toHaveBeenCalledTimes(1);
    await fireEvent.keyDown(screen.getByRole("dialog"), { key: " " });
    await fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    window.removeEventListener("keydown", behind);
    expect(behind).toHaveBeenCalledTimes(1);
    expect(tour.open).toBe(false);
    cleanup();
    startTour();
    render(Tour, props);
    await fireEvent.click(screen.getByRole("button", { name: "Skip" }));
    expect(tour.open).toBe(false);
  });

  it("keeps its card inside the window", () => {
    const card = { width: 320, height: 140 };
    const view = { width: 900, height: 560 };
    const at = (left: number, top: number, width: number, height: number) => placeCard({ left, top, width, height }, card, view, 12);
    // Below the search box; above the player bar; beside a full-height panel.
    expect(at(250, 6, 400, 36)).toEqual({ left: 290, top: 54 });
    expect(at(850, 510, 32, 32)).toEqual({ left: 568, top: 358 });
    expect(at(4, 52, 280, 400).left).toBe(296);
    expect(at(620, 52, 276, 400).left).toBe(288);
    expect(placeCard(null, card, view, 12)).toEqual({ left: 290, top: 210 });
  });
});
