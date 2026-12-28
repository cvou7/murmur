// Edit layout, in the whole window.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import Shell from "./Shell.svelte";
import { startTour, tour } from "../lib/tour.svelte";
import { DEFAULT_LAYOUT, dock, popOut } from "../lib/layout";
import { View } from "../lib/view.svelte";

const TRACK = {
  id: 7,
  source: "youtube",
  source_id: "abcdefghijk",
  source_url: null,
  title: "A song",
  artist: "Someone",
  file_path: "C:/music/a.opus",
  format: "opus",
  added_at: "2026-12-01T00:00:00Z",
};

const PLAYER_STATE = {
  current: { uid: 1, kind: "track", track_id: 7, title: "A song", artist: "Someone", duration: 200, cover_url: null },
  index: 0,
  position: 12,
  duration: 200,
  playing: false,
  loading: false,
  starting: false,
  volume: 80,
  muted: false,
  shuffle: false,
  repeat: "off",
  has_next: false,
  queue_length: 1,
  queue_version: 1,
  error: null,
  queue: [{ uid: 1, kind: "track", track_id: 7, title: "A song", artist: "Someone", duration: 200, cover_url: null }],
};

class FakeEventSource {
  static CLOSED = 2;
  readyState = 1;
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  addEventListener() {}
  close() {}
}

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

