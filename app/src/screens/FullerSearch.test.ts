// the Top pill, the Playlists pill and community playlist pages,
// more results as you scroll, and online lyric search.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import Shell from "../components/Shell.svelte";
import { View } from "../lib/view.svelte";
import { linkIntent } from "../lib/linkintent.svelte";

const song = (i: number) => ({
  url: `https://music.youtube.com/watch?v=vid${String(i).padStart(8, "0")}`,
  source_id: `vid${String(i).padStart(8, "0")}`,
  title: `Song ${i}`,
  artist: "Lucy Bedroque",
  album: null,
  duration: 120,
  cover_url: null,
  library: null,
  artist_page: null,
  plays: null,
  track_number: null,
  // Every third song is on an album, which says its year.
  release_page: i % 3 === 0 ? { site: "youtube", id: `MPREb_album${i}` } : null,
});

const GYM = {
  id: 3,
  name: "Digicore gym",
  description: null,
  folder_id: null,
  track_count: 4,
  downloaded_count: 0,
  duration: 600,
  covers: [],
  picture: null,
  created_at: "",
  updated_at: "",
};

const GONE_ID = "PLgonegonegonegonegone12";

const COMMUNITY = {
  site: "youtube",
  id: "PL6W8_Tj9ix7zLi-zY19nprluehUAZVtV9",
  title: "hyperpop + digicore beats!!!",
  owner: "szvmek",
  subtitle: "8.5K views",
  cover_url: null,
  featured: false,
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

/** Says every marker is in view at once, like scrolling to the bottom. */
class FakeIntersectionObserver {
  cb: (e: { isIntersecting: boolean }[]) => void;
  constructor(cb: (e: { isIntersecting: boolean }[]) => void) {
    this.cb = cb;
  }
  observe() {
    queueMicrotask(() => this.cb([{ isIntersecting: true }]));
  }
  disconnect() {}
}

let calls: { method: string; url: string; body: unknown }[] = [];
let imports: unknown[] = [];

beforeEach(() => {
  localStorage.clear();
  calls = [];
  imports = [];
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  vi.stubGlobal("IntersectionObserver", FakeIntersectionObserver);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      calls.push({ method, url, body: init?.body ? JSON.parse(String(init.body)) : undefined });
      const p = new URL(url, "http://x").searchParams;
      const offset = Number(p.get("offset") ?? 0);
      let body: unknown = { tracks: [], total: 0 };
      if (url.includes("/api/lyrics/search/online")) {
        body = {
          query: "is this the real life",
          results: [
            { track_id: null, url: song(1).url, title: "Song 1", artist: "Lucy Bedroque", duration: 120, cover_url: null,
              line: "is this the real life", next_line: null, time: 3, source: "youtube_music", typos: 0 },
          ],
        };
      } else if (url.includes("/api/lyrics/search")) {
        body = { query: "x", results: [] };
      } else if (url.includes("/api/search/playlists")) {
        const site = p.get("site");
        body = { site, query: "digicore", results: site === "youtube" ? [COMMUNITY] : [], offset, more: false };
      } else if (url.includes("/api/search/playlist?") && p.get("id") === GONE_ID) {
        // One song the site shows grayed out, with no link left.
        body = {
          site: "youtube",
          id: GONE_ID,
          title: "Half gone",
          owner: null,
          owner_page: null,
          description: null,
          cover_url: null,
          tracks: [song(1), { ...song(9), url: "", source_id: "", title: "Gone song", unavailable: true }, song(2)],
          track_count: 4,
          more: false,
          link: `https://music.youtube.com/playlist?list=${GONE_ID}`,
        };
      } else if (url.includes("/api/search/playlist?")) {
        // A playlist of 3 songs, read 2 at a time.
        const all = [song(1), song(2), song(3)];
        body = {
          site: "youtube",
          id: COMMUNITY.id,
          title: COMMUNITY.title,
          owner: "szvmek",
          owner_page: null,
          description: null,
          cover_url: null,
          tracks: all.slice(offset, offset + 2),
          track_count: 3,
          more: offset + 2 < 3,
          link: `https://music.youtube.com/playlist?list=${COMMUNITY.id}`,
        };
      } else if (url.includes("/api/search/years")) {
        const ids = (JSON.parse(String(init?.body)) as { ids: string[] }).ids;
        body = { years: Object.fromEntries(ids.map((id) => [id, 2020 + Number(id.replace(/\D/g, ""))])) };
      } else if (url.includes("/api/search/albums")) {
        const site = p.get("site");
        // The same album on both sites, under slightly different names.
        const results =
          site === "youtube"
            ? [{ site, id: "MPREb_unmusique", title: "Unmusique", kind: "album", year: 2025, cover_url: null, artist: "Lucy Bedroque" }]
            : [{ site, id: "lucybedroque/sets/unmusique", title: "Unmusique", kind: "album", year: 2025, cover_url: null, artist: "lucybedroque" }];
        body = { site, query: "digicore", results, offset, more: false };
      } else if (url.includes("/api/search/artists")) {
        body = { site: p.get("site"), query: "digicore", results: [], offset, more: false };
      } else if (url.includes("/api/search?")) {
        const source = p.get("source");
        // YouTube Music songs: 25 in all, in pages of 20.
        const n = source === "songs" ? 25 : 0;
        const results = Array.from({ length: Math.max(0, Math.min(20, n - offset)) }, (_, i) => song(offset + i));
        body = { source, query: "digicore", results, notice: null, offset, more: offset + 20 < n };
      } else if (url.includes("/api/downloads/settings")) {
        body = { on_add: "never" };
      } else if (url.endsWith("/api/playlist_import/imports")) {
        body = imports;
      } else if (url.endsWith("/api/playlists") && method === "POST") {
        const name = (JSON.parse(String(init?.body)) as { name: string }).name;
        body = { ...GYM, id: 50, name, track_count: 0 };
      } else if (url.endsWith("/api/playlists/site") && method === "POST") {
        const b = JSON.parse(String(init?.body)) as Record<string, unknown>;
        body = { id: 7, folder_id: null, link: "", added_at: "", updated_at: "", track_count: null, ...b };
      } else if (url.endsWith("/api/tracks") && method === "POST") {
        const b = JSON.parse(String(init?.body)) as { url: string; title: string };
        body = { track: { id: 100 + calls.filter((c) => c.url.endsWith("/api/tracks")).length, title: b.title, source_url: b.url, file_path: null }, added: true };
      } else if (url.endsWith("/api/playlists")) {
        body = { playlists: [GYM], folders: [] };
      }
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function onSearch(query = "digicore", source?: Parameters<View["setSource"]>[0]) {
  const v = new View();
  v.search(query);
  if (source) v.setSource(source);
  return v;
}

describe("Top pill", () => {
  it("opens first, with the first songs and a row of online playlists, each with See all", async () => {
    const view = onSearch();
    render(Shell, { view, modules: ["search", "playlists"] });
    expect(view.source).toBe("top");
    expect(await screen.findByText("Song 0")).toBeTruthy();
    expect(screen.queryByText("Song 5")).toBeNull();
    const row = await screen.findByLabelText("Top playlists");
    expect(await within(row).findByText("hyperpop + digicore beats!!!")).toBeTruthy();
    // The library's own are under the Library pill, not here.
    expect(within(row).queryByText("Digicore gym")).toBeNull();
    const seeAll = screen.getAllByRole("button", { name: "See all" });
    await fireEvent.click(seeAll[seeAll.length - 1]);
    expect(view.source).toBe("playlists");
  });
});

describe("more as you scroll", () => {
  it("asks for the next page near the end, and says when there's no more", async () => {
    render(Shell, { view: onSearch("digicore", "songs"), modules: ["search"] });
    expect(await screen.findByText("Song 24")).toBeTruthy();
    expect(calls.some((c) => c.url.includes("source=songs&offset=20"))).toBe(true);
    expect(screen.getByRole("tab", { name: /Songs/ }).textContent).toContain("25");
    expect(screen.getByText(/That's everything YouTube Music songs has/)).toBeTruthy();
  });
});

describe("Playlists pill and playlist pages", () => {
  it("shows online playlists, marks one saved from its link, and opens a community playlist as a page", async () => {
    imports = [
      {
        id: 1,
        imported_at: "2026-12-12T00:00:00Z",
        undone_at: null,
        record: { link: `https://www.youtube.com/playlist?list=${COMMUNITY.id}`, site: "youtube", name: "x", playlist_id: 9, added_track_ids: [], songs: 0, left_out: [] },
      },
    ];
    const view = onSearch("digicore", "playlists");
    render(Shell, { view, modules: ["search", "playlists", "playlist_import"] });
    const yt = await screen.findByLabelText("Online playlists");
    expect(screen.queryByLabelText("Your playlists")).toBeNull();
    expect(await within(yt).findByRole("img", { name: "In your library" })).toBeTruthy();
    await fireEvent.click(within(yt).getByRole("button", { name: /hyperpop \+ digicore beats/ }));
    expect(view.screen).toBe("webplaylist");
    expect(await screen.findByText("Song 1")).toBeTruthy();
    // Read 2 at a time; the third comes as the list nears its end.
    expect(await screen.findByText("Song 3")).toBeTruthy();
    expect(screen.getByText(/YouTube Music playlist/)).toBeTruthy();
    expect(screen.getByText(/3 songs/)).toBeTruthy();
    // Save keeps it in the library as the site has it: no songs are added.
    await fireEvent.click(screen.getByRole("button", { name: `Save ${COMMUNITY.title} to your library` }));
    await waitFor(() => {
      const saved = calls.find((c) => c.method === "POST" && c.url.endsWith("/api/playlists/site"));
      expect(saved?.body).toMatchObject({ site: "youtube", site_id: COMMUNITY.id, title: COMMUNITY.title, track_count: 3 });
    });
    expect(calls.some((c) => c.method === "POST" && c.url.endsWith("/api/tracks"))).toBe(false);
    // Make a Murmur copy needs no review (the songs are native): it's made at
    // once, every song in order, recorded for the Import screen's undo, and opened.
    await fireEvent.click(screen.getByRole("button", { name: "Make a Murmur copy" }));
    await waitFor(() => expect(view.screen).toBe("playlist"));
    const made = calls.find((c) => c.method === "POST" && c.url.endsWith("/api/playlists"));
    expect(made?.body).toEqual({ name: COMMUNITY.title });
    const added = calls.find((c) => c.method === "POST" && c.url.endsWith("/api/playlists/50/tracks"));
    expect((added?.body as { track_ids: number[] }).track_ids).toHaveLength(3);
    expect(calls.some((c) => c.url.includes("/api/playlist_import/read"))).toBe(false);
    expect(
      calls.some((c) => c.method === "POST" && c.url.endsWith("/api/playlist_import/imports") && JSON.stringify(c.body).includes(COMMUNITY.id)),
    ).toBe(true);
  });

  it("shows songs the site grayed out quietly, and leaves them out of copies", async () => {
    const view = new View();
    view.openWebPlaylist({ site: "youtube", id: GONE_ID, name: "Half gone" });
    render(Shell, { view, modules: ["search", "playlists"] });
    expect(await screen.findByText("Gone song")).toBeTruthy();
    expect(screen.getAllByText(/Not available any more/)).toHaveLength(1);
    expect(screen.getByText(/1 more was removed from YouTube Music/)).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Make a Murmur copy" }));
    await waitFor(() => expect(view.screen).toBe("playlist"));
    const added = calls.find((c) => c.method === "POST" && c.url.endsWith("/api/playlists/50/tracks"));
    expect((added?.body as { track_ids: number[] }).track_ids).toHaveLength(2);
  });

  it("opens a pasted YouTube playlist link as its page instead of the import review", async () => {
    const view = onSearch("digicore", "playlists");
    render(Shell, { view, modules: ["search", "playlists", "playlist_import"] });
    const box = await screen.findByRole("searchbox");
    await fireEvent.input(box, { target: { value: `https://music.youtube.com/playlist?list=${COMMUNITY.id}&si=x` } });
    await fireEvent.keyDown(box, { key: "Enter" });
    await waitFor(() => expect(view.screen).toBe("webplaylist"));
    expect(view.page?.id).toBe(COMMUNITY.id);
  });

  it("has no Save or copy without the playlists module", async () => {
    const view = onSearch("digicore", "playlists");
    render(Shell, { view, modules: ["search"] });
    const yt = await screen.findByLabelText("Online playlists");
    await fireEvent.click(within(yt).getByRole("button", { name: /hyperpop/ }));
    expect(await screen.findByText("Song 1")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Make a Murmur copy" })).toBeNull();
    expect(screen.queryByRole("button", { name: /to your library/ })).toBeNull();
  });

  it("lists your own playlists under the Library pill", async () => {
    render(Shell, { view: onSearch("digicore", "library"), modules: ["search", "playlists"] });
    const own = await screen.findByLabelText("Your playlists");
    expect(within(own).getByText("Digicore gym")).toBeTruthy();
  });
});

describe("feedback round: years, one album per pair", () => {
  it("shows the album's year on YouTube Music song rows", async () => {
    render(Shell, { view: onSearch("digicore", "songs"), modules: ["search"] });
    const list = await screen.findByLabelText("YouTube Music songs results");
    // Song 3 is on album 3: 2023. Songs without an album show no year.
    await waitFor(() => expect(within(list).getAllByRole("listitem")[3].textContent).toContain("2023"));
    expect(within(list).getAllByRole("listitem")[1].textContent).not.toMatch(/20\d\d/);
  });

  it("shows an album both sites have once, with the other in its menu", async () => {
    render(Shell, { view: onSearch("digicore", "albums"), modules: ["search"] });
    const grid = await screen.findByLabelText("Online albums");
    const cards = within(grid).getAllByRole("button", { name: /Unmusique/ });
    expect(cards).toHaveLength(1);
    // The card says which site it's from.
    expect(within(cards[0]).getByRole("img", { name: "YouTube Music" })).toBeTruthy();
    await fireEvent.contextMenu(cards[0]);
    expect(await screen.findByRole("menuitem", { name: "Open the SoundCloud one" })).toBeTruthy();
  });
});

async function openAdvanced() {
  await fireEvent.click(await screen.findByRole("button", { name: "Advanced search" }));
  return screen.findByRole("form", { name: "Advanced search" });
}

describe("advanced search", () => {
  it("keeps the artist's songs from the year asked", async () => {
    render(Shell, { view: onSearch("Lucy Bedroque"), modules: ["search"] });
    const form = await openAdvanced();
    // The artist starts empty, not from the search box.
    expect((within(form).getByLabelText("Artist") as HTMLInputElement).value).toBe("");
    await fireEvent.input(within(form).getByLabelText("Artist"), { target: { value: "Lucy Bedroque" } });
    await fireEvent.input(within(form).getByLabelText("Year"), { target: { value: "2023" } });
    await fireEvent.click(within(form).getByRole("button", { name: "Search" }));
    // The dropdown closes; the songs show on the Search screen.
    expect(screen.queryByRole("form", { name: "Advanced search" })).toBeNull();
    const list = await screen.findByLabelText("Advanced search results");
    // Only song 3 is on an album from 2023; songs with no album year are counted, not kept.
    expect(within(list).getAllByRole("listitem")).toHaveLength(1);
    expect(within(list).getByText("Song 3")).toBeTruthy();
    expect(screen.getByText(/left out: the year isn't known/)).toBeTruthy();
    expect(screen.getByText("Lucy Bedroque · 2023")).toBeTruthy();
    // The pills stay where they are.
    expect(screen.getByRole("tablist", { name: "Where to search" })).toBeTruthy();
  });

  it("opens from the sliders in the search box and closes again", async () => {
    const v = onSearch("Lucy Bedroque");
    render(Shell, { view: v, modules: ["search"] });
    const button = await screen.findByRole("button", { name: "Advanced search" });
    expect(button.getAttribute("aria-expanded")).toBe("false");
    await fireEvent.click(button);
    expect(await screen.findByRole("form", { name: "Advanced search" })).toBeTruthy();
    expect(button.getAttribute("aria-expanded")).toBe("true");
    await fireEvent.click(button);
    expect(screen.queryByRole("form", { name: "Advanced search" })).toBeNull();
    await fireEvent.click(button);
    await screen.findByRole("form", { name: "Advanced search" });
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByRole("form", { name: "Advanced search" })).toBeNull();
    expect(v.source).not.toBe("specific");
  });

  it("asks only the site picked, and bounds the length", async () => {
    render(Shell, { view: onSearch("Lucy Bedroque"), modules: ["search"] });
    // The pills search every site for the bar's words; count only what advanced search asks.
    await waitFor(() => expect(calls.some((c) => c.url.includes("source=songs"))).toBe(true));
    const form = await openAdvanced();
    // Every place starts picked; YouTube Music and the library are turned off.
    await fireEvent.click(within(form).getByRole("button", { name: "YouTube Music" }));
    await fireEvent.click(within(form).getByRole("button", { name: "Library" }));
    expect(within(form).getByRole("button", { name: "SoundCloud" }).getAttribute("aria-pressed")).toBe("true");
    await fireEvent.input(within(form).getByLabelText("Artist"), { target: { value: "Lucy Bedroque" } });
    await fireEvent.input(within(form).getByLabelText("At most"), { target: { value: "1:00" } });
    const before = calls.length;
    await fireEvent.click(within(form).getByRole("button", { name: "Search" }));
    expect(await screen.findByText(/No songs by Lucy Bedroque fit all of that/)).toBeTruthy();
    const asked = calls.slice(before);
    expect(asked.some((c) => c.url.includes("source=soundcloud"))).toBe(true);
    expect(asked.some((c) => c.url.includes("source=songs"))).toBe(false);
  });
});

describe("online lyric search", () => {
  it("checks YouTube Music's songs for the words and lists only those that hold them", async () => {
    render(Shell, { view: onSearch("is this the real life", "lyrics"), modules: ["search", "lyrics"] });
    expect(await screen.findByText("From YouTube Music")).toBeTruthy();
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/api/lyrics/search/online"))).toBe(true));
    const sent = calls.find((c) => c.url.endsWith("/api/lyrics/search/online"))?.body as { q: string; songs: unknown[] };
    expect(sent.q).toBe("is this the real life");
    expect(sent.songs.length).toBe(10);
    const list = await screen.findByLabelText("Lyrics results from YouTube Music");
    expect(within(list).getByText("Song 1")).toBeTruthy();
    expect(within(list).getByText(/“is this the real life”/)).toBeTruthy();
  });
});
