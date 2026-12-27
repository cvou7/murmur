// One artist page across the library and the sites.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import Shell from "../components/Shell.svelte";
import { View } from "../lib/view.svelte";
import { artistNames, findSource, lineCredits, nameKey, titleKey, yourPlays } from "../lib/artists.svelte";

const YT = "UCaaaaaaaaaaaaaaaaaaaaaa";
const track = (id: number, title: string, artist: string, album: string | null) => ({
  id,
  source: "file",
  source_id: null,
  source_url: null,
  title,
  artist,
  file_path: `C:/Music/${title}.mp3`,
  format: "mp3",
  added_at: "2026-12-01T00:00:00Z",
  album,
  duration: 180,
  cover_url: null,
});
const TRACKS = [
  { ...track(1, "song one", "alyx trick", "First Album"), release_kind: "album", release_page: { site: "youtube", id: "MPREb_firstalbum00" } },
  { ...track(2, "song two", "alyx trick; Otuka", "First Album"), release_kind: "album", release_page: { site: "youtube", id: "MPREb_firstalbum00" } },
  { ...track(3, "old song", "trustt", "old song"), release_kind: "single" },
];
const CREDITS = { "1": ["alyx trick"], "2": ["alyx trick", "Otuka"], "3": ["trustt"] };

const IDENTITY = {
  name: "alyx trick",
  state: "found",
  mbid: "11111111-1111-1111-1111-111111111111",
  disambiguation: null,
  sources: { local: "alyx trick", youtube: YT, soundcloud: "alyxtrick" },
  local_names: ["alyx trick", "trustt"],
  formerly: ["trustt"],
  credited_as: [],
  aka: [
    { name: "side act", site: "musicbrainz", id: "33333333-3333-3333-3333-333333333333", own: null, library_names: [] },
    { name: "childofglut", site: "local", id: "childofglut", own: 9, library_names: ["childofglut"] },
    { name: "haze act", site: "discogs", id: "501", own: null, library_names: [] },
  ],
  genres: ["digicore", "rage"],
  old_mbids: ["22222222-2222-2222-2222-222222222222"],
  from_discogs: true,
  links: [
    { label: "Bandcamp", url: "https://alyx.bandcamp.com/", own: null },
    { label: "MusicBrainz", url: "https://musicbrainz.org/artist/11111111-1111-1111-1111-111111111111", own: null },
    { label: "Instagram", url: "https://instagram.com/alyx", own: 5 },
  ],
};

class FakeEventSource {
  static CLOSED = 2;
  readyState = 1;
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  addEventListener() {}
  close() {}
}

let akaCount = 0;
let lbConnected = true;
let numbers: unknown = null;
let calls: { method: string; url: string; body: unknown }[] = [];

