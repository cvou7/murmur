import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import Shell from "../components/Shell.svelte";
import { View } from "../lib/view.svelte";
import { resetStatsView } from "../lib/statsview.svelte";
import { pastDays, type PastDay, type Report } from "../lib/stats";

class FakeEventSource {
  static CLOSED = 2;
  readyState = 1;
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  addEventListener() {}
  close() {}
}

const empty: Report = { songs: [], events: [], undated: [], earlier_artists: [], first_play: null };
let report: Report = empty;
let past: PastDay[] = [];
let urls: string[] = [];

beforeEach(() => {
  localStorage.clear();
  resetStatsView();
  report = empty;
  past = [];
  urls = [];
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input);
      urls.push(url);
      const body = url.includes("/api/stats/days") ? { days: past } : url.includes("/api/stats") ? report : { tracks: [], total: 0 };
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function onStats() {
  const v = new View();
  v.go("stats");
  return v;
}

const now = Math.floor(Date.now() / 1000);
const some: Report = {
  songs: [{ track_id: null, source: "youtube", url: "https://music.youtube.com/watch?v=1", title: "Lights", artist: "Otuka", album: null, duration: 200, rating: null, rated_at: null, earlier: false }],
  events: [{ at: now - 1, song: 0, skip: false, heard: 180, from: "youtube" }],
  undated: [],
  earlier_artists: [],
  first_play: now - 1,
};

/** A screen listed in the top bar's ⋯ menu, opening the menu to find it. */
async function otherView(name: RegExp) {
  // No ⋯ at all when every screen has its own icon.
  await screen.findByRole("navigation", { name: "Views" });
  const more = screen.queryByRole("button", { name: "Other views" });
  if (more) await fireEvent.click(more);
  return screen.queryByRole("menuitem", { name });
}

describe("stats screen", () => {
  it("is in the panel only with the stats module", async () => {
    render(Shell, { view: new View(), modules: ["stats"] });
    expect(await otherView(/Stats/)).toBeTruthy();
    cleanup();
    render(Shell, { view: new View(), modules: ["playback"] });
    expect(await otherView(/Stats/)).toBeNull();
  });

  it("says so when there's nothing yet, and offers no Wrapped", async () => {
    render(Shell, { view: onStats(), modules: ["stats"] });
    expect(await screen.findByText(/Nothing to count yet/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Wrapped/ })).toBeNull();
  });

  it("asks for the period picked", async () => {
    render(Shell, { view: onStats(), modules: ["stats"] });
    await screen.findByText(/Nothing to count yet/);
    await fireEvent.click(screen.getByRole("button", { name: "All time" }));
    await waitFor(() => expect(urls.some((u) => u.endsWith("/api/stats"))).toBe(true));
    await fireEvent.click(screen.getByRole("button", { name: "Week" }));
    await waitFor(() => expect(urls.filter((u) => /\/api\/stats\?from=\d+&to=\d+/.test(u)).length).toBeGreaterThan(1));
  });

  it("shows the plays and opens Wrapped with its summary", async () => {
    report = some;
    render(Shell, { view: onStats(), modules: ["stats"] });
    expect(await screen.findByText("Time listened")).toBeTruthy();
    expect(screen.getAllByText("Lights").length).toBeGreaterThan(0);
    await fireEvent.click(screen.getByRole("button", { name: /Wrapped/ }));
    expect((await screen.findAllByText("Your top songs")).length).toBeGreaterThan(0);
    // Nothing is known about new artists this early, so that screen is left out.
    expect(screen.queryByText("new artists")).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Summary" }));
    expect(screen.getByText("Top songs")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Back to Stats" }));
    expect(await screen.findByText("Time listened")).toBeTruthy();
  });

  it("shows today's date in earlier years, and nothing when there's none", async () => {
    render(Shell, { view: onStats(), modules: ["stats"] });
    await screen.findByText(/Nothing to count yet/);
    expect(screen.queryByText("On this day")).toBeNull();
    cleanup();
    const song = { track_id: null, source: "youtube", url: "https://music.youtube.com/watch?v=2", title: "Old one", artist: "Otuka", duration: 200, plays: 2 };
    past = [{ from: Math.floor(new Date(2025, 0, 5).getTime() / 1000), played: [song], added: [] }];
    render(Shell, { view: onStats(), modules: ["stats"] });
    expect(await screen.findByText("On this day")).toBeTruthy();
    expect(screen.getByText("2025")).toBeTruthy();
    expect(screen.getByText("Played 1 song")).toBeTruthy();
    expect(screen.getByText("Old one")).toBeTruthy();
  });

  it("asks only for years that have the date", () => {
    expect(pastDays(new Date(2026, 11, 23)).split(",")).toHaveLength(30);
    expect(pastDays(new Date(2028, 1, 29)).split(",")).toHaveLength(7);
  });
});

describe("scrolled-to songs", () => {
  it("plays the page's song in the player and lets the queue go on leaving", async () => {
    report = some;
    const sent: { url: string; body: unknown }[] = [];
    const plain = fetch;
    vi.stubGlobal("fetch", vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      if (!url.includes("/api/playback/solo") && !url.includes("/api/playback/prepare")) return plain(input, init);
      sent.push({ url, body: init?.body ? JSON.parse(String(init.body)) : null });
      return new Response(JSON.stringify({ uid: 7 }), { status: 200 });
    }));
    render(Shell, { view: onStats(), modules: ["stats", "playback"] });
    await fireEvent.click(await screen.findByRole("button", { name: "Scroll" }));
    const story = await screen.findByRole("group", { name: /scroll through/ });
    const played = () => sent.filter((r) => r.url.endsWith("/api/playback/solo"));

    // jsdom lays nothing out: give the view a height, stack the pages and
    // scroll to the top songs.
    Object.defineProperty(story, "clientHeight", { value: 100 });
    let screens = 0;
    for (const sec of story.querySelectorAll<HTMLElement>("section")) {
      Object.defineProperty(sec, "offsetTop", { value: screens * 100 });
      screens += Number(sec.dataset.screens ?? 1);
    }
    // Opening it leaves the player alone.
    expect(played()).toHaveLength(0);
    // The last stop on the top songs' page is number one.
    const top = story.querySelector<HTMLElement>('[data-scene="top"]')!;
    story.scrollTop = top.offsetTop + (Number(top.dataset.screens) - 1) * 100;
    await waitFor(() => expect(played().at(-1)?.body).toMatchObject({ item: { url: some.songs[0].url } }));

    await fireEvent.click(screen.getByRole("button", { name: "Details" }));
    await waitFor(() => expect(sent.at(-1)?.url).toContain("/api/playback/solo/release"));
  });
});
