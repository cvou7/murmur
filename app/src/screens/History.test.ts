import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import Shell from "../components/Shell.svelte";
import { View } from "../lib/view.svelte";
import { byDay, dayLabel, playedAt } from "../lib/history";

const entry = (n: number, at: string, title: string, extra: Record<string, unknown> = {}) => ({
  key: `own-${n}`,
  played_at: at,
  track_id: null,
  source: "youtube",
  url: `https://music.youtube.com/watch?v=${n}`,
  title,
  artist: "Someone",
  album: null,
  duration: 200,
  imported: null,
  ...extra,
});

class FakeEventSource {
  static CLOSED = 2;
  readyState = 1;
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  addEventListener() {}
  close() {}
}

let urls: string[] = [];
let plays: ReturnType<typeof entry>[] = [];

beforeEach(() => {
  localStorage.clear();
  urls = [];
  plays = [];
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      urls.push(url);
      let body: unknown = url.endsWith("/api/later") ? { items: [], pick: null } : { tracks: [], total: 0 };
      if (url.includes("/api/playback/plays/history")) {
        const q = new URL(url, "http://x").searchParams.get("q") ?? "";
        body = { plays: plays.filter((p) => p.title.toLowerCase().includes(q.toLowerCase())), more: false };
      }
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function onHistory() {
  const v = new View();
  v.go("history");
  return v;
}

/** A screen listed in the top bar's ⋯ menu, opening the menu to find it. */
async function otherView(name: RegExp) {
  // No ⋯ at all when every screen has its own icon.
  await screen.findByRole("navigation", { name: "Views" });
  const more = screen.queryByRole("button", { name: "Other views" });
  if (more) await fireEvent.click(more);
  return screen.queryByRole("menuitem", { name });
}

describe("history screen", () => {
  it("is in the panel only with the playback module", async () => {
    render(Shell, { view: new View(), modules: ["playback"] });
    expect(await otherView(/History/)).toBeTruthy();
    cleanup();
    render(Shell, { view: new View(), modules: ["later"] });
    await screen.findByRole("button", { name: /Listen later/ });
    expect(await otherView(/History/)).toBeNull();
    expect(urls.some((u) => u.includes("plays/history"))).toBe(false);
  });

  it("lists songs by day, including the same song twice, and marks imported plays", async () => {
    const now = new Date();
    const today = new Date(now.getFullYear(), now.getMonth(), now.getDate(), 12).toISOString();
    plays = [
      entry(3, today, "Quick skip"),
      entry(2, today, "Quick skip"),
      entry(1, "2020-01-02T10:00:00Z", "Old one", { imported: "lastfm", url: null, source: "" }),
    ];
    render(Shell, { view: onHistory(), modules: ["playback"] });
    expect(await screen.findByText("Today")).toBeTruthy();
    expect(screen.getAllByText("Quick skip")).toHaveLength(2);
    expect(screen.getByText("Old one")).toBeTruthy();
    expect(screen.getByText(/Last\.fm/)).toBeTruthy();
  });

  it("marks where each song comes from as Songs does, and nothing when unknown", async () => {
    const track = (id: number, source: string, url: string | null) => ({
      id, title: `T${id}`, artist: "Someone", album: null, duration: 200, source, source_id: null,
      source_url: url, file_path: `/m/${id}.mp3`, file_missing: false, cover_url: null, format: "mp3", added_at: "2026-12-01T00:00:00Z",
    });
    plays = [
      entry(4, "2026-12-01T12:00:00Z", "T1", { track_id: 1 }),
      entry(3, "2026-12-01T11:00:00Z", "T2", { track_id: 2, source: "local", url: null }),
      entry(2, "2026-12-01T10:00:00Z", "Cloud song", { source: "soundcloud", url: "https://soundcloud.com/a/b" }),
      entry(1, "2026-12-01T09:00:00Z", "Imported", { source: "", url: null, imported: "lastfm" }),
    ];
    const base = globalThis.fetch;
    vi.stubGlobal("fetch", vi.fn(async (input: RequestInfo | URL) =>
      String(input).includes("/api/tracks?")
        ? new Response(JSON.stringify({ tracks: [track(1, "youtube", "https://music.youtube.com/watch?v=4"), track(2, "local", null)], total: 2 }))
        : base(input)));
    render(Shell, { view: onHistory(), modules: ["playback", "downloads"] });
    const row = (title: string) => screen.getByText(title).closest("li") as HTMLElement;
    const mark = (title: string) => row(title).querySelector(".src svg")?.getAttribute("aria-label") ?? null;
    await waitFor(() => expect(row("T1").querySelector(".saved")).toBeTruthy());
    expect(mark("T1")).toBe("YouTube Music");
    expect(mark("T2")).toBe("Your library");
    expect(mark("Cloud song")).toBe("SoundCloud");
    expect(mark("Imported")).toBeNull();
    expect(within(row("Imported")).queryByRole("button", { name: /^Download/ })).toBeNull();
  });

  it("searches what was played", async () => {
    plays = [entry(1, "2026-12-01T10:00:00Z", "Forgotten song"), entry(2, "2026-12-01T09:00:00Z", "Other")];
    render(Shell, { view: onHistory(), modules: ["playback"] });
    await screen.findByText("Other");
    await fireEvent.click(screen.getByRole("button", { name: /Search in History/ }));
    await fireEvent.input(screen.getByRole("textbox", { name: "Search in History" }), { target: { value: "forgot" } });
    await waitFor(() => expect(screen.queryByText("Other")).toBeNull());
    expect(screen.getByText("Forgotten song")).toBeTruthy();
    expect(urls.some((u) => u.includes("q=forgot"))).toBe(true);
  });
});

describe("history helpers", () => {
  it("names days", () => {
    const now = new Date(2026, 11, 16, 15);
    expect(dayLabel(new Date(2026, 11, 16, 1), now)).toBe("Today");
    expect(dayLabel(new Date(2026, 11, 15, 23), now)).toBe("Yesterday");
  });
  it("groups newest-first entries by local day", () => {
    const days = byDay([entry(2, "2026-12-16T12:00:00", "A"), entry(1, "2026-12-16T09:00:00", "B"), entry(0, "2026-12-14T09:00:00", "C")], new Date(2026, 11, 16));
    expect(days.map((d) => d.entries.length)).toEqual([2, 1]);
  });
  it("shows the service of an imported play", () => {
    expect(playedAt(entry(1, "2026-12-16T12:00:00", "A", { imported: "listenbrainz" } as never) as never)).toContain("ListenBrainz");
  });
});
