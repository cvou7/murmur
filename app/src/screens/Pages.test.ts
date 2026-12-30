import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import Shell from "../components/Shell.svelte";
import { View } from "../lib/view.svelte";

const KENNY = { site: "youtube", id: "UCWHyQ2-tYWMrWCZH_fpRjDA" };

const JID = { site: "youtube", id: "UCRlGNubLJBgW9VRCuiUnuYw" };
const FOREVER = { site: "youtube", id: "MPREb_m6zbpBPg3Es" };

const song = (n: number, extra: Record<string, unknown> = {}) => ({
  url: `https://music.youtube.com/watch?v=AAAAAAAAAA${n}`,
  source_id: `AAAAAAAAAA${n}`,
  title: `Song ${n}`,
  artist: "Kenny Mason",
  album: "BULLDAWG",
  duration: 180,
  cover_url: null,
  library: null,
  artist_page: KENNY,
  plays: "1M plays",
  track_number: n,
  ...extra,
});

const ARTIST = {
  ...KENNY,
  name: "Kenny Mason",
  image: null,
  banner: "https://yt3.googleusercontent.com/banner=w1440-h600-p-l90-rj",
  audience: "501K monthly audience",
  description: "Rapper from Atlanta.",
  popular: [
    song(1, {
      artist: "JID & Kenny Mason",
      artist_page: JID,
      artists: [
        { text: "JID", page: JID },
        { text: " & ", page: null },
        { text: "Kenny Mason", page: KENNY },
      ],
      album: "The Forever Story",
      release_page: FOREVER,
    }),
    song(2),
  ],
  videos: [],
  link: "https://music.youtube.com/channel/UCWHyQ2-tYWMrWCZH_fpRjDA",
};

const RELEASE = {
  site: "youtube",
  id: "MPREb_KoDnqehgld3",
  title: "BULLDAWG",
  kind: "album",
  year: 2026,
  artist: "Kenny Mason",
  artist_page: KENNY,
  cover_url: null,
  tracks: [song(1, { library: { track_id: 9, downloaded: true } }), song(2), song(3)],
  track_count: 3,
  link: "https://music.youtube.com/browse/MPREb_KoDnqehgld3",
};

class FakeEventSource {
  static CLOSED = 2;
  readyState = 1;
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  addEventListener() {}
  close() {}
}

let calls: { method: string; url: string; body: unknown }[] = [];
let playerState: unknown = null;

const NOW = {
  uid: 1,
  kind: "stream",
  url: "https://music.youtube.com/watch?v=xQZXmIwd_T8",
  title: "Dance Now",
  artist: "JID & Kenny Mason",
  duration: 180,
  cover_url: null,
  pages: {
    artist: JID,
    release: FOREVER,
    artists: [
      { text: "JID", page: JID },
      { text: " & ", page: null },
      { text: "Kenny Mason", page: KENNY },
    ],
  },
};
let nextId = 20;

