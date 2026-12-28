import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import Shell from "./Shell.svelte";
import { View } from "../lib/view.svelte";

const TRACK = {
  id: 7,
  source: "youtube",
  source_id: "abcdefghijk",
  source_url: null,
  title: "Glue Song",
  artist: "beabadoobee",
  album: null,
  duration: 135,
  cover_url: null,
  file_path: "C:/music/a.opus",
  format: "opus",
  added_at: "2026-12-01T00:00:00Z",
};

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

class FakeEventSource {
  static CLOSED = 2;
  readyState = 1;
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  addEventListener() {}
  close() {}
}

let library: unknown[] = [TRACK];
const calls: { url: string; body: unknown }[] = [];

beforeEach(() => {
  localStorage.clear();
  calls.length = 0;
  library = [TRACK];
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  vi.stubGlobal("CSS", { escape: (s: string) => s });
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const u = String(input);
      if (init?.method === "POST") calls.push({ url: u, body: init.body ? JSON.parse(String(init.body)) : null });
      const body = u.includes("/api/playback/state")
        ? { current: null, queue: [], playing: false, shuffle: false, repeat: "off", volume: 80, muted: false, position: 0 }
        : u.includes("/api/playlists/unavailable")
          ? { songs: [] }
          : u.includes("/api/playlists")
            ? { playlists: [], folders: [], site_playlists: [] }
            : { tracks: library, total: library.length };
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const ctrlK = () => fireEvent.keyDown(document.body, { key: "k", ctrlKey: true });
const box = () => screen.getByRole("combobox", { name: "Find or do anything" }) as HTMLInputElement;
const options = () => screen.queryAllByRole("option").map((o) => o.textContent?.replace(/\s+/g, " ").trim() ?? "");

describe("command palette", () => {
  it("opens with Ctrl+K and closes with Escape", async () => {
    render(Shell, { view: new View(), modules: ["palette", "playback"] });
    await ctrlK();
    expect(document.activeElement).toBe(box());
    expect(options().join()).toContain("Songs");
    await fireEvent.keyDown(box(), { key: "Escape" });
    expect(screen.queryByRole("dialog", { name: "Command palette" })).toBeNull();
  });

  it("leaves no trace when the module is off: Ctrl+K goes to the search box", async () => {
    render(Shell, { view: new View(), modules: ["search"] });
    await ctrlK();
    expect(screen.queryByRole("dialog", { name: "Command palette" })).toBeNull();
    expect(document.activeElement?.id).toBe("search-input");
  });

  it("finds a library song despite a typo and plays it with Enter", async () => {
    render(Shell, { view: new View(), modules: ["palette", "playback"] });
    await ctrlK();
    await fireEvent.input(box(), { target: { value: "gule song" } });
    await waitFor(() => expect(options()[0]).toContain("Glue Song"));
    await fireEvent.keyDown(box(), { key: "Enter" });
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/api/playback/play"))).toBe(true));
    expect(calls.find((c) => c.url.endsWith("/api/playback/play"))!.body).toMatchObject({ items: [{ track_id: 7 }], picked: true });
    expect(screen.queryByRole("dialog", { name: "Command palette" })).toBeNull();
  });

  it("queues with Shift+Enter", async () => {
    render(Shell, { view: new View(), modules: ["palette", "playback"] });
    await ctrlK();
    await fireEvent.input(box(), { target: { value: "glue" } });
    await waitFor(() => expect(options()[0]).toContain("Glue Song"));
    await fireEvent.keyDown(box(), { key: "Enter", shiftKey: true });
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/api/playback/queue/add"))).toBe(true));
  });

  it("opens a page, and switches a setting", async () => {
    const view = new View();
    render(Shell, { view, modules: ["palette", "playback", "downloads"] });
    await ctrlK();
    await fireEvent.input(box(), { target: { value: "downloads" } });
    await fireEvent.keyDown(box(), { key: "Enter" });
    expect(view.screen).toBe("downloads");
    await ctrlK();
    await fireEvent.input(box(), { target: { value: "wide wave" } });
    expect(view.wideWaveform).toBe(true);
    await fireEvent.keyDown(box(), { key: "Enter" });
    expect(view.wideWaveform).toBe(false);
  });

  it("opens the song's own menu with Tab", async () => {
    render(Shell, { view: new View(), modules: ["palette", "playback", "playlists"] });
    await ctrlK();
    await fireEvent.input(box(), { target: { value: "glue" } });
    await waitFor(() => expect(options()[0]).toContain("Glue Song"));
    await fireEvent.keyDown(box(), { key: "Tab" });
    expect(await screen.findByRole("menuitem", { name: /Add to queue/ })).toBeTruthy();
    expect(screen.getByRole("menuitem", { name: /Add to playlist/ })).toBeTruthy();
  });

  it("offers only what the modules that are on can do", async () => {
    render(Shell, { view: new View(), modules: ["palette"] });
    await ctrlK();
    for (const word of ["shuffle", "playlist", "download", "duplicates"]) {
      await fireEvent.input(box(), { target: { value: word } });
      expect(options()).toEqual([]);
    }
  });

  it("finds the settings of the features that are on", async () => {
    const all = ["downloads", "playback", "palette", "highlights", "subsonic", "extension", "sound"];
    render(Shell, { modules: all, view: new View() });
    await ctrlK();
    for (const [typed, title] of [
      ["highlights", "Highlights settings"],
      ["phone", "Phone apps settings"],
      ["extension", "Browser extension settings"],
      ["frosted", "Surface"],
      ["mosaic", "Cover change"],
    ]) {
      await fireEvent.input(box(), { target: { value: typed } });
      await waitFor(() => expect(options().join("|")).toContain(title));
    }
    cleanup();
    render(Shell, { modules: ["downloads", "palette"], view: new View() });
    await ctrlK();
    await fireEvent.input(box(), { target: { value: "highlights" } });
    await waitFor(() => expect(options()).toEqual([]));
  });

  it("works with an empty library", async () => {
    library = [];
    render(Shell, { view: new View(), modules: ["palette", "playback", "playlists", "search"] });
    await ctrlK();
    await fireEvent.input(box(), { target: { value: "anything at all" } });
    expect(options()).toEqual(["Search online for “anything at all”"]);
    for (const key of ["ArrowDown", "ArrowUp", "PageDown", "PageUp", "Tab"]) await fireEvent.keyDown(box(), { key });
    await fireEvent.input(box(), { target: { value: "" } });
    expect(options().join()).toContain("New playlist");
  });

  it("offers to open a pasted link", async () => {
    render(Shell, { view: new View(), modules: ["palette", "search"] });
    await ctrlK();
    await fireEvent.input(box(), { target: { value: "https://soundcloud.com/a/sets/b" } });
    expect(options().at(-1)).toContain("Open this link");
  });

  it("finds a song that turned up since it was last open", async () => {
    render(Shell, { view: new View(), modules: ["palette", "playback"] });
    await ctrlK();
    await fireEvent.keyDown(box(), { key: "Escape" });
    library = [TRACK, { ...TRACK, id: 8, title: "Brand new one" }];
    await ctrlK();
    await fireEvent.input(box(), { target: { value: "brand new" } });
    await waitFor(() => expect(options()[0]).toContain("Brand new one"));
  });

  it("asks for a removed song but never queues it", async () => {
    library = [{ ...TRACK, source_gone: true, file_path: null, source_url: "https://www.youtube.com/watch?v=abcdefghijk" }];
    render(Shell, { view: new View(), modules: ["palette", "playback", "metadata"] });
    await ctrlK();
    await fireEvent.input(box(), { target: { value: "glue" } });
    await waitFor(() => expect(options()[0]).toContain("Removed from its site"));
    await fireEvent.keyDown(box(), { key: "Enter", shiftKey: true });
    expect(calls.some((c) => c.url.includes("/queue/"))).toBe(false);
  });

  it("says a song's file is missing and offers its info instead of playing", async () => {
    library = [{ ...TRACK, file_missing: true, source_url: null }];
    render(Shell, { view: new View(), modules: ["palette", "playback", "metadata"] });
    await ctrlK();
    await fireEvent.input(box(), { target: { value: "glue" } });
    await waitFor(() => expect(options()[0]).toContain("File missing"));
    expect(screen.getByRole("dialog", { name: "Command palette" }).textContent).toContain("song info");
  });

  it("closes on Escape before a view behind that takes Escape early", async () => {
    render(Shell, { view: new View(), modules: ["palette", "playback"] });
    const behind = vi.fn();
    window.addEventListener("keydown", behind, true);
    await ctrlK();
    behind.mockClear();
    await fireEvent.keyDown(box(), { key: "Escape" });
    window.removeEventListener("keydown", behind, true);
    expect(behind).not.toHaveBeenCalled();
    expect(screen.queryByRole("dialog", { name: "Command palette" })).toBeNull();
  });

  it("keeps every key from the player and the lists behind it", async () => {
    render(Shell, { view: new View(), modules: ["palette", "playback"] });
    await ctrlK();
    calls.length = 0;
    for (const e of [{ key: " " }, { key: "ArrowRight", ctrlKey: true }, { key: "ArrowLeft" }, { key: "r" }, { key: "?" }, { key: "Delete" }]) {
      await fireEvent.keyDown(box(), e);
    }
    expect(calls).toEqual([]);
  });

  it("closes with Ctrl+K, and leaves a composing keyboard alone", async () => {
    render(Shell, { view: new View(), modules: ["palette"] });
    await ctrlK();
    await fireEvent.keyDown(box(), { key: "Escape", isComposing: true });
    expect(box()).toBeTruthy();
    await fireEvent.keyDown(box(), { key: "k", ctrlKey: true, repeat: true });
    expect(box()).toBeTruthy();
    await fireEvent.keyDown(box(), { key: "k", ctrlKey: true });
    expect(screen.queryByRole("dialog", { name: "Command palette" })).toBeNull();
  });

  it("doesn't open over a dialog", async () => {
    render(Shell, { view: new View(), modules: ["palette"] });
    const dialog = document.createElement("div");
    dialog.setAttribute("aria-modal", "true");
    document.body.append(dialog);
    await ctrlK();
    expect(screen.queryByRole("combobox", { name: "Find or do anything" })).toBeNull();
    dialog.remove();
  });
});
