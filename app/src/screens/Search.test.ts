import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import Shell from "../components/Shell.svelte";
import { View } from "../lib/view.svelte";

const RESULT = {
  url: "https://music.youtube.com/watch?v=LUjGtyYEi90",
  source_id: "LUjGtyYEi90",
  title: "Weird Fishes / Arpeggi",
  artist: "Radiohead",
  album: "In Rainbows",
  duration: 319,
  cover_url: "https://lh3.googleusercontent.com/x=w544-h544-l90-rj",
  library: null,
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

let calls: { method: string; url: string; body: unknown }[] = [];
let onAdd = "ask";
let added = false;
let possible: unknown = null;
let offline = false;

beforeEach(() => {
  localStorage.clear();
  calls = [];
  onAdd = "ask";
  added = false;
  possible = null;
  offline = false;
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      calls.push({ method, url, body: init?.body ? JSON.parse(String(init.body)) : undefined });
      let body: unknown = { tracks: [], total: 0 };
      if (url.includes("/api/search?") && offline) {
        return new Response(JSON.stringify({ error: "error sending request for url" }), { status: 502 });
      }
      if (url.includes("/api/tracks?")) {
        const mine = [
          { id: 7, source: "local", source_id: null, source_url: null, title: "Weird Fishes", artist: "Radiohead", file_path: "D:\\Music\\wf.flac", format: "flac", added_at: "2026-12-01T00:00:00Z", album: "In Rainbows", duration: 318, cover_url: null },
          { id: 8, source: "local", source_id: null, source_url: null, title: "Nude", artist: "Radiohead", file_path: "D:\\Music\\nude.flac", format: "flac", added_at: "2026-12-01T00:00:00Z", album: "In Rainbows", duration: 255, cover_url: null },
        ];
        return new Response(JSON.stringify({ tracks: mine, total: 2 }), { status: 200 });
      }
      if (url.includes("/api/playlists/membership")) {
        body = { tracks: { "7": [{ id: 3, name: "Late night" }] } };
      } else if (url.endsWith("/api/playlists")) {
        body = { playlists: [{ id: 3, name: "Late night", folder_id: null, track_count: 1, covers: [] }, { id: 4, name: "Empty one", folder_id: null, track_count: 0, covers: [] }] };
      } else if (url.includes("/api/playlists/unavailable")) {
        body = { songs: [] };
      } else if (url.includes("/api/lyrics/search")) {
        body = {
          query: "dont let go",
          results: [
            { track_id: 9, url: null, title: "Hold On", artist: "Small Artist", duration: 180, cover_url: null,
              line: "I don't let go", next_line: null, time: 12, source: "lrclib", typos: 0 },
          ],
        };
      } else if (url.includes("/api/search/artists")) {
        body = { site: "youtube", query: "weird fishes", results: [] };
      } else if (url.includes("/api/search")) {
        const source = new URL(url, "http://x").searchParams.get("source");
        // Like the backend, results carry the library state as it is now.
        const r = { ...RESULT, library: added ? { track_id: 5, downloaded: false } : null, possible };
        body = { source, query: "weird fishes", results: source === "songs" ? [r] : [], notice: null };
      } else if (url.endsWith("/api/tracks") && method === "POST") {
        added = true;
        body = { track: { id: 5, file_path: null, title: RESULT.title }, added: true };
      } else if (url.includes("/api/downloads/settings")) {
        body = { on_add: onAdd };
      } else if (url.endsWith("/api/downloads") && method === "POST") {
        body = { result: "queued", job: { id: 1, url: RESULT.url, status: "queued" } };
      }
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function onSearch(query = "weird fishes") {
  const v = new View();
  v.search(query);
  // The songs pill; the Top pill has its own tests.
  v.setSource("songs");
  return v;
}

describe("search", () => {
  it("leaves no trace when the module is off", () => {
    render(Shell, { view: onSearch(), modules: ["downloads"] });
    expect(screen.queryByRole("search")).toBeNull();
    expect(screen.queryByText(/weird fishes/i)).toBeNull();
    expect(calls.some((c) => c.url.includes("/api/search"))).toBe(false);
  });

  it("has no settings gear when no module has settings", () => {
    render(Shell, { view: new View(), modules: ["search"] });
    expect(screen.getByRole("search")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Settings" })).toBeNull();
  });

  it("asks every source and shows results with album and length", async () => {
    render(Shell, { view: onSearch(), modules: ["search"] });
    expect(await screen.findByText("Weird Fishes / Arpeggi")).toBeTruthy();
    expect(screen.getByText("In Rainbows")).toBeTruthy();
    expect(screen.getByText("5:19")).toBeTruthy();
    const sources = calls.filter((c) => c.url.includes("/api/search?")).map((c) => new URL(c.url, "http://x").searchParams.get("source"));
    expect(sources.sort()).toEqual(["songs", "soundcloud", "videos"]);
    // Without playback there's nothing to play with.
    expect(screen.queryByRole("button", { name: /^Play / })).toBeNull();
    // One Songs pill; the site is picked with its small filter.
    await fireEvent.click(screen.getByRole("button", { name: /YouTube Music songs/ }));
    // Any mix of sites: SoundCloud joins YouTube Music, and the menu stays open.
    await fireEvent.click(await screen.findByRole("menuitemcheckbox", { name: /SoundCloud/ }));
    expect(screen.getByText("Weird Fishes / Arpeggi")).toBeTruthy();
    expect(screen.getByRole("button", { name: /YouTube Music songs \+ SoundCloud/ })).toBeTruthy();
    // YouTube Music off: only SoundCloud's (none) are left.
    await fireEvent.click(screen.getByRole("menuitemcheckbox", { name: /YouTube Music songs/ }));
    expect(await screen.findByText(/Nothing on SoundCloud/)).toBeTruthy();
    // The last site can't be turned off.
    await fireEvent.click(screen.getByRole("menuitemcheckbox", { name: /SoundCloud/ }));
    expect(screen.getByRole("menuitemcheckbox", { name: /SoundCloud/ }).getAttribute("aria-checked")).toBe("true");
    expect(screen.getByRole("tab", { name: /Songs/ }).getAttribute("aria-selected")).toBe("true");
  });

  it("Top's songs are the first of the Songs pill, with its site filter", async () => {
    const v = onSearch();
    render(Shell, { view: v, modules: ["search"] });
    // Top starts with YouTube Music's songs, album column and all.
    expect(await screen.findByText("Weird Fishes / Arpeggi")).toBeTruthy();
    expect(screen.getByText("In Rainbows")).toBeTruthy();
    // Picking SoundCloud in the Songs pill makes Top show SoundCloud too.
    await fireEvent.click(screen.getByRole("tab", { name: /Songs/ }));
    await fireEvent.click(await screen.findByRole("button", { name: /YouTube Music songs/ }));
    await fireEvent.click(await screen.findByRole("menuitemcheckbox", { name: /SoundCloud/ }));
    await fireEvent.click(screen.getByRole("menuitemcheckbox", { name: /YouTube Music songs/ }));
    await fireEvent.keyDown(window, { key: "Escape" });
    await fireEvent.click(screen.getByRole("tab", { name: /Top/ }));
    expect(await screen.findByText(/Nothing on SoundCloud/)).toBeTruthy();
    expect(screen.queryByText("Weird Fishes / Arpeggi")).toBeNull();
  });

  it("adding a song asks whether to download it, when downloads is on", async () => {
    render(Shell, { view: onSearch(), modules: ["search", "downloads"] });
    await fireEvent.click(await screen.findByRole("button", { name: "Add Weird Fishes / Arpeggi to library" }));
    expect(await screen.findByText("Download this song locally so it can never be lost?")).toBeTruthy();
    const added = calls.find((c) => c.method === "POST" && c.url.endsWith("/api/tracks"));
    expect(added?.body).toMatchObject({ url: RESULT.url, title: RESULT.title, source_id: "LUjGtyYEi90" });
    await fireEvent.click(screen.getByLabelText(/Remember my choice/));
    await fireEvent.click(screen.getByRole("button", { name: "Download" }));
    await waitFor(() => expect(calls.some((c) => c.method === "POST" && c.url.endsWith("/api/downloads"))).toBe(true));
    expect(calls.find((c) => c.method === "PUT")?.body).toEqual({ on_add: "always" });
    expect(screen.queryByRole("dialog")).toBeNull();
    await waitFor(() => expect(screen.queryByRole("button", { name: "Add Weird Fishes / Arpeggi to library" })).toBeNull());
  });

  it("never asks and never downloads without the downloads module", async () => {
    render(Shell, { view: onSearch(), modules: ["search"] });
    await fireEvent.click(await screen.findByRole("button", { name: "Add Weird Fishes / Arpeggi to library" }));
    // The status marks say it is in the library; the add button is gone.
    await screen.findByRole("img", { name: /Weird Fishes \/ Arpeggi: Streaming from/ });
    expect(screen.queryByRole("button", { name: "Add Weird Fishes / Arpeggi to library" })).toBeNull();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(calls.some((c) => c.url.includes("/api/downloads"))).toBe(false);
  });

  it("downloads at once when the setting is always", async () => {
    onAdd = "always";
    render(Shell, { view: onSearch(), modules: ["search", "downloads"] });
    await waitFor(() => expect(calls.some((c) => c.url.includes("/api/downloads/settings"))).toBe(true));
    await fireEvent.click(await screen.findByRole("button", { name: "Add Weird Fishes / Arpeggi to library" }));
    await waitFor(() => expect(calls.some((c) => c.method === "POST" && c.url.endsWith("/api/downloads"))).toBe(true));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("plays a result as a stream with what search already knows", async () => {
    render(Shell, { view: onSearch(), modules: ["search", "playback"] });
    await fireEvent.click(await screen.findByRole("button", { name: "Play Weird Fishes / Arpeggi" }));
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/api/playback/play"))).toBe(true));
    const play = calls.find((c) => c.url.endsWith("/api/playback/play"));
    expect(play?.body).toEqual({
      items: [{ url: RESULT.url, title: RESULT.title, artist: "Radiohead", cover_url: RESULT.cover_url, duration: 319 }],
      start: 0,
      // Played from this search, for "Locate playing song".
      from: { screen: "search", query: "weird fishes", source: "songs" },
    });
  });

  it("shows a possible match apart from songs in the library, and confirms it", async () => {
    possible = { track_id: 42, title: "Weird Fishes", artist: "Radiohead", duration: 318, downloaded: true };
    render(Shell, { view: onSearch(), modules: ["search"] });
    await fireEvent.click(await screen.findByRole("button", { name: "Possible match" }));
    expect(screen.getByRole("button", { name: "Add Weird Fishes / Arpeggi to library" })).toBeTruthy();
    await fireEvent.click(screen.getByRole("menuitem", { name: /Same song as “Weird Fishes” by Radiohead \(5:18\)/ }));
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/api/search/match"))).toBe(true));
    expect(calls.find((c) => c.url.endsWith("/api/search/match"))?.body).toEqual({
      url: RESULT.url,
      source_id: "LUjGtyYEi90",
      track_id: 42,
      same: true,
    });
    expect(await screen.findByRole("img", { name: /Saved on this computer/ })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Add Weird Fishes / Arpeggi to library" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Possible match" })).toBeNull();
  });

  it("forgets a possible match the user says isn't the same", async () => {
    possible = { track_id: 42, title: "Weird Fishes", artist: "Radiohead", duration: 318, downloaded: true };
    render(Shell, { view: onSearch(), modules: ["search"] });
    await fireEvent.click(await screen.findByRole("button", { name: "Possible match" }));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Not the same song" }));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Possible match" })).toBeNull());
    expect(calls.find((c) => c.url.endsWith("/api/search/match"))?.body).toMatchObject({ same: false });
    expect(screen.getByRole("button", { name: "Add Weird Fishes / Arpeggi to library" })).toBeTruthy();
  });

  it("asks before adding a song that may already be in the library", async () => {
    possible = { track_id: 42, title: "Weird Fishes", artist: "Radiohead", duration: 318, downloaded: true };
    onAdd = "never";
    render(Shell, { view: onSearch(), modules: ["search"] });
    await fireEvent.click(await screen.findByRole("button", { name: "Add Weird Fishes / Arpeggi to library" }));
    const ask = await screen.findByRole("dialog", { name: "Already in your library?" });
    expect(within(ask).getByText(/“Weird Fishes” by Radiohead \(5:18, downloaded\)/)).toBeTruthy();
    // Nothing is added while the question is open.
    expect(calls.some((c) => c.url.endsWith("/api/tracks") && c.method === "POST")).toBe(false);
    await fireEvent.click(within(ask).getByRole("button", { name: "Same song" }));
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/api/tracks") && c.method === "POST")).toBe(true));
    const match = calls.findIndex((c) => c.url.endsWith("/api/search/match"));
    const add = calls.findIndex((c) => c.url.endsWith("/api/tracks") && c.method === "POST");
    // The answer is kept first, so adding finds the song that's there.
    expect(match).toBeGreaterThan(-1);
    expect(match).toBeLessThan(add);
    expect(calls[match].body).toMatchObject({ track_id: 42, same: true });
    expect(screen.queryByRole("dialog", { name: "Already in your library?" })).toBeNull();
  });

  it("adds it as a new song, or not at all, as the user says", async () => {
    possible = { track_id: 42, title: "Weird Fishes", artist: "Radiohead", duration: 318, downloaded: false };
    onAdd = "never";
    render(Shell, { view: onSearch(), modules: ["search"] });
    const addButton = await screen.findByRole("button", { name: "Add Weird Fishes / Arpeggi to library" });
    await fireEvent.click(addButton);
    await fireEvent.click(within(await screen.findByRole("dialog", { name: "Already in your library?" })).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Already in your library?" })).toBeNull());
    expect(calls.some((c) => c.url.endsWith("/api/search/match"))).toBe(false);
    expect(calls.some((c) => c.url.endsWith("/api/tracks") && c.method === "POST")).toBe(false);

    await fireEvent.click(addButton);
    await fireEvent.click(within(await screen.findByRole("dialog", { name: "Already in your library?" })).getByRole("button", { name: "Add as a new song" }));
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/api/tracks") && c.method === "POST")).toBe(true));
    expect(calls.find((c) => c.url.endsWith("/api/search/match"))?.body).toMatchObject({ track_id: 42, same: false });
  });

  it("shows lyric matches on Top with the lyrics module, and all of them under See all", async () => {
    const v = onSearch("dont let go");
    v.setSource("top");
    render(Shell, { view: v, modules: ["search", "lyrics", "playback"] });
    const head = await screen.findByRole("heading", { name: "Lyrics" });
    const seeAll = within(head.parentElement as HTMLElement).getByRole("button", { name: "See all" });
    await fireEvent.click(seeAll);
    expect(v.source).toBe("lyrics");
    expect(await screen.findByText("“I don't let go”")).toBeTruthy();
    expect(screen.getByText("Hold On")).toBeTruthy();
    await fireEvent.dblClick(screen.getByText("Hold On"));
    await waitFor(() => {
      const play = calls.find((c) => c.url.endsWith("/api/playback/play"));
      expect(JSON.stringify(play?.body)).toContain('"track_id":9');
    });
  });

  it("plays a lyric match from its timed line", async () => {
    const v = onSearch("dont let go");
    v.setSource("lyrics");
    render(Shell, { view: v, modules: ["search", "lyrics", "playback"] });
    await fireEvent.click(await screen.findByRole("button", { name: "Play Hold On from 0:12" }));
    await waitFor(() => {
      const play = calls.find((c) => c.url.endsWith("/api/playback/play"));
      expect(play?.body).toMatchObject({ items: [{ track_id: 9 }], at: 12 });
    });
  });

  it("shows the library's own lyric matches under the Library pill", async () => {
    const v = onSearch("dont let go");
    v.setSource("library");
    render(Shell, { view: v, modules: ["search", "lyrics", "playback"] });
    expect(await screen.findByRole("heading", { name: "In the lyrics" })).toBeTruthy();
    expect(screen.getByText("“I don't let go”")).toBeTruthy();
  });

  it("opens a playlist at the song from a result's In playlists menu", async () => {
    const v = onSearch("weird fishes");
    v.setSource("library");
    render(Shell, { view: v, modules: ["search", "playlists"] });
    const row = (await screen.findByRole("button", { name: "More for Weird Fishes" })).closest("li")!;
    await fireEvent.contextMenu(row);
    await fireEvent.click(await screen.findByRole("menuitem", { name: "More" }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "In playlists (1)" }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Late night" }));
    expect(v.screen).toBe("playlist");
    expect(v.playlist?.id).toBe(3);
    expect(v.focusTrack).toBe(7);
  });

  it("marks the playlists that already have the song, or some of the picked ones", async () => {
    const v = onSearch("radiohead");
    v.setSource("library");
    render(Shell, { view: v, modules: ["search", "playlists"] });
    const first = (await screen.findByRole("button", { name: "More for Weird Fishes" })).closest("li")!;
    const second = screen.getByText("Nude").closest("li")!;
    const openList = async (row: HTMLElement) => {
      await fireEvent.contextMenu(row);
      await fireEvent.click(await screen.findByRole("menuitem", { name: "Add to playlist" }));
    };
    await openList(first);
    const ticked = (name: string) => screen.getByRole("menuitemcheckbox", { name }).getAttribute("aria-checked");
    await waitFor(() => expect(ticked("Late night")).toBe("true"));
    expect(ticked("Empty one")).toBe("false");
    await fireEvent.keyDown(window, { key: "Escape" });
    await fireEvent.click(first);
    await fireEvent.click(second, { ctrlKey: true });
    await openList(second);
    expect(await screen.findByText("1 of 2")).toBeTruthy();
    expect(ticked("Late night")).toBe("mixed");
  });

  it("has no lyrics on Top without the lyrics module", async () => {
    const v = onSearch();
    v.setSource("top");
    render(Shell, { view: v, modules: ["search"] });
    await screen.findByRole("tab", { name: /Albums/ });
    expect(screen.queryByRole("heading", { name: "Lyrics" })).toBeNull();
  });

  it("the Library pill finds your own songs without asking the sites", async () => {
    render(Shell, { view: onSearch("weird fish"), modules: ["search"] });
    await fireEvent.click(await screen.findByRole("tab", { name: /^Library/ }));
    const list = await screen.findByRole("list", { name: "Library results" });
    expect(list.textContent).toContain("Weird Fishes");
    expect(list.textContent).not.toContain("Nude");
    expect(screen.getByRole("img", { name: /Weird Fishes: Saved on this computer/ })).toBeTruthy();
  });

  it("offers the library when a site can't be reached", async () => {
    offline = true;
    render(Shell, { view: onSearch("weird fishes"), modules: ["search"] });
    await fireEvent.click(await screen.findByRole("button", { name: "Search your library" }));
    expect(await screen.findByRole("list", { name: "Library results" })).toBeTruthy();
  });
});
