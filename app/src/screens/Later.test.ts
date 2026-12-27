import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import Shell from "../components/Shell.svelte";
import { View } from "../lib/view.svelte";
import { savedAgo } from "../lib/later.svelte";

const OTUKA = { site: "youtube", id: "UCxxxxxxxxxxxxxxxxxxxxxx" };

const RESULT = {
  url: "https://music.youtube.com/watch?v=LUjGtyYEi90",
  source_id: "LUjGtyYEi90",
  title: "Weird Fishes",
  artist: "Radiohead",
  album: "In Rainbows",
  duration: 319,
  cover_url: null,
  library: null,
  artist_page: null,
  plays: null,
  track_number: null,
};

const item = (id: number, kind: string, title: string, extra: Record<string, unknown> = {}) => ({
  id,
  kind,
  site: "youtube",
  key: `k${id}`,
  url: "https://music.youtube.com/watch?v=LUjGtyYEi90",
  title,
  artist: null,
  album: null,
  cover_url: null,
  duration: null,
  source_id: null,
  release_kind: null,
  artist_page: null,
  release_page: null,
  added_at: "2026-11-01T00:00:00Z",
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

let calls: { method: string; url: string; body: unknown }[] = [];
let items: ReturnType<typeof item>[] = [];
let pickId: number | null = null;

beforeEach(() => {
  localStorage.clear();
  calls = [];
  items = [];
  pickId = null;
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
      let body: unknown = { tracks: [], total: 0 };
      const done = url.match(/\/api\/later\/(\d+)\/done$/);
      const notNow = url.match(/\/api\/later\/(\d+)\/not-now$/);
      if (url.endsWith("/api/later") && method === "POST") {
        const it = item(100 + items.length, sent.kind, sent.title, { ...sent, key: sent.id ?? sent.url });
        items = [it, ...items];
        pickId ??= it.id;
        body = { item: it, added: true };
      } else if (url.endsWith("/api/later")) {
        body = { items, pick: items.find((i) => i.id === pickId) ?? null };
      } else if (done) {
        items = items.filter((i) => i.id !== Number(done[1]));
        if (pickId === Number(done[1])) pickId = items.at(-1)?.id ?? null;
        return new Response(null, { status: 204 });
      } else if (notNow) {
        const rest = items.filter((i) => i.id !== Number(notNow[1]));
        pickId = rest.at(-1)?.id ?? pickId;
        return new Response(null, { status: 204 });
      } else if (url.includes("/api/search/artist?")) {
        body = { ...OTUKA, name: "Otuka", image: null, banner: null, audience: null, description: null, popular: [{ ...RESULT, title: "Popular one" }], videos: [], link: "https://music.youtube.com/channel/UCxxxxxxxxxxxxxxxxxxxxxx" };
      } else if (url.includes("/api/search/artist/")) {
        body = { releases: [], notice: null, artists: [] };
      } else if (url.includes("/api/search")) {
        const source = new URL(url, "http://x").searchParams.get("source");
        body = { source, query: "weird fishes", results: source === "songs" ? [RESULT] : [], notice: null };
      } else if (url.includes("/api/downloads/settings")) {
        body = { on_add: "ask" };
      }
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function onLater() {
  const v = new View();
  v.go("later");
  return v;
}

describe("listen later module gating", () => {
  it("leaves no trace when the module is off", async () => {
    const v = new View();
    v.search("weird fishes");
    render(Shell, { view: v, modules: ["search"] });
    await fireEvent.click(await screen.findByRole("button", { name: `More for ${RESULT.title}` }));
    expect(screen.queryByRole("menuitem", { name: /later/i })).toBeNull();
    expect(screen.queryByText("Listen later")).toBeNull();
    expect(calls.some((c) => c.url.includes("/api/later"))).toBe(false);
  });

  it("shows the screen in the library panel with how much is waiting", async () => {
    items = [item(1, "song", "A"), item(2, "artist", "B")];
    render(Shell, { view: new View(), modules: ["later"] });
    const entry = await screen.findByRole("button", { name: /Listen later/ });
    await waitFor(() => expect(entry.textContent).toContain("2"));
  });
});

describe("saving", () => {
  it("saves a song from its menu without adding it to the library", async () => {
    const v = new View();
    v.search("weird fishes");
    render(Shell, { view: v, modules: ["search", "later", "downloads"] });
    await fireEvent.click(await screen.findByRole("button", { name: `More for ${RESULT.title}` }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Save for later" }));
    await waitFor(() =>
      expect(calls.find((c) => c.method === "POST" && c.url.endsWith("/api/later"))?.body).toMatchObject({
        kind: "song",
        url: RESULT.url,
        title: RESULT.title,
      }),
    );
    expect(await screen.findByText("Saved for later")).toBeTruthy();
    expect(calls.some((c) => c.method === "POST" && c.url.endsWith("/api/tracks"))).toBe(false);
    expect(calls.some((c) => c.method === "POST" && c.url.includes("/api/downloads"))).toBe(false);
    // Saved: the menu now offers to take it off.
    await fireEvent.click(screen.getByRole("button", { name: `More for ${RESULT.title}` }));
    expect(await screen.findByRole("menuitem", { name: "Remove from listen later" })).toBeTruthy();
  });

  it("saves an artist with the bookmark on their page", async () => {
    const v = new View();
    v.settle(["songs", "search", "artist", "release", "later"]);
    v.openArtist({ ...OTUKA, name: "Otuka" } as never);
    render(Shell, { view: v, modules: ["search", "later"] });
    await fireEvent.click(await screen.findByRole("button", { name: "Save Otuka for later" }));
    await waitFor(() =>
      expect(calls.find((c) => c.method === "POST" && c.url.endsWith("/api/later"))?.body).toMatchObject({
        kind: "artist",
        site: "youtube",
        id: OTUKA.id,
        title: "Otuka",
      }),
    );
    const saved = await screen.findByRole("button", { name: "Remove Otuka from listen later" });
    expect(saved.getAttribute("aria-pressed")).toBe("true");
  });
});

describe("the listen later screen", () => {
  it("shows one pick, and Not now and Done move through the line", async () => {
    items = [item(3, "song", "Newest"), item(2, "song", "Middle"), item(1, "song", "Oldest")];
    pickId = 1;
    render(Shell, { view: onLater(), modules: ["later", "playback"] });
    const pick = await screen.findByRole("region", { name: "Pick for now" });
    expect(within(pick).getByText("Oldest")).toBeTruthy();
    expect(within(pick).getByText(/Saved/)).toBeTruthy();
    await fireEvent.click(within(pick).getByRole("button", { name: "Not now" }));
    await waitFor(() => expect(within(screen.getByRole("region", { name: "Pick for now" })).getByText("Middle")).toBeTruthy());
    await fireEvent.click(within(screen.getByRole("region", { name: "Pick for now" })).getByRole("button", { name: /Done/ }));
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/api/later/2/done"))).toBe(true));
    await waitFor(() => expect(screen.queryByText("Middle")).toBeNull());
  });

  it("shows filter pills only when more than one kind is waiting", async () => {
    items = [item(2, "song", "S1"), item(1, "song", "S0")];
    pickId = 1;
    const first = render(Shell, { view: onLater(), modules: ["later"] });
    await screen.findByText("S1");
    expect(screen.queryByRole("tab", { name: "Songs" })).toBeNull();
    first.unmount();

    items = [item(3, "artist", "Some artist", { artist_page: OTUKA }), item(2, "song", "S1"), item(1, "song", "S0")];
    render(Shell, { view: onLater(), modules: ["later"] });
    await fireEvent.click(await screen.findByRole("tab", { name: "Artists" }));
    const list = screen.getByRole("list", { name: "Saved for later" });
    expect(within(list).getByText("Some artist")).toBeTruthy();
    expect(within(list).queryByText("S1")).toBeNull();
  });

  it("brings an artist back with their popular songs", async () => {
    items = [item(1, "artist", "Otuka", { artist_page: OTUKA, key: OTUKA.id })];
    pickId = 1;
    render(Shell, { view: onLater(), modules: ["later", "search", "playback"] });
    expect(await screen.findByText("Popular one")).toBeTruthy();
  });

  it("opens what a name names", async () => {
    const REL = { site: "youtube", id: "MPREb_abcdefghij" };
    items = [
      item(2, "release", "Gloom EP", { release_page: REL, artist: "Otuka", artist_page: OTUKA, release_kind: "ep" }),
      item(1, "song", "Oldest"),
    ];
    pickId = 1;
    const v = onLater();
    render(Shell, { view: v, modules: ["later", "search"] });
    const list = await screen.findByRole("list", { name: "Saved for later" });
    await fireEvent.click(within(list).getByRole("button", { name: "Otuka" }));
    expect(v.screen).toBe("artist");
    expect(v.page?.id).toBe(OTUKA.id);
    v.back();
    await fireEvent.click(within(await screen.findByRole("list", { name: "Saved for later" })).getByRole("button", { name: "Gloom EP" }));
    expect(v.screen).toBe("release");
    expect(v.page?.id).toBe(REL.id);
  });

  it("says how to save things when nothing is waiting", async () => {
    render(Shell, { view: onLater(), modules: ["later"] });
    expect(await screen.findByText(/Nothing saved for later/)).toBeTruthy();
  });
});

describe("saved ago", () => {
  it("reads as plain words", () => {
    const now = Date.parse("2026-12-05T12:00:00Z");
    expect(savedAgo("2026-12-05T01:00:00Z", now)).toBe("today");
    expect(savedAgo("2026-12-04T01:00:00Z", now)).toBe("yesterday");
    expect(savedAgo("2026-12-01T01:00:00Z", now)).toBe("4 days ago");
    expect(savedAgo("2026-11-14T01:00:00Z", now)).toBe("3 weeks ago");
    expect(savedAgo("2026-06-01T01:00:00Z", now)).toBe("6 months ago");
  });
});