beforeEach(() => {
  localStorage.clear();
  calls = [];
  playerState = null;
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
      calls.push({ method, url, body: init?.body ? JSON.parse(String(init.body)) : undefined });
      let body: unknown = { tracks: [], total: 0 };
      if (url.includes("/api/tracks/lookup")) return new Response("{}", { status: 404 });
      if (url.includes("/api/playback/state") && playerState) {
        body = playerState;
      } else if (url.includes("/api/playback/waveform")) {
        body = { status: "computing" };
      } else if (url.includes("/api/search/artist/releases")) {
        body = {
          releases: [
            { site: "youtube", id: "MPREb_KoDnqehgld3", title: "BULLDAWG", kind: "album", year: 2026, cover_url: null },
            { site: "youtube", id: "MPREb_lDamFnY6OQf", title: "BOUNCE WIT ME", kind: "single", year: 2026, cover_url: null },
          ],
          notice: null,
        };
      } else if (url.includes("/api/search/artist/tracks")) {
        body = { tracks: [song(7, { url: "https://soundcloud.com/kennymason/hit", source_id: "" })] };
      } else if (url.includes("/api/search/artist/related")) {
        body = { artists: [{ site: "youtube", id: "UC0FG-TaBYpUFl9L4zUkFe_A", name: "Trevor Spitta", image: null, subtitle: "17.3K subscribers" }] };
      } else if (url.includes("/api/search/artist?")) {
        body = ARTIST;
      } else if (url.includes("/api/search/release?")) {
        body = RELEASE;
      } else if (url.includes("/api/search/albums")) {
        const site = new URL(url, "http://x").searchParams.get("site");
        body = {
          site,
          query: "bulldawg",
          results:
            site === "youtube"
              ? [{ site: "youtube", id: "MPREb_KoDnqehgld3", title: "BULLDAWG", kind: "album", year: 2026, cover_url: null, artist: "Kenny Mason" }]
              : [],
        };
      } else if (url.includes("/api/search/artists")) {
        const site = new URL(url, "http://x").searchParams.get("site");
        body = {
          site,
          query: "kenny mason",
          results: site === "youtube" ? [{ ...KENNY, name: "Kenny Mason", image: null, subtitle: "501K monthly audience" }] : [],
        };
      } else if (url.includes("/api/search/link")) {
        body = { page: { kind: "artist", site: "soundcloud", id: "kennymason" } };
      } else if (url.includes("/api/search")) {
        body = { source: "songs", query: "kenny mason", results: [], notice: null };
      } else if (url.endsWith("/api/tracks") && method === "POST") {
        body = { track: { id: nextId++, file_path: null }, added: true };
      } else if (url.includes("/api/downloads/settings")) {
        body = { on_add: "ask" };
      } else if (url.endsWith("/api/later") && method === "GET") {
        body = { items: [], pick: null };
      } else if (url.endsWith("/api/ratings/release")) {
        body = { score: 7.4, rated: 1, total: 3 };
      } else if (url.includes("/api/ratings/artist?")) {
        body = { score: 7.6, albums: [{ album: "BULLDAWG", score: 8, rated: 2, total: 3 }, { album: null, score: 7.2, rated: 1, total: 1 }] };
      } else if (url.endsWith("/api/ratings") && method === "POST") {
        body = { ratings: [{ track_id: 20, rating: 8, counts: true }] };
      } else if (url.endsWith("/api/ratings")) {
        body = { ratings: [{ track_id: 9, rating: 7.4, counts: true }] };
      }
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function at(screenId: "artist" | "release", page: { site: string; id: string; name?: string }) {
  const v = new View();
  v.settle(["songs", "search", "artist", "release"]);
  if (screenId === "artist") v.openArtist(page as never);
  else v.openRelease(page as never);
  return v;
}

describe("artist pages", () => {
  it("opens from the Artists pill and shows every section", async () => {
    const v = new View();
    v.search("kenny mason");
    render(Shell, { view: v, modules: ["search", "playback"] });
    await fireEvent.click(await screen.findByRole("tab", { name: /Artists/ }));
    await fireEvent.click(await screen.findByRole("button", { name: /Kenny Mason/ }));
    expect(v.screen).toBe("artist");
    expect(await screen.findByText("501K monthly audience")).toBeTruthy();
    expect(screen.getByText("Song 1")).toBeTruthy();
    expect(await screen.findByText("BOUNCE WIT ME")).toBeTruthy();
    expect(screen.getByText("Trevor Spitta")).toBeTruthy();
    expect(screen.getByText("Rapper from Atlanta.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Play Kenny Mason" })).toBeTruthy();
    // Albums and singles can be shown on their own.
    await fireEvent.click(screen.getByRole("tab", { name: "Albums" }));
    expect(screen.queryByText("BOUNCE WIT ME")).toBeNull();
  });

  it("has no play buttons without playback", async () => {
    render(Shell, { view: at("artist", KENNY), modules: ["search"] });
    expect(await screen.findByText("Song 1")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /^Play / })).toBeNull();
  });

  it("opens a release, and the artist link goes back to the artist", async () => {
    const v = at("artist", KENNY);
    render(Shell, { view: v, modules: ["search"] });
    await fireEvent.click(await screen.findByRole("button", { name: /^BULLDAWG/ }));
    expect(v.screen).toBe("release");
    expect(await screen.findByText(/1 of 3 in library/)).toBeTruthy();
    await fireEvent.click(screen.getAllByRole("button", { name: "Kenny Mason" })[0]);
    expect(v.screen).toBe("artist");
  });

  it("a song opens its album, and each other credited artist opens their page", async () => {
    const v = at("artist", KENNY);
    render(Shell, { view: v, modules: ["search"] });
    const popular = await screen.findByRole("list", { name: "Popular songs" });
    // Kenny is the page's own artist, so his name is plain text here.
    expect(within(popular).queryByRole("button", { name: "Kenny Mason" })).toBeNull();
    expect(within(popular).getByText(/JID/).closest("span")?.textContent).toBe("JID, Kenny Mason");
    await fireEvent.click(within(popular).getByRole("button", { name: "Song 1" }));
    expect(v.screen).toBe("release");
    expect(v.page?.id).toBe(FOREVER.id);
    v.back();
    await fireEvent.click(await within(await screen.findByRole("list", { name: "Popular songs" })).findByRole("button", { name: "JID" }));
    expect(v.screen).toBe("artist");
    expect(v.page?.id).toBe(JID.id);
  });

  it("a pasted profile link opens the artist page", async () => {
    const v = new View();
    render(Shell, { view: v, modules: ["search"] });
    const input = screen.getByRole("searchbox");
    await fireEvent.input(input, { target: { value: "https://soundcloud.com/kennymason" } });
    await fireEvent.submit(input.closest("form")!);
    await waitFor(() => expect(v.screen).toBe("artist"));
    expect(v.page?.id).toBe("kennymason");
  });
});

