import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import Shell from "../components/Shell.svelte";
import { View } from "../lib/view.svelte";
import { diffArtists, fromText, reason } from "../lib/credits.svelte";

class FakeEventSource {
  static CLOSED = 2;
  readyState = 1;
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  addEventListener() {}
  close() {}
}

const TRACK = {
  id: 7,
  source: "soundcloud",
  source_id: "1",
  source_url: "https://soundcloud.com/a/song",
  title: "Song (w/ B & C)",
  artist: "A",
  file_path: null,
  format: null,
  added_at: "2026-12-05T00:00:00Z",
  album: null,
  duration: 200,
  cover_url: null,
};

let calls: { method: string; url: string; body: unknown }[] = [];
let pending: unknown[] = [];
let changed: unknown[] = [];

const found = {
  track_id: 8,
  title: "Other",
  artist: "A",
  state: "found",
  auto: false,
  before: null,
  choices: [
    { artists: ["A"], from: ["now"] },
    { artists: ["A", "D"], from: ["YouTube Music", "MusicBrainz"] },
  ],
};
const review = {
  track_id: 7,
  title: "Song (w/ B & C)",
  artist: "A",
  state: "review",
  auto: false,
  before: null,
  choices: [
    { artists: ["A"], from: ["now"] },
    { artists: ["A", "B", "C"], from: ["the title, as separate artists"] },
    { artists: ["A", "B & C"], from: ["the title, as one artist"] },
  ],
};

beforeEach(() => {
  localStorage.clear();
  calls = [];
  pending = [found, review];
  changed = [];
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
      if (url.endsWith("/api/credits")) body = { pending, changed };
      else if (url.includes("/api/credits/")) {
        pending = [];
        return new Response(null, { status: 204 });
      } else if (url.includes("/api/downloads/settings")) body = { on_add: "ask" };
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

/** A screen's icon in the top bar, or null. */
async function topIcon(name: RegExp) {
  return within(await screen.findByRole("navigation", { name: "Views" })).queryByRole("button", { name });
}

describe("credits on the Resolve metadata page", () => {
  it("leaves no trace when the module is off", async () => {
    render(Shell, { view: new View(), modules: [] });
    await screen.findByText("Song (w/ B & C)");
    expect(screen.queryByText("Check artists")).toBeNull();
    expect(screen.queryByRole("button", { name: /Resolve metadata/ })).toBeNull();
    expect(calls.some((c) => c.url.includes("/api/credits"))).toBe(false);
  });

  it("is listed in the panel only while songs wait, and marks their rows", async () => {
    render(Shell, { view: new View(), modules: ["credits"] });
    await waitFor(async () => expect((await topIcon(/Resolve metadata/))?.textContent).toContain("2"));
    expect(await screen.findByText("Check artists")).toBeTruthy();
    cleanup();
    // Put away in the ⋯ menu, that says something is waiting.
    localStorage.setItem("murmur.layout", JSON.stringify({ current: { zones: { morePages: ["page.resolve"] } } }));
    render(Shell, { view: new View(), modules: ["credits", "layout"] });
    await screen.findByTitle("More (something is waiting)");
  });

  it("is not listed when nothing waits", async () => {
    pending = [];
    render(Shell, { view: new View(), modules: ["credits"] });
    await screen.findByText("Song (w/ B & C)");
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/api/credits"))).toBe(true));
    expect(await topIcon(/Resolve metadata/)).toBeNull();
  });

  it("opens where the old Credits screen was left", () => {
    localStorage.setItem("strata.view", JSON.stringify({ screen: "credits" }));
    expect(new View().screen).toBe("resolve");
  });

  it("applies a pick, a found credit, or all of them", async () => {
    const v = new View();
    v.go("resolve");
    render(Shell, { view: v, modules: ["credits"] });
    expect(await screen.findByRole("tab", { name: "Choose a match 1" })).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: /read as separate artists/ }));
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/credits/7/apply"))?.body).toEqual({ choice: 1 }),
    );
  });

  it("keeps the artists when the first choice is picked", async () => {
    const v = new View();
    v.go("resolve");
    render(Shell, { view: v, modules: ["credits"] });
    await fireEvent.click(await screen.findByRole("button", { name: /Keep as it is/ }));
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/api/credits/7/dismiss"))).toBe(true));
  });

  it("applies all found credits that are shown", async () => {
    const v = new View();
    v.go("resolve");
    render(Shell, { view: v, modules: ["credits"] });
    await fireEvent.click(await screen.findByRole("tab", { name: "Missing artists 1" }));
    await fireEvent.click(screen.getByRole("button", { name: "Add all" }));
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/credits/apply"))?.body).toEqual({ track_ids: [8] }),
    );
  });

  it("adds one found credit", async () => {
    const v = new View();
    v.go("resolve");
    render(Shell, { view: v, modules: ["credits"] });
    await fireEvent.click(await screen.findByRole("tab", { name: "Missing artists 1" }));
    expect(screen.getByText("Listed this way on YouTube Music and MusicBrainz")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Add" }));
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/credits/8/apply"))?.body).toEqual({ choice: 1 }),
    );
  });

  it("undoes a change", async () => {
    pending = [];
    changed = [{ ...review, artist: "A, B", state: "accepted", before: "A", choices: [] }];
    const v = new View();
    v.go("resolve");
    render(Shell, { view: v, modules: ["credits"] });
    await fireEvent.click(await screen.findByRole("tab", { name: "Recently changed" }));
    await fireEvent.click(screen.getByRole("button", { name: "Undo" }));
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/api/credits/7/undo"))).toBe(true));
  });

  it("marks the names that change", () => {
    const d = diffArtists(["A", "B & C"], ["A", "B", "C"]);
    expect(d.before.map((p) => p.changed)).toEqual([false, true]);
    expect(d.after.map((p) => p.changed)).toEqual([false, true, true]);
    expect(diffArtists(["STAYSON"], ["stayson"]).after[0].changed).toBe(false);
  });

  it("says why in a sentence", () => {
    expect(reason(["MusicBrainz"])).toBe("Listed this way on MusicBrainz");
    expect(reason(["the title, as one artist"])).toBe("From the song's title, read as one artist");
    expect(reason(["artists in your library"])).toBe("Each name is an artist in your library");
  });

  it("says who found the credits", () => {
    expect(fromText(["now"])).toBe("");
    expect(fromText(["MusicBrainz"])).toBe("MusicBrainz");
    expect(fromText(["YouTube Music", "MusicBrainz", "the title"])).toBe("YouTube Music, MusicBrainz and the title");
  });
});
