import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import Shell from "../components/Shell.svelte";
import { View } from "../lib/view.svelte";

class FakeEventSource {
  static CLOSED = 2;
  readyState = 1;
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  addEventListener() {}
  close() {}
}

const ROOT = "D:\\Music\\Library";
const TRACK = {
  id: 7,
  source: "local",
  source_id: null,
  source_url: null,
  title: "Glass",
  artist: "Otuka",
  file_path: `${ROOT}\\rap\\glass.mp3`,
  format: "mp3",
  added_at: "2026-12-05T00:00:00Z",
  album: "Mirror Lake",
  duration: 200,
  cover_url: null,
};

const item = (id: number, title: string, status: string, extra: object = {}) => ({
  track_id: id,
  title,
  artist: "Otuka",
  root: ROOT,
  from: `${ROOT}\\rap\\${title}.mp3`,
  to: status === "move" ? `${ROOT}\\Otuka\\Mirror Lake\\${title}.mp3` : null,
  status,
  reason: status === "left" ? "Its artists need review in Resolve metadata first." : null,
  ...extra,
});

const PLAN = {
  items: [item(7, "Glass", "move"), item(8, "Paper", "move"), item(9, "Odd", "left")],
  to_move: 2,
  in_place: 5,
  left: 1,
};

let calls: { method: string; url: string; body: unknown }[] = [];
let runs: unknown[] = [];

beforeEach(() => {
  localStorage.clear();
  calls = [];
  runs = [];
  vi.stubGlobal("EventSource", FakeEventSource);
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
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      const sent = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, url, body: sent });
      let body: unknown = { tracks: [TRACK], total: 1 };
      if (url.endsWith("/api/organize"))
        body = {
          presets: [{ pattern: "{artist}/{album}/{track} {title}", label: "Artist / Album / 01 Title" }],
          pattern: "{artist}/{album}/{track} {title}",
          remove_empty: true,
          auto_downloads: false,
          folders: [ROOT],
          runs,
        };
      else if (url.includes("/api/organize/example")) body = { album: "Otuka\\Mirror Lake\\03 Glass.mp3", single: "Otuka\\Singles\\Paper Moon.mp3" };
      else if (url.endsWith("/api/organize/preview")) body = PLAN;
      else if (url.endsWith("/api/organize/settings")) body = { auto_downloads: (sent as { auto_downloads: boolean }).auto_downloads };
      else if (url.endsWith("/api/organize/run")) {
        const run = { id: 1, started_at: "2026-12-11T02:00:00Z", finished_at: "2026-12-11T02:00:01Z", pattern: "", scope: "Whole library", moved: 1, failed: [], folders_removed: 1, undone_at: null, moved_back: 0, undo_left: [] };
        runs = [run];
        body = run;
      } else if (url.includes("/api/downloads/settings")) body = { on_add: "ask" };
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("organize files", () => {
  it("leaves no trace when the module is off", async () => {
    const v = new View();
    v.go("settings");
    render(Shell, { view: v, modules: ["library"] });
    await screen.findByText("Missing files…");
    expect(screen.queryByText("Organize files…")).toBeNull();
  });

  it("previews, lets songs be left out, and moves only the rest", async () => {
    const v = new View();
    v.go("organize");
    render(Shell, { view: v, modules: ["library", "organize"] });
    expect(await screen.findByText("Otuka\\Mirror Lake\\03 Glass.mp3")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Preview" }));
    expect(await screen.findByText((_, el) => el?.tagName === "P" && /2 to move · 5 already in place · 1 stay where they are/.test(el.textContent ?? ""))).toBeTruthy();
    expect(screen.getByText("Its artists need review in Resolve metadata first.")).toBeTruthy();
    // Leave Paper out.
    const paper = screen.getByText("Paper").closest("li")!;
    await fireEvent.click(within(paper).getByRole("checkbox"));
    await fireEvent.click(screen.getByRole("button", { name: "Move 1 file" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Move" }));
    await waitFor(() => {
      const run = calls.find((c) => c.url.endsWith("/api/organize/run"));
      expect(run?.body).toEqual({ scope: { kind: "library" }, pattern: "{artist}/{album}/{track} {title}", only: [7], remove_empty: true });
    });
    expect(await screen.findByText(/Moved 1 file and removed 1 empty folder/)).toBeTruthy();
    expect(await screen.findByText("History")).toBeTruthy();
  });

  it("turns organizing new downloads on with the layout on screen", async () => {
    const v = new View();
    v.go("organize");
    render(Shell, { view: v, modules: ["library", "organize"] });
    const sw = await screen.findByRole("checkbox", { name: /Organize new downloads automatically/ });
    await fireEvent.click(sw);
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/organize/settings"))?.body).toEqual({
        auto_downloads: true,
        pattern: "{artist}/{album}/{track} {title}",
      }),
    );
  });

  it("opens for the songs picked in the song menu", async () => {
    const v = new View();
    v.openOrganize([7]);
    render(Shell, { view: v, modules: ["library", "organize"] });
    expect(await screen.findByText("1 selected song")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Preview" }));
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/organize/preview"))?.body).toEqual({
        scope: { kind: "songs", ids: [7] },
        pattern: "{artist}/{album}/{track} {title}",
      }),
    );
  });
});