describe("adding a whole release", () => {
  it("adds every missing song and asks the download question once", async () => {
    render(Shell, { view: at("release", { site: "youtube", id: "MPREb_KoDnqehgld3" }), modules: ["search", "downloads"] });
    await fireEvent.click(await screen.findByRole("button", { name: /Add all to library/ }));
    await waitFor(() => expect(calls.filter((c) => c.method === "POST" && c.url.endsWith("/api/tracks")).length).toBe(2));
    const sent = calls.filter((c) => c.method === "POST" && c.url.endsWith("/api/tracks")).map((c) => c.body);
    // Only the fields the backend takes.
    expect(Object.keys(sent[0] as object).sort()).toEqual(
      ["album", "artist", "cover_url", "duration", "released", "source_id", "title", "url", "year"],
    );
    expect(await screen.findByText(/Download these 2 songs locally/)).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Download" }));
    await waitFor(() => expect(calls.filter((c) => c.method === "POST" && c.url.endsWith("/api/downloads")).length).toBe(2));
  });
});

describe("the player links to the song's pages", () => {
  const state = () => ({
    current: NOW,
    index: 0,
    position: 0,
    duration: 180,
    playing: true,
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
    queue: [NOW],
  });

  it("queues a song with its artist and album pages", async () => {
    render(Shell, { view: at("artist", KENNY), modules: ["search", "playback"] });
    await fireEvent.click(await screen.findByRole("button", { name: "Play Song 1" }));
    const play = calls.find((c) => c.url.endsWith("/api/playback/play"));
    const items = (play?.body as { items: { pages?: { release: { id: string }; artists: unknown[] } }[] }).items;
    expect(items[0].pages?.release.id).toBe(FOREVER.id);
    expect(items[0].pages?.artists).toHaveLength(3);
  });

  it("opens the album and each artist from the player bar and now playing", async () => {
    playerState = state();
    const v = new View();
    v.setNowPlaying(true);
    render(Shell, { view: v, modules: ["search", "playback"] });
    const bar = await screen.findByRole("contentinfo", { name: "Player" });
    await fireEvent.click(await within(bar).findByRole("button", { name: "Dance Now" }));
    expect(v.screen).toBe("release");
    expect(v.page?.id).toBe(FOREVER.id);
    const panel = screen.getByRole("complementary", { name: "Now playing" });
    await fireEvent.click(within(panel).getByRole("button", { name: "Kenny Mason" }));
    expect(v.screen).toBe("artist");
    expect(v.page?.id).toBe(KENNY.id);
    await fireEvent.click(within(bar).getByRole("button", { name: "JID" }));
    expect(v.page?.id).toBe(JID.id);
  });

  it("marks the playing song on its album page, even from another upload of it", async () => {
    // Played from search: a different video of the album's second song.
    const other = { ...NOW, url: "https://music.youtube.com/watch?v=ZZZZZZZZZZZ", title: "Song 2", artist: "Kenny Mason", pages: { release: { site: "youtube", id: RELEASE.id } } };
    playerState = { ...state(), current: other, queue: [other] };
    render(Shell, { view: at("release", RELEASE), modules: ["search", "playback"] });
    const list = await screen.findByRole("list", { name: "BULLDAWG songs" });
    await waitFor(() => expect(list.querySelector('[aria-current="true"]')?.textContent).toContain("Song 2"));
    expect(list.querySelectorAll('[aria-current="true"]')).toHaveLength(1);
  });

  it("keeps the playing song's other actions in one More menu", async () => {
    playerState = state();
    render(Shell, { view: new View(), modules: ["search", "playback", "downloads"] });
    const bar = await screen.findByRole("contentinfo", { name: "Player" });
    expect(within(bar).queryByRole("button", { name: /^Download/ })).toBeNull();
    await fireEvent.click(await within(bar).findByRole("button", { name: "More for the playing song" }));
    const menu = await screen.findByRole("menu");
    expect([...menu.querySelectorAll("button")].map((b) => b.textContent?.trim())).toEqual([
      "Play next",
      "Add to queue",
      "Add to library",
      "Download",
      "Go to artist",
      "Go to album",
      "Locate playing song",
      "Copy link",
      "Open on YouTube",
      "Stop after this song",
      "Sleep timer",
    ]);
  });

  it("copies the song's link from its menu", async () => {
    playerState = state();
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    render(Shell, { view: new View(), modules: ["search", "playback"] });
    const bar = await screen.findByRole("contentinfo", { name: "Player" });
    await fireEvent.click(await within(bar).findByRole("button", { name: "More for the playing song" }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Copy link" }));
    expect(writeText).toHaveBeenCalledWith(expect.stringMatching(/^https:\/\/[^/]*youtube\.com\//));
    expect(await screen.findByText("Link copied")).toBeTruthy();
  });

  it("shows plain names when search is off", async () => {
    playerState = state();
    render(Shell, { view: new View(), modules: ["playback"] });
    const bar = await screen.findByRole("contentinfo", { name: "Player" });
    expect(await within(bar).findByText("Dance Now")).toBeTruthy();
    expect(within(bar).queryByRole("button", { name: "Dance Now" })).toBeNull();
    expect(within(bar).queryByRole("button", { name: "JID" })).toBeNull();
  });
});

describe("scores and ratings on pages", () => {
  it("a release shows its score from the whole track list, partial until all are rated", async () => {
    render(Shell, { view: at("release", RELEASE), modules: ["search", "ratings"] });
    expect(await screen.findByText("· Your score 7.4 · 1 of 3 rated")).toBeTruthy();
    const req = calls.find((c) => c.url.endsWith("/api/ratings/release"));
    expect(req?.body).toEqual({
      songs: [
        { track_id: 9, duration: 180 },
        { track_id: null, duration: 180 },
        { track_id: null, duration: 180 },
      ],
    });
  });

  it("rating a song that isn't in the library adds it first", async () => {
    nextId = 20;
    render(Shell, { view: at("release", RELEASE), modules: ["search", "ratings"] });
    const list = await screen.findByRole("list", { name: "BULLDAWG songs" });
    const second = within(list).getAllByRole("listitem")[1];
    await fireEvent.click(within(second).getByRole("button", { name: /^Rate / }));
    const box = within(second).getByRole("textbox");
    await fireEvent.input(box, { target: { value: "8" } });
    await fireEvent.keyDown(box, { key: "Enter" });
    await waitFor(() =>
      expect(calls.find((c) => c.method === "POST" && c.url.endsWith("/api/ratings"))?.body).toEqual({ track_ids: [20], rating: 8 }),
    );
    expect(calls.some((c) => c.method === "POST" && c.url.endsWith("/api/tracks"))).toBe(true);
  });

  it("an artist page shows the artist's score from albums and singles", async () => {
    render(Shell, { view: at("artist", KENNY), modules: ["search", "ratings"] });
    const line = await screen.findByText(/Your score 7.6/);
    expect(line.textContent).toMatch(/Your score 7.6 · from 1 album and singles/);
    expect(line.getAttribute("title")).toBe("BULLDAWG: 8.0 · 2 of 3 rated\nSingles: 7.2");
    expect(calls.some((c) => c.url.includes("/api/ratings/artist?name=Kenny%20Mason"))).toBe(true);
  });

  it("shows no score with the ratings module off", async () => {
    render(Shell, { view: at("release", RELEASE), modules: ["search"] });
    await screen.findByRole("list", { name: "BULLDAWG songs" });
    expect(screen.queryByText(/Your score/)).toBeNull();
  });
});

describe("albums and saving for later (feedback round 1)", () => {
  it("search has an Albums pill with both sites, and Songs says YouTube Music", async () => {
    const v = new View();
    v.settle(["songs", "search", "artist", "release"]);
    v.search("bulldawg");
    render(Shell, { view: v, modules: ["search", "later"] });
    expect(await screen.findByRole("tab", { name: /Songs/ })).toBeTruthy();
    await fireEvent.click(screen.getByRole("tab", { name: /Albums/ }));
    const grid = await screen.findByLabelText("Online albums");
    expect(within(grid).getByText("BULLDAWG")).toBeTruthy();
    expect(within(grid).getByText("Album · 2026 · Kenny Mason")).toBeTruthy();
    // A right-click saves an album for later.
    await fireEvent.contextMenu(within(grid).getByRole("button", { name: /BULLDAWG/ }));
    const menu = await screen.findByRole("menu");
    await fireEvent.click(within(menu).getByRole("menuitem", { name: "Save for later" }));
    await waitFor(() =>
      expect(calls.find((c) => c.method === "POST" && c.url.endsWith("/api/later"))?.body).toMatchObject({
        kind: "release",
        id: "MPREb_KoDnqehgld3",
        artist: "Kenny Mason",
      }),
    );
  });

  it("a release page keeps its Save for later icon", async () => {
    render(Shell, { view: at("release", RELEASE), modules: ["search", "later"] });
    const b = await screen.findByRole("button", { name: "Save BULLDAWG for later" });
    expect(b.getAttribute("title")).toBe("Save for later");
  });
});