beforeEach(() => {
  localStorage.clear();
  vi.stubGlobal("CSS", { escape: (s: string) => s });
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL) => {
      const u = String(input);
      const body = u.includes("/api/playback/state")
        ? PLAYER_STATE
        : u.includes("/api/playback/waveform")
          ? { status: "computing" }
          : u.includes("/api/playlists/unavailable")
            ? { songs: [] }
            : u.includes("/api/playlists")
              ? { playlists: [], folders: [], site_playlists: [] }
              : u.includes("/api/playback/devices")
                ? { devices: [], chosen: null, missing: false }
              : u.includes("/api/ratings")
                ? { ratings: [], skipped: [] }
                : u.includes("/api/downloads")
                  ? { jobs: [] }
                  : { tracks: [TRACK], total: 1 };
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => {
  tour.open = false;
  cleanup();
  vi.unstubAllGlobals();
});

const ON = ["playback", "ratings", "palette", "layout", "artists", "playlists", "downloads"];
const stored = () => JSON.parse(localStorage.getItem("murmur.layout") ?? "{}");
const handle = (id: string) => document.querySelector<HTMLElement>(`[data-handle="${id}"]`)!;
/** A press that doesn't move: a click on a piece. */
async function press(el: HTMLElement) {
  await fireEvent.pointerDown(el, { button: 0, pointerId: 1, clientX: 5, clientY: 5 });
  await fireEvent.pointerUp(el, { button: 0, pointerId: 1, clientX: 5, clientY: 5 });
}
async function startEditing() {
  await fireEvent.keyDown(window, { key: "k", ctrlKey: true });
  await fireEvent.input(await screen.findByRole("combobox"), { target: { value: "edit layout" } });
  await fireEvent.keyDown(screen.getByRole("combobox"), { key: "Enter" });
  await screen.findByRole("heading", { name: "Edit layout" });
}

describe("edit layout", () => {
  it("leaves no trace with its module off, and ignores a stored layout", async () => {
    localStorage.setItem("murmur.layout", JSON.stringify({ current: { hidden: ["bar.repeat"] } }));
    render(Shell, { view: new View(), modules: ON.filter((m) => m !== "layout") });
    expect(screen.getByRole("button", { name: /^Repeat/ })).toBeTruthy();
    await fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    await fireEvent.input(await screen.findByRole("combobox"), { target: { value: "edit layout" } });
    expect(screen.queryByText("Edit layout")).toBeNull();
  });

  it("hides a button on a click, keeps it hidden after a restart, and Ctrl+Z brings it back", async () => {
    const first = render(Shell, { view: new View(), modules: ON });
    await startEditing();
    await press(handle("bar.repeat"));
    await press(handle("page.downloads"));
    await press(handle("bar.play"));
    expect(stored().current.hidden).toEqual(["bar.repeat", "page.downloads"]);
    await fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    await waitFor(() => expect(stored().current.hidden).toEqual(["bar.repeat"]));
    // The keys act on the piece, not on the music.
    await fireEvent.keyDown(handle("card.lyrics") ?? handle("card.next"), { key: "Enter" });
    expect(stored().current.hidden).toHaveLength(2);
    await fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("heading", { name: "Edit layout" })).toBeNull());
    expect(screen.queryByRole("button", { name: /^Repeat/ })).toBeNull();
    first.unmount();
    render(Shell, { view: new View(), modules: ON });
    expect(screen.queryByRole("button", { name: /^Repeat/ })).toBeNull();
    expect(screen.getByRole("button", { name: "Play" })).toBeTruthy();
  });

  it("moves a piece with the arrow keys", async () => {
    render(Shell, { view: new View(), modules: ON });
    await startEditing();
    handle("card.title").focus();
    await fireEvent.keyDown(handle("card.title"), { key: "ArrowUp" });
    expect(stored().current.zones.cards.slice(0, 2)).toEqual(["card.title", "card.cover"]);
    await waitFor(() => expect(document.activeElement).toBe(handle("card.title")));
  });

  it("gives a part a panel of its own, which its X hides with Undo, and puts it back", async () => {
    vi.stubGlobal("innerWidth", 1600);
    render(Shell, { view: new View(), modules: ON });
    await startEditing();
    await fireEvent.click(screen.getByRole("button", { name: "Title and artist: give it a panel of its own" }));
    expect(stored().current.zones.columns).toContain("card.title");
    await fireEvent.click(screen.getByRole("button", { name: "Done" }));
    const own = await screen.findByRole("complementary", { name: "Title and artist" });
    expect(own.textContent).toContain("A song");
    expect(screen.getByRole("complementary", { name: "Now playing" }).textContent).not.toContain("A song");
    await fireEvent.click(screen.getByRole("button", { name: "Hide Title and artist" }));
    await waitFor(() => expect(screen.queryByRole("complementary", { name: "Title and artist" })).toBeNull());
    await fireEvent.click(await screen.findByRole("button", { name: "Undo" }));
    await screen.findByRole("complementary", { name: "Title and artist" });
    await startEditing();
    await fireEvent.click(screen.getByRole("button", { name: "Put Title and artist back in Now Playing" }));
    expect(stored().current.zones.columns).toBeUndefined();
  });

  it("the Queue button shows and hides the queue's own panel", async () => {
    vi.stubGlobal("innerWidth", 1600);
    localStorage.setItem("murmur.layout", JSON.stringify({ current: dock(DEFAULT_LAYOUT, "card.next", "panel.library", "below") }));
    const view = new View();
    render(Shell, { view, modules: ON });
    const button = await screen.findByRole("button", { name: "Queue" });
    await screen.findByRole("complementary", { name: "Queue" });
    await fireEvent.click(button);
    await waitFor(() => expect(screen.queryByRole("complementary", { name: "Queue" })).toBeNull());
    expect(view.queueOpen).toBe(false);
    await fireEvent.click(button);
    await screen.findByRole("complementary", { name: "Queue" });
  });

  it("a part whose panel has no room is in Now Playing meanwhile", async () => {
    vi.stubGlobal("innerWidth", 1000);
    localStorage.setItem("murmur.layout", JSON.stringify({ current: popOut(DEFAULT_LAYOUT, "card.title") }));
    render(Shell, { view: new View(), modules: ON });
    await waitFor(() => expect(screen.getByRole("complementary", { name: "Now playing" }).textContent).toContain("A song"));
    expect(screen.queryByRole("complementary", { name: "Title and artist" })).toBeNull();
  });

  it("sets sizes and switches to a ready-made layout, with Undo", async () => {
    const view = new View();
    render(Shell, { view, modules: ON });
    await startEditing();
    await fireEvent.click(screen.getByRole("button", { name: "Roomy" }));
    expect(document.documentElement.dataset.density).toBe("roomy");
    await fireEvent.click(screen.getByRole("button", { name: "More songs" }));
    expect([stored().current.density, stored().current.bar, view.nowPlaying]).toEqual(["compact", "slim", false]);
    await fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    await waitFor(() => expect([stored().current.density, view.nowPlaying]).toEqual(["roomy", true]));
    cleanup();
    expect(document.documentElement.dataset.density).toBeUndefined();
  });

  it("leaves Alt+Left to Back: the piece stays put and editing ends", async () => {
    const view = new View();
    view.go("songs");
    view.go("downloads");
    render(Shell, { view, modules: ON });
    await startEditing();
    await fireEvent.keyDown(handle("top.nav"), { key: "ArrowLeft", altKey: true });
    expect(view.screen).toBe("songs");
    await waitFor(() => expect(screen.queryByRole("heading", { name: "Edit layout" })).toBeNull());
    expect(stored().current?.zones?.topRight).toBeUndefined();
  });

  it("is never under the tour: one makes way for the other", async () => {
    render(Shell, { view: new View(), modules: ON });
    await startEditing();
    startTour();
    await screen.findByRole("dialog", { name: /^Tour/ });
    expect(screen.queryByRole("heading", { name: "Edit layout" })).toBeNull();
    await startEditing();
    expect(screen.queryByRole("dialog", { name: /^Tour/ })).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Done" }));
    screen.getByRole("dialog", { name: /^Tour/ });
  });

  it("saves a layout, goes back to the default, and switches to it again", async () => {
    const view = new View();
    render(Shell, { view, modules: ON });
    await startEditing();
    await press(handle("bar.shuffle"));
    await press(handle("panel.library"));
    expect(view.panelHidden).toBe(true);
    await fireEvent.click(screen.getByRole("button", { name: "Save this layout" }));
    const name = await screen.findByRole("textbox", { name: "Layout name" });
    await fireEvent.input(name, { target: { value: "Small" } });
    await fireEvent.keyDown(name, { key: "Enter" });
    await fireEvent.click(screen.getByRole("button", { name: "Default" }));
    expect(view.panelHidden).toBe(false);
    expect(stored().current.hidden).toEqual([]);
    await fireEvent.click(await screen.findByRole("button", { name: "Small" }));
    expect(view.panelHidden).toBe(true);
    expect(stored().current.hidden).toEqual(["bar.shuffle"]);
    // Going to a page ends editing.
    view.go("settings");
    await waitFor(() => expect(screen.queryByRole("heading", { name: "Edit layout" })).toBeNull());
  });

  it("puts pages in the top bar or its menu, and hides the search but not Settings", async () => {
    render(Shell, { view: new View(), modules: [...ON, "search"] });
    const views = () => [...document.querySelectorAll<HTMLElement>('nav[aria-label="Views"] button')].map((b) => b.getAttribute("aria-label"));
    expect(views()).toEqual(["Songs", "Downloads", "History"]);
    await startEditing();
    const main = screen.getByRole("button", { name: "Main views" });
    expect(screen.getByRole("button", { name: "All views" }).getAttribute("aria-pressed")).toBe("true");
    await fireEvent.click(main);
    expect(main.getAttribute("aria-pressed")).toBe("true");
    // Out of the menu, to the end of the icons, then Songs into the menu.
    await fireEvent.keyDown(handle("page.downloads"), { key: "ArrowLeft" });
    await fireEvent.keyDown(handle("page.songs"), { key: "ArrowRight" });
    await fireEvent.keyDown(handle("page.songs"), { key: "ArrowRight" });
    expect(main.getAttribute("aria-pressed")).toBe("false");
    await press(handle("top.nav"));
    await press(handle("top.search"));
    await press(handle("top.settings"));
    expect(stored().current.hidden).toEqual(["top.nav", "top.search"]);
    await fireEvent.click(screen.getByRole("button", { name: "Done" }));
    expect(views()).toEqual(["Downloads", "Other views"]);
    expect(screen.queryByRole("searchbox")).toBeNull();
    expect(screen.queryByRole("button", { name: "Back" })).toBeNull();
    expect(screen.getByRole("button", { name: "Settings" })).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Other views" }));
    expect(screen.getByRole("menuitem", { name: "Songs" })).toBeTruthy();
  });

  it("keeps the full view's corner buttons in the user's order", async () => {
    localStorage.setItem(
      "murmur.layout",
      JSON.stringify({ current: { zones: { viewButtons: ["view.effects", "view.more", "view.video"] }, hidden: ["view.video"] } }),
    );
    const view = new View();
    render(Shell, { view, modules: [...ON, "react"] });
    await screen.findByRole("button", { name: "More for A song" });
    view.setMiniFull(true);
    await screen.findByRole("button", { name: "Close mini full view" });
    const names = [...document.querySelectorAll(".corners button")].map((b) => b.getAttribute("aria-label"));
    expect(names).toEqual(["Effects", "More for this song", "Close mini full view"]);
  });

  it("still rates with R when the rating is hidden", async () => {
    localStorage.setItem("murmur.layout", JSON.stringify({ current: { hidden: ["bar.rating"] } }));
    const { container } = render(Shell, { view: new View(), modules: ON });
    await screen.findByRole("button", { name: "More for A song" });
    expect(container.querySelector("footer .rating")).toBeNull();
    await fireEvent.keyDown(window, { key: "r" });
    await waitFor(() => expect(container.querySelector("footer .rating")).not.toBeNull());
  });
});