beforeEach(() => {
  localStorage.clear();
  akaCount = 0;
  lbConnected = true;
  numbers = { connected: true, plays: 1420, plays_as_of: 1766400000, listeners: 3210 };
  calls = [];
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
      let body: unknown = { tracks: TRACKS, total: TRACKS.length };
      if (url.includes("/api/listenbrainz/artist")) body = numbers;
      else if (url.endsWith("/api/listenbrainz")) body = { connected: lbConnected, scrobble: true };
      else if (url.includes("site=discogs")) body = { ...IDENTITY, name: "haze act", mbid: null, state: "none", sources: { local: null, youtube: null, soundcloud: null }, local_names: [], formerly: [], aka: [] };
      else if (url.includes("/api/artists/credits")) body = { credits: CREDITS };
      else if (url.includes("/api/artists/identity"))
        body = akaCount
          ? { ...IDENTITY, aka: Array.from({ length: akaCount }, (_, i) => ({ name: `name ${i + 1}`, site: "discogs", id: String(i + 1), own: null, library_names: [] })) }
          : IDENTITY;
      else if (url.endsWith("/api/artists/local"))
        body = { name: "alyx trick", tracks: TRACKS, albums: [
            { title: "First Album", tracks: [1, 2], kind: "album" },
            { title: "old song", tracks: [3], kind: "single" },
          ],
          appears_on: [],
        };
      else if (url.includes("/api/artists/aliases")) body = method === "DELETE" ? null : { id: 10, name: "syxxru" };
      else if (url.includes("/api/artists/links")) body = method === "DELETE" ? null : { id: 6, url: "x" };
      else if (url.includes("/api/search/artists?site=soundcloud"))
        body = { site: "soundcloud", query: "x", offset: 0, more: false, results: [
            { site: "soundcloud", id: "alyxtrick", name: "alyx trick", image: null, subtitle: null },
            { site: "soundcloud", id: "diegointhedark", name: "diegointhedark", image: "https://i1.sndcdn.com/d.jpg", subtitle: "1.2K followers" },
          ] };
      else if (url.includes("/api/search/artists?site=youtube")) body = { site: "youtube", query: "x", offset: 0, more: false, results: [] };
      else if (url.includes("/api/artists/musicbrainz"))
        body = { artists: [{ id: "88888888-8888-8888-8888-888888888888", name: "diegointhedark", disambiguation: "rapper", kind: "Person", country: null }] };
      else if (url.includes("/api/search/link")) body = { page: url.includes("soundcloud.com%2Fsyxxru") ? { kind: "artist", site: "soundcloud", id: "syxxru" } : null };
      else if (url.includes("/api/search/artist?site=soundcloud&id=syxxru"))
        body = { site: "soundcloud", id: "syxxru", name: "syxxru", image: null, banner: null, audience: null, description: null, popular: [], videos: [], link: "https://soundcloud.com/syxxru" };
      else if (url.includes("/api/search/artist?"))
        body = {
          site: "youtube",
          id: YT,
          name: "alyx trick",
          image: "https://yt3.googleusercontent.com/pic",
          banner: null,
          audience: "10K monthly audience",
          description: null,
          popular: [],
          videos: [],
          link: `https://music.youtube.com/channel/${YT}`,
        };
      else if (url.includes("/api/search/artist/releases")) body = { releases: [], notice: null };
      else if (url.includes("/api/search/release?"))
        body = { site: "youtube", id: "MPREb_firstalbum00", title: "First Album", kind: "album", year: 2024, artist: "alyx trick", artist_page: null, cover_url: null, tracks: [
            { url: "https://music.youtube.com/watch?v=aaaaaaaaaaa", source_id: "aaaaaaaaaaa", title: "song one", artist: "alyx trick", album: "First Album", duration: 180, cover_url: null, library: { track_id: 1, downloaded: true }, artists: [], release_page: null, plays: null, track_number: 1 },
            { url: "https://music.youtube.com/watch?v=bbbbbbbbbbb", source_id: "bbbbbbbbbbb", title: "song four", artist: "alyx trick", album: "First Album", duration: 200, cover_url: null, library: null, artists: [], release_page: null, plays: null, track_number: 2 },
            { url: "https://music.youtube.com/watch?v=ccccccccccc", source_id: "ccccccccccc", title: "song five", artist: "alyx trick", album: "First Album", duration: 210, cover_url: null, library: null, artists: [], release_page: null, plays: null, track_number: 3 },
          ], track_count: 3, link: "https://music.youtube.com/browse/MPREb_firstalbum00" };
      else if (url.includes("/api/search/artist/related")) body = { artists: [] };
      else if (url.includes("/api/search/artist/tracks")) body = { tracks: [] };
      else if (url.includes("/api/playback/plays/counts")) body = { counts: { "2": 4 } };
      if (method === "DELETE") return new Response(null, { status: 204 });
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const ON = ["search", "playback", "artists"];

describe("library artists as links", () => {
  it("cuts an artist line into its credited names", () => {
    expect(lineCredits("JID & Kenny Mason", ["JID", "Kenny Mason"])).toEqual([
      { text: "JID", page: { site: "local", id: "JID" } },
      { text: " & ", page: null },
      { text: "Kenny Mason", page: { site: "local", id: "Kenny Mason" } },
    ]);
    expect(lineCredits("Tyler, The Creator", ["Tyler, The Creator"])).toHaveLength(1);
    expect(lineCredits("Someone", [])).toEqual([]);
    expect(nameKey("Lucy  Bedroque!")).toBe(nameKey("lucy bedroque"));
  });

  it("opens a library artist's page from Songs", async () => {
    const v = new View();
    v.go("songs");
    render(Shell, { view: v, modules: ON });
    const row = (await screen.findByText("song two")).closest("[role=row], li, .row") as HTMLElement;
    await fireEvent.click(await within(row).findByRole("button", { name: "Otuka" }));
    expect(v.screen).toBe("artist");
    expect(v.page).toMatchObject({ site: "local", id: "Otuka" });
  });

  it("leaves names as text with the module off", async () => {
    const v = new View();
    v.go("songs");
    render(Shell, { view: v, modules: ["search", "playback"] });
    await screen.findByText("song two");
    expect(screen.queryByRole("button", { name: "Otuka" })).toBeNull();
    expect(calls.some((c) => c.url.includes("/api/artists"))).toBe(false);
  });
});

describe("a library artist's page", () => {
  function open(modules = ON) {
    const v = new View();
    v.settle(["songs", "search", "artist", "release"]);
    v.openArtist({ site: "local", id: "alyx trick", name: "alyx trick" });
    render(Shell, { view: v, modules });
    return v;
  }

  it("shows the songs, albums, sources, names and genres", async () => {
    open();
    expect(await screen.findByRole("heading", { name: "alyx trick", level: 1 })).toBeTruthy();
    const sources = await screen.findByRole("group", { name: "Sources" });
    await waitFor(() => expect(within(sources).getAllByRole("button")).toHaveLength(3));
    expect(within(sources).getByRole("button", { name: "Your library" }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByText("Formerly trustt")).toBeTruthy();
    expect(screen.getByRole("button", { name: "side act" })).toBeTruthy();
    // Several other names read as a list, each its own link.
    expect(screen.getByText(/Also known as/).textContent?.replace(/\s+/g, " ")).toBe("Also known as side act, childofglut, haze act");
    expect(screen.getByText("digicore")).toBeTruthy();
    expect(await screen.findByRole("heading", { name: "Releases" })).toBeTruthy();
    expect(screen.getByRole("button", { name: /First Album/ })).toBeTruthy();
    // Each release says what type its site gave it.
    expect(screen.getByText("Album · 2 in your library")).toBeTruthy();
    expect(screen.getByText("Single · 1 in your library")).toBeTruthy();
    await fireEvent.click(screen.getByRole("tab", { name: "Albums" }));
    expect(screen.queryByText("Single · 1 in your library")).toBeNull();
    await fireEvent.click(screen.getByRole("tab", { name: "Singles & EPs" }));
    expect(screen.queryByText("Album · 2 in your library")).toBeNull();
    expect(screen.getByText("Single · 1 in your library")).toBeTruthy();
    await fireEvent.click(screen.getByRole("tab", { name: "All" }));
    expect(screen.getByRole("heading", { name: "Popular" })).toBeTruthy();
    expect(screen.getByText("4 plays")).toBeTruthy();
    // The old name's songs are asked for too.
    await waitFor(() =>
      expect(calls.some((c) => c.url.endsWith("/api/artists/local") && JSON.stringify(c.body) === JSON.stringify({ names: ["alyx trick", "trustt"] }))).toBe(
        true,
      ),
    );
  });

  it("swaps to a site's page in place", async () => {
    const v = open();
    const sources = await screen.findByRole("group", { name: "Sources" });
    await waitFor(() => expect(within(sources).getAllByRole("button")).toHaveLength(3));
    const back = v.canBack;
    await fireEvent.click(within(sources).getByRole("button", { name: "YouTube Music" }));
    expect(v.page).toMatchObject({ site: "youtube", id: YT });
    expect(v.canBack).toBe(back);
    expect(await screen.findByText("10K monthly audience")).toBeTruthy();
    // Still the same artist: no second identity lookup (one quick look
    // from saved links, one full one).
    const asked = calls.filter((c) => c.url.includes("/api/artists/identity"));
    expect(asked.filter((c) => !c.url.includes("quick=1"))).toHaveLength(1);
    expect(asked.filter((c) => c.url.includes("quick=1"))).toHaveLength(1);
    await fireEvent.click(within(sources).getByRole("button", { name: "Your library" }));
    expect(v.page).toMatchObject({ site: "local" });
  });

  it("opens an also-known-as page", async () => {
    const v = open();
    await fireEvent.click(await screen.findByRole("button", { name: "side act" }));
    expect(v.page?.site === "local" || v.page?.site === "musicbrainz").toBe(true);
    await waitFor(() => expect(calls.some((c) => c.url.includes("site=musicbrainz"))).toBe(true));
  });

  it("opens, adds and removes links", async () => {
    const opened = vi.fn();
    vi.stubGlobal("open", opened);
    open();
    await fireEvent.click(await screen.findByRole("button", { name: "Bandcamp" }));
    expect(opened).toHaveBeenCalledWith("https://alyx.bandcamp.com/", "_blank", "noopener");

    await fireEvent.click(screen.getByRole("button", { name: "Remove the Instagram link" }));
    await waitFor(() => expect(calls.some((c) => c.method === "DELETE" && c.url.endsWith("/api/artists/links/5"))).toBe(true));

    // Any other link goes in through the same panel as sources.
    await fireEvent.click(screen.getByRole("button", { name: "More for alyx trick" }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Add a source…" }));
    const box = await screen.findByRole("textbox", { name: "Artist name or link" });
    await fireEvent.input(box, { target: { value: "https://alyx.bandcamp.com/album/x" } });
    await fireEvent.click(await screen.findByRole("option", { name: /alyx\.bandcamp\.com/ }, { timeout: 2000 }));
    await waitFor(() =>
      expect(calls.find((c) => c.method === "POST" && c.url.endsWith("/api/artists/links"))?.body).toEqual({
        site: "local",
        id: "alyx trick",
        url: "https://alyx.bandcamp.com/album/x",
      }),
    );
    expect(await screen.findByText("Added the alyx.bandcamp.com link")).toBeTruthy();
  });

  it("adds, uses and removes other names", async () => {
    const v = open();
    // A hand-tied name in the library: its songs can join this page.
    const sw = await screen.findByRole("button", { name: "Show songs from these names" });
    expect(sw.getAttribute("aria-pressed")).toBe("false");
    await fireEvent.click(sw);
    expect(sw.getAttribute("aria-pressed")).toBe("true");
    await waitFor(() =>
      expect(
        calls.some(
          (c) => c.url.endsWith("/api/artists/local") && JSON.stringify(c.body) === JSON.stringify({ names: ["alyx trick", "trustt", "childofglut"] }),
        ),
      ).toBe(true),
    );
    expect(localStorage.getItem(`strata.artist.includeOthers.${nameKey("alyx trick")}`)).toBe("1");

    await fireEvent.click(screen.getByRole("button", { name: "Remove childofglut as another name" }));
    await waitFor(() => expect(calls.some((c) => c.method === "DELETE" && c.url.endsWith("/api/artists/aliases/9"))).toBe(true));

    // Another name, picked by typing it: the library's names are offered too.
    await fireEvent.click(screen.getByRole("button", { name: "More for alyx trick" }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Add an alias…" }));
    let box = await screen.findByRole("textbox", { name: "Artist name or link" });
    await fireEvent.input(box, { target: { value: "otu" } });
    const lib = await screen.findByRole("group", { name: "Your library" }, { timeout: 2000 });
    await fireEvent.click(within(lib).getByRole("option", { name: /Otuka/ }));
    await waitFor(() =>
      expect(calls.find((c) => c.method === "POST" && c.url.endsWith("/api/artists/aliases"))?.body).toEqual({
        site: "local",
        id: "alyx trick",
        name: "alyx trick",
        other: "Otuka",
        other_name: "Otuka",
      }),
    );

    // Or a pasted link: that one artist, named by its page.
    calls = [];
    await fireEvent.click(screen.getByRole("button", { name: "More for alyx trick" }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Add an alias…" }));
    box = await screen.findByRole("textbox", { name: "Artist name or link" });
    await fireEvent.input(box, { target: { value: "https://soundcloud.com/syxxru" } });
    await fireEvent.click(await screen.findByRole("option", { name: /syxxru/ }, { timeout: 2000 }));
    await waitFor(() =>
      expect(calls.find((c) => c.method === "POST" && c.url.endsWith("/api/artists/aliases"))?.body).toEqual({
        site: "local",
        id: "alyx trick",
        name: "alyx trick",
        other: "https://soundcloud.com/syxxru",
        other_name: "syxxru",
      }),
    );

    await fireEvent.click(screen.getByRole("button", { name: "childofglut" }));
    expect(v.page).toMatchObject({ site: "local", id: "childofglut" });
  });

  it("links the same artist on another site by name, with undo", async () => {
    open();
    await screen.findByRole("heading", { name: "alyx trick", level: 1 });
    await fireEvent.click(screen.getByRole("button", { name: "More for alyx trick" }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Add a source…" }));
    const box = await screen.findByRole("textbox", { name: "Artist name or link" });
    await fireEvent.input(box, { target: { value: "diego" } });
    const sc = await screen.findByRole("group", { name: "SoundCloud" }, { timeout: 2000 });
    // The account already joined to this artist isn't offered again.
    await waitFor(() => expect(within(sc).getAllByRole("option")).toHaveLength(1));
    expect(within(sc).getByRole("option").textContent).toContain("1.2K followers");
    const mb = await screen.findByRole("group", { name: "MusicBrainz" });
    expect(within(mb).getByRole("option").textContent).toContain("rapper");
    expect(within(await screen.findByRole("group", { name: "YouTube Music" })).getByText("Nothing found")).toBeTruthy();
    // The library isn't offered for the same artist: that's another name.
    expect(screen.queryByRole("group", { name: "Your library" })).toBeNull();

    await fireEvent.click(within(sc).getByRole("option", { name: /diegointhedark/ }));
    await waitFor(() =>
      expect(calls.find((c) => c.method === "POST" && c.url.endsWith("/api/artists/links"))?.body).toEqual({
        site: "local",
        id: "alyx trick",
        url: "https://soundcloud.com/diegointhedark",
      }),
    );
    expect(screen.queryByRole("dialog", { name: "Add a source" })).toBeNull();
    expect(await screen.findByText("Added diegointhedark as a source")).toBeTruthy();
    // The page asks again who the artist is.
    await waitFor(() => expect(calls.filter((c) => c.url.includes("/api/artists/identity")).length).toBeGreaterThan(1));
    await fireEvent.click(screen.getByRole("button", { name: "Undo" }));
    await waitFor(() => expect(calls.some((c) => c.method === "DELETE" && c.url.endsWith("/api/artists/links/6"))).toBe(true));
  });

  it("doesn't offer the page's own site for the same artist, and reads pasted links", async () => {
    const v = new View();
    v.settle(["songs", "search", "artist", "release"]);
    v.openArtist({ site: "soundcloud", id: "alyxtrick", name: "alyx trick" });
    render(Shell, { view: v, modules: ON });
    await fireEvent.click(await screen.findByRole("button", { name: "More for alyx trick" }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Add a source…" }));
    const box = await screen.findByRole("textbox", { name: "Artist name or link" });
    await fireEvent.input(box, { target: { value: "diego" } });
    await screen.findByRole("group", { name: "MusicBrainz" }, { timeout: 2000 });
    expect(screen.queryByRole("group", { name: "SoundCloud" })).toBeNull();
    await fireEvent.input(box, { target: { value: "https://soundcloud.com/syxxru" } });
    expect(await screen.findByText(/already on SoundCloud/, {}, { timeout: 2000 })).toBeTruthy();
    // Any other site is a plain link; a YouTube @handle needs the channel link.
    await fireEvent.input(box, { target: { value: "https://example.com/x" } });
    expect(await screen.findByRole("option", { name: /example\.com/ }, { timeout: 2000 })).toBeTruthy();
    await fireEvent.input(box, { target: { value: "https://www.youtube.com/@someone" } });
    expect(await screen.findByText(/channel's link/, {}, { timeout: 2000 })).toBeTruthy();
    await fireEvent.keyDown(box, { key: "Escape" });
    expect(screen.queryByRole("textbox", { name: "Artist name or link" })).toBeNull();
  });

  it("opens a library album", async () => {
    const v = open();
    await fireEvent.click(await screen.findByRole("button", { name: /First Album/ }));
    expect(v.screen).toBe("release");
    expect(v.page?.site).toBe("local");
    expect(await screen.findByText("Album in your library")).toBeTruthy();
    expect(await screen.findByText("song two")).toBeTruthy();
    // The whole album from its site: your songs marked, the rest to add.
    expect(await screen.findByText("song four")).toBeTruthy();
    expect(screen.getByText("2 of 4 in your library. The rest are shown dimmed.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Add all to library" })).toBeTruthy();
  });
});

describe("one way to show a song's artists", () => {
  const lib = { known: (n: string) => ({ lucybedroque: "Lucy Bedroque", prettifun: "prettifun", tylerthecreator: "Tyler, The Creator" })[nameKey(n)] ?? null };
  const text = (c: { text: string }[]) => c.map((x) => x.text).join(", ");

  it("cuts unlinked text at separators and links names the library has", () => {
    const c = artistNames([{ text: "Lucy bedroque & prettifun", page: null }], lib);
    expect(text(c)).toBe("Lucy Bedroque, prettifun");
    expect(c.map((x) => x.page)).toEqual([
      { site: "local", id: "Lucy Bedroque" },
      { site: "local", id: "prettifun" },
    ]);
    expect(text(artistNames([{ text: "Someone x Other feat. Third", page: null }], null))).toBe("Someone, Other, Third");
  });

  it("gives a page shared by several names only to the name it is", () => {
    const sc = { site: "soundcloud" as const, id: "prettifun" };
    const c = artistNames([{ text: "Lucy Bedroque, prettifun", page: sc }], lib);
    expect(c.map((x) => x.page)).toEqual([{ site: "local", id: "Lucy Bedroque" }, sc]);
    const yt = { site: "youtube" as const, id: "UCa" };
    expect(artistNames([{ text: "Someone & Other", page: yt }], null).map((x) => x.page)).toEqual([null, null]);
  });

  it("keeps site links and a whole name the library knows", () => {
    const yt = { site: "youtube" as const, id: "UCa" };
    const c = artistNames(
      [
        { text: "Lucy bedroque", page: yt },
        { text: " & ", page: null },
        { text: "Tyler, The Creator", page: null },
      ],
      lib,
    );
    expect(text(c)).toBe("Lucy Bedroque, Tyler, The Creator");
    expect(c[0].page).toEqual(yt);
    expect(c[1].page).toEqual({ site: "local", id: "Tyler, The Creator" });
  });
});

describe("finding a library artist's site account", () => {
  function sites(accounts: Record<string, { name: string; popular: string[]; releases: string[]; albums?: Record<string, string[]> }>) {
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL) => {
        const u = new URL(String(input), "http://localhost");
        const id = u.searchParams.get("id") ?? "";
        let body: unknown = {};
        if (u.pathname.endsWith("/api/search/artists"))
          body = { site: "youtube", query: "", results: Object.entries(accounts).map(([i, a]) => ({ site: "youtube", id: i, name: a.name, image: null, subtitle: null })) };
        else if (u.pathname.endsWith("/api/search/artist")) body = { popular: accounts[id].popular.map((title) => ({ title })) };
        else if (u.pathname.endsWith("/api/search/artist/releases"))
          body = {
            releases: [
              ...accounts[id].releases.map((title) => ({ title, kind: "single" })),
              ...Object.keys(accounts[id].albums ?? {}).map((a) => ({ id: a, title: a, kind: "album" })),
            ],
            notice: null,
          };
        else if (u.pathname.endsWith("/api/search/release")) {
          const owner = Object.values(accounts).find((a) => a.albums?.[id]);
          body = { tracks: (owner?.albums?.[id] ?? []).map((title) => ({ title })) };
        }
        return new Response(JSON.stringify(body), { status: 200 });
      }),
    );
  }

  it("keeps a song title's own words", () => {
    expect(titleKey("Ultraviolet (prod. Someone)")).toBe(titleKey("ULTRAVIOLET"));
    expect(titleKey("Song feat. X")).toBe(titleKey("song"));
  });

  it("takes the one account with the name and one of the library's songs", async () => {
    sites({
      UCa: { name: "prettifun", popular: ["Other"], releases: ["Ultraviolet"] },
      UCb: { name: "prettifun fan", popular: ["Ultraviolet"], releases: [] },
    });
    expect(await findSource("youtube", "Prettifun", ["Ultraviolet (prod. Z)"])).toMatchObject({
      id: "UCa",
      url: "https://music.youtube.com/channel/UCa",
      song: "Ultraviolet (prod. Z)",
    });
  });

  it("looks inside albums on YouTube Music", async () => {
    sites({ UCa: { name: "prettifun", popular: [], releases: ["Other"], albums: { "Hi-Fi": ["Intro", "Fuck The Industry"] } } });
    expect(await findSource("youtube", "prettifun", ["Fuck the Industry"])).toMatchObject({ id: "UCa", song: "Fuck the Industry" });
  });

  it("finds nothing without a shared song, or with two matching accounts", async () => {
    sites({ UCa: { name: "prettifun", popular: ["Other"], releases: [] } });
    expect(await findSource("youtube", "prettifun", ["Ultraviolet"])).toBeNull();
    sites({
      UCa: { name: "prettifun", popular: ["Ultraviolet"], releases: [] },
      UCb: { name: "Prettifun", popular: ["Ultraviolet"], releases: [] },
    });
    expect(await findSource("youtube", "prettifun", ["Ultraviolet"])).toBeNull();
  });
});

describe("your plays and listeners", () => {
  const LB = [...ON, "listenbrainz"];
  function open(modules = LB) {
    const v = new View();
    v.settle(["songs", "search", "artist", "release"]);
    v.openArtist({ site: "local", id: "alyx trick", name: "alyx trick" });
    render(Shell, { view: v, modules });
    return v;
  }
  const asked = () => calls.filter((c) => c.url.includes("/api/listenbrainz/artist"));

  it("shows both on every tab, asked for once", async () => {
    const v = open();
    expect(await screen.findByText("Your plays 1,420")).toBeTruthy();
    expect(screen.getByText("3,210 listeners on ListenBrainz")).toBeTruthy();
    expect(screen.getByText("Your plays 1,420").title).toMatch(/^Counted by ListenBrainz, as of /);
    const sources = screen.getByRole("group", { name: "Sources" });
    await fireEvent.click(within(sources).getByRole("button", { name: "YouTube Music" }));
    expect(v.page).toMatchObject({ site: "youtube" });
    expect(await screen.findByText("10K monthly audience")).toBeTruthy();
    expect(screen.getByText("Your plays 1,420")).toBeTruthy();
    expect(screen.getByText("3,210 listeners on ListenBrainz")).toBeTruthy();
    expect(asked()).toHaveLength(1);
    expect(asked()[0].url).toContain("old=22222222");
    // "Look up again" asks both again.
    await fireEvent.click(screen.getByRole("button", { name: "More for alyx trick" }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Look up again" }));
    await waitFor(() => expect(asked().some((c) => c.url.includes("refresh=1"))).toBe(true));
  });

  it("shows only library plays without ListenBrainz", async () => {
    open(ON);
    expect((await screen.findByText("Your plays 4")).title).toBe("Plays of their songs in your library");
    expect(screen.queryByText(/ListenBrainz/)).toBeNull();
    expect(asked()).toHaveLength(0);
  });

  it("asks nothing while no account is connected", async () => {
    lbConnected = false;
    open();
    expect(await screen.findByText("Your plays 4")).toBeTruthy();
    expect(asked()).toHaveLength(0);
  });

  it("uses the larger count, and shows nothing for nothing", () => {
    const lb = (plays: number | null) => ({ connected: true, plays, plays_as_of: null, listeners: null });
    expect(yourPlays(10, lb(12))?.plays).toBe(12);
    expect(yourPlays(12, lb(10))?.plays).toBe(12);
    expect(yourPlays(3, lb(null))?.plays).toBe(3);
    expect(yourPlays(0, null)).toBeNull();
  });

  it("folds a long list of other names", async () => {
    akaCount = 12;
    open();
    expect(await screen.findByRole("button", { name: "name 8" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "name 9" })).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "and 4 more" }));
    expect(screen.getByRole("button", { name: "name 12" })).toBeTruthy();
  });

  it("opens a name from Discogs, and says where details are from", async () => {
    const v = open();
    expect(await screen.findByText("Some of this comes from Discogs.")).toBeTruthy();
    await fireEvent.click(await screen.findByRole("button", { name: "haze act" }));
    expect(v.page).toMatchObject({ site: "discogs", id: "501" });
    expect(await screen.findByText(/neither MusicBrainz nor Discogs lists/)).toBeTruthy();
  });
});
