// The Now Playing panel's lyrics and artist cards.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import { tick } from "svelte";
import Shell from "./Shell.svelte";
import { View } from "../lib/view.svelte";
import { currentLine, LyricsStore } from "../lib/lyrics.svelte";

const TRACK = {
  id: 7,
  source: "file",
  source_id: null,
  source_url: null,
  title: "A song",
  artist: "Someone",
  file_path: "C:/music/a.flac",
  format: "flac",
  added_at: "2026-12-01T00:00:00Z",
  duration: 200,
};

const ITEM = { uid: 1, kind: "track", track_id: 7, title: "A song", artist: "Someone", duration: 200, cover_url: null };
const PLAYER_STATE = {
  current: ITEM,
  index: 0,
  position: 12,
  duration: 200,
  playing: false,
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
  queue: [ITEM],
};

const SYNCED = {
  state: "found",
  lyrics: {
    synced: [
      { time: 5, text: "first line" },
      { time: 10, text: "second line" },
      { time: 15, text: "third line" },
    ],
    plain: "first line\nsecond line\nthird line",
    instrumental: false,
    source: "lrclib",
    note: null,
  },
  want_search: false,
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

let lyricsAnswer: unknown = SYNCED;
let calls: { url: string; method: string; body: unknown }[] = [];
const extra: Record<string, unknown> = {};

beforeEach(() => {
  localStorage.clear();
  lyricsAnswer = SYNCED;
  calls = [];
  for (const k of Object.keys(extra)) delete extra[k];
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  Element.prototype.scrollTo = function () {};
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const u = String(input);
      calls.push({ url: u, method: init?.method ?? "GET", body: init?.body ? JSON.parse(String(init.body)) : undefined });
      for (const [k, v] of Object.entries(extra)) if (u.includes(k)) return new Response(JSON.stringify(v), { status: 200 });
      const body = u.includes("/api/playback/state")
        ? PLAYER_STATE
        : u.includes("/api/playback/waveform")
          ? { status: "computing" }
          : u.includes("/api/lyrics/song")
            ? lyricsAnswer
            : u.includes("/api/playback/")
              ? {}
              : { tracks: [TRACK], total: 1 };
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("lyrics in now playing", () => {
  it("fills in word-timed lyrics word by word", async () => {
    // Word by word is off by default; this listener has it on.
    extra["/api/lyrics/settings"] = { settings: { background: false, karaoke: true }, library: { total: 0, looked: 0, found: 0 } };
    lyricsAnswer = {
      ...SYNCED,
      lyrics: {
        ...SYNCED.lyrics,
        source: "netease",
        synced: [
          { time: 5, text: "first line" },
          {
            time: 10,
            text: "second line now",
            words: [
              { time: 10, end: 11, text: "second " },
              { time: 11, end: 12.5, text: "line " },
              { time: 12.5, end: 13, text: "now" },
            ],
          },
          { time: 15, text: "third line" },
        ],
      },
    };
    render(Shell, { view: new View(), modules: ["playback", "lyrics"] });
    const now = await screen.findByRole("button", { name: "second line now" });
    const words = now.querySelectorAll<HTMLElement>(".word");
    expect(words.length).toBe(3);
    expect(words[0].classList.contains("lit")).toBe(true);
    expect(words[1].classList.contains("lit")).toBe(true);
    expect(words[2].classList.contains("lit")).toBe(false);
    expect(screen.getByText("Source: NetEase Cloud Music")).toBeTruthy();
  });

  it("switches to another site's version from the source menu", async () => {
    lyricsAnswer = {
      ...SYNCED,
      sources: [
        { source: "lrclib", kind: "line", note: null, current: true },
        { source: "netease", kind: "word", note: null, current: false },
      ],
    };
    extra["/api/lyrics/song/source"] = {
      ...SYNCED,
      lyrics: { ...SYNCED.lyrics, source: "netease" },
      sources: [
        { source: "netease", kind: "word", note: null, current: true },
        { source: "lrclib", kind: "line", note: null, current: false },
      ],
    };
    render(Shell, { view: new View(), modules: ["playback", "lyrics"] });
    await fireEvent.click(await screen.findByRole("button", { name: /Source: LRCLIB/ }));
    await fireEvent.click(await screen.findByRole("menuitemradio", { name: /NetEase Cloud Music, word by word/ }).catch(() => screen.findByText("NetEase Cloud Music, word by word")));
    await waitFor(() =>
      expect(calls.find((c) => c.url.includes("/api/lyrics/song/source"))?.body).toEqual({ source: "netease", track_id: 7 }),
    );
    expect(await screen.findByRole("button", { name: /Source: NetEase Cloud Music/ })).toBeTruthy();
  });

  it("offers close NetEase matches and uses one only when picked", async () => {
    lyricsAnswer = {
      state: "none",
      lyrics: null,
      want_search: false,
      possible: [{ source: "netease", id: 20, title: "A song", artist: "Someone", album: "Tape", duration: 230 }],
    };
    extra["/api/lyrics/song/possible"] = {
      ...SYNCED,
      lyrics: { ...SYNCED.lyrics, source: "netease", note: "Picked by you" },
    };
    render(Shell, { view: new View(), modules: ["playback", "lyrics"] });
    await screen.findByText(/might be this one/);
    expect(document.querySelector(".possible .meta")?.textContent).toBe("Someone · Tape · 3:50");
    await fireEvent.click(screen.getByRole("button", { name: "Use these lyrics" }));
    await screen.findByRole("button", { name: "second line" });
    expect(calls.find((c) => c.url.includes("/api/lyrics/song/possible"))?.body).toEqual({ id: 20, track_id: 7 });
    expect(screen.getByText("Source: NetEase Cloud Music · Picked by you")).toBeTruthy();
  });

  it("lights up the line being sung and jumps to a line when clicked", async () => {
    render(Shell, { view: new View(), modules: ["playback", "lyrics"] });
    const now = await screen.findByRole("button", { name: "second line" });
    expect(now.getAttribute("aria-current")).toBe("true");
    expect(screen.getByRole("button", { name: "first line" }).classList.contains("sung")).toBe(true);
    expect(screen.getByRole("button", { name: "third line" }).getAttribute("aria-current")).toBeNull();
    expect(screen.getByText("Source: LRCLIB")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "third line" }));
    await waitFor(() => {
      const seek = calls.find((c) => c.url.includes("/api/playback/seek"));
      expect(seek?.body).toEqual({ position: 15 });
    });
    expect(calls.some((c) => c.url.includes("/api/lyrics/song?track_id=7"))).toBe(true);
  });

  it("shows plain lyrics as text when nothing is synced", async () => {
    lyricsAnswer = { state: "found", lyrics: { synced: null, plain: "just words\nmore words", instrumental: false, source: "youtube_music", note: "Source: Musixmatch" }, want_search: false };
    render(Shell, { view: new View(), modules: ["playback", "lyrics"] });
    expect(await screen.findByText(/just words/)).toBeTruthy();
    expect(screen.getByText("Source: Musixmatch")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "just words" })).toBeNull();
  });

  it("asks again for lyrics that aren't synced, showing what's kept meanwhile", async () => {
    lyricsAnswer = { state: "found", lyrics: { synced: null, plain: "just words", instrumental: false, source: "lrclib", note: null }, want_search: false, recheck: true };
    extra["again=1"] = SYNCED;
    render(Shell, { view: new View(), modules: ["playback", "lyrics"] });
    expect(await screen.findByRole("button", { name: "second line" })).toBeTruthy();
  });

  it("looks again from the source line, and keeps the lyrics when nothing is new", async () => {
    render(Shell, { view: new View(), modules: ["playback", "lyrics"] });
    await fireEvent.click(await screen.findByRole("button", { name: /Source: LRCLIB/ }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Look again" }));
    expect(await screen.findByText("Nothing new on the lyrics sites.")).toBeTruthy();
    expect(calls.some((c) => c.url.includes("refresh=1"))).toBe(true);
    expect(screen.getByRole("button", { name: "second line" })).toBeTruthy();
  });

  it("says what Look again found when the user's own lyrics stay", async () => {
    lyricsAnswer = {
      ...SYNCED,
      lyrics: { ...SYNCED.lyrics, source: "yours", note: null },
      sources: [
        { source: "yours", kind: "line", note: null, current: true },
        { source: "lrclib", kind: "line", note: null, current: false },
      ],
    };
    render(Shell, { view: new View(), modules: ["playback", "lyrics"] });
    await fireEvent.click(await screen.findByRole("button", { name: /Added by you/ }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Look again" }));
    expect(await screen.findByText(/Also found: LRCLIB \(synced\)\. Yours still shows\./)).toBeTruthy();
  });

  it("shares the user's timed lyrics only when Share is pressed", async () => {
    lyricsAnswer = { ...SYNCED, lyrics: { ...SYNCED.lyrics, source: "yours", note: null } };
    extra["/api/lyrics/song/share"] = { blocked: null, title: "A song", artist: "Someone", album: "A song", duration: 100, synced: true, auto: false, replaces: false };
    render(Shell, { view: new View(), modules: ["playback", "lyrics"] });
    await fireEvent.click(await screen.findByRole("button", { name: "Share to LRCLIB" }));
    expect(await screen.findByText(/you probably can't take it back/)).toBeTruthy();
    const sent = () => calls.filter((c) => c.method === "POST" && c.url.includes("/api/lyrics/song/share"));
    expect(sent()).toHaveLength(0);
    await fireEvent.input(screen.getByLabelText("Album"), { target: { value: "An album" } });
    await fireEvent.click(screen.getByRole("button", { name: "Share" }));
    expect(await screen.findByText(/^Shared\./)).toBeTruthy();
    expect(sent()[0]!.body).toEqual({ as: { title: "A song", artist: "Someone", album: "An album" }, track_id: 7 });
  });

  it("starts finding new lyrics for a playlist or selection, with Undo", async () => {
    const lyrics = new LyricsStore(false);
    const push = vi.fn();
    lyrics.undo = { push } as never;
    extra["/api/lyrics/find"] = { total: 2, waiting: 0, synced: 2, plain: 0, same: 0, kept: 0, failed: 0, offline: false, undo: true };
    await lyrics.findNew([7, 8]);
    expect(calls.find((c) => c.method === "POST")?.body).toEqual({ track_ids: [7, 8] });
    expect(lyrics.finding?.synced).toBe(2);
    await push.mock.calls[0]![1]();
    expect(calls.some((c) => c.method === "POST" && c.url.includes("/api/lyrics/find/undo"))).toBe(true);
  });

  it("says so when there are none, rather than showing a guess", async () => {
    lyricsAnswer = { state: "none", lyrics: null, want_search: false };
    render(Shell, { view: new View(), modules: ["playback", "lyrics"] });
    expect(await screen.findByText("No lyrics found for this song.")).toBeTruthy();
    // Genius can't be read automatically; its search opens in the browser.
    const open = vi.fn();
    vi.stubGlobal("open", open);
    await fireEvent.click(screen.getByRole("button", { name: "Search on Genius" }));
    expect(open).toHaveBeenCalledWith("https://genius.com/search?q=Someone%20A%20song", "_blank", "noopener");
    await fireEvent.click(screen.getByRole("button", { name: "Look again" }));
    await waitFor(() => expect(calls.some((c) => c.url.includes("refresh=1"))).toBe(true));
  });

  it("opens Look up lyrics from the panel, with lyrics or without", async () => {
    extra["/api/lyrics/song/lookup"] = { results: [], failed: [] };
    render(Shell, { view: new View(), modules: ["playback", "lyrics"] });
    await fireEvent.click(await screen.findByRole("button", { name: /Source: LRCLIB/ }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Look up lyrics…" }));
    expect(await screen.findByRole("dialog", { name: "Look up lyrics" })).toBeTruthy();
    cleanup();

    lyricsAnswer = { state: "none", lyrics: null, want_search: false };
    render(Shell, { view: new View(), modules: ["playback", "lyrics"] });
    await fireEvent.click(await screen.findByRole("button", { name: "Look up lyrics…" }));
    expect(await screen.findByRole("dialog", { name: "Look up lyrics" })).toBeTruthy();
  });

  it("searches YouTube Music for a song with no video and lets the backend check it", async () => {
    lyricsAnswer = { state: "none", lyrics: null, want_search: true };
    extra["/api/search?"] = {
      query: "Someone A song",
      source: "songs",
      results: [{ url: "https://music.youtube.com/watch?v=aaaaaaaaaaa", title: "A song", artist: "Someone", duration: 200, source_id: "aaaaaaaaaaa" }],
    };
    extra["/api/lyrics/song/candidates"] = SYNCED;
    render(Shell, { view: new View(), modules: ["playback", "lyrics", "search"] });
    expect(await screen.findByRole("button", { name: "second line" })).toBeTruthy();
    const posted = calls.find((c) => c.url.includes("/api/lyrics/song/candidates"));
    expect(posted?.body).toMatchObject({ track_id: 7, results: [{ title: "A song", artist: "Someone", duration: 200 }] });
  });

  it("doesn't search without the search module", async () => {
    lyricsAnswer = { state: "none", lyrics: null, want_search: true };
    render(Shell, { view: new View(), modules: ["playback", "lyrics"] });
    expect(await screen.findByText("No lyrics found for this song.")).toBeTruthy();
    expect(calls.some((c) => c.url.includes("/api/search?"))).toBe(false);
  });

  it("leaves no trace of lyrics when the module is off", async () => {
    const { container } = render(Shell, { view: new View(), modules: ["playback"] });
    await screen.findAllByText("A song");
    expect(container.querySelector('[aria-label="Lyrics"]')).toBeNull();
    expect(calls.some((c) => c.url.includes("/api/lyrics"))).toBe(false);
  });

  it("shows an artist card only when there's something to show", async () => {
    lyricsAnswer = { state: "none", lyrics: null, want_search: false };
    extra["/api/artists/credits"] = { credits: { "7": ["Someone"] } };
    extra["/api/artists/identity"] = {
      name: "Someone", state: "found", mbid: null, disambiguation: null,
      sources: { local: "Someone", youtube: null, soundcloud: null },
      local_names: [], formerly: [], credited_as: [], aka: [],
      genres: ["digicore", "rage"], links: [{ label: "Bandcamp", url: "https://someone.bandcamp.com/", own: null }],
    };
    render(Shell, { view: new View(), modules: ["playback", "lyrics", "artists"] });
    const card = await screen.findByRole("region", { name: "About Someone" });
    expect(card.textContent).toContain("digicore");
    expect(card.textContent).toContain("Bandcamp");
  });

  it("has no artist card when nothing is known", async () => {
    lyricsAnswer = { state: "none", lyrics: null, want_search: false };
    extra["/api/artists/credits"] = { credits: { "7": ["Someone"] } };
    extra["/api/artists/identity"] = {
      name: "Someone", state: "none", mbid: null, disambiguation: null,
      sources: { local: "Someone", youtube: null, soundcloud: null },
      local_names: [], formerly: [], credited_as: [], aka: [], genres: [], links: [],
    };
    render(Shell, { view: new View(), modules: ["playback", "lyrics", "artists"] });
    await screen.findByText("No lyrics found for this song.");
    await waitFor(() => expect(calls.some((c) => c.url.includes("/api/artists/identity"))).toBe(true));
    expect(screen.queryByText("About the artist")).toBeNull();
  });
});

describe("the artist card", () => {
  const known = (more: object) => ({
    name: "Someone", state: "found", mbid: null, disambiguation: null,
    sources: { local: "Someone", youtube: null, soundcloud: null },
    local_names: [], formerly: [], credited_as: [], aka: [], genres: [], links: [], ...more,
  });
  const PAGE = { site: "youtube", id: "UCaaaaaaaaaaaaaaaaaaaaaa", name: "Someone", image: null, banner: null, audience: "9 monthly listeners", description: "Writes songs.", popular: [], videos: [], link: "" };
  const stream = (more: object) => ({ ...PLAYER_STATE, current: { uid: 1, kind: "stream", url: "https://music.youtube.com/watch?v=aaaaaaaaaaa", title: "A song", artist: "Someone", duration: 200, cover_url: null, ...more } });
  const about = () => screen.findByRole("region", { name: "About Someone" });

  it("shows from the saved account while the sites are still being asked", async () => {
    extra["/api/artists/credits"] = { credits: { "7": ["Someone"] } };
    extra["quick=1"] = known({ partial: true, sources: { local: "Someone", youtube: PAGE.id, soundcloud: null } });
    extra["/api/search/artist?"] = PAGE;
    const real = fetch;
    vi.stubGlobal("fetch", (u: string, i?: RequestInit) =>
      String(u).includes("/api/artists/identity") && !String(u).includes("quick=1") ? new Promise(() => {}) : real(u, i));
    render(Shell, { view: new View(), modules: ["playback", "artists", "search"] });
    expect((await about()).textContent).toContain("Writes songs.");
  });

  it("looks for a missing SoundCloud account without the artist's page being opened", async () => {
    extra["/api/artists/credits"] = { credits: { "7": ["Someone"] } };
    extra["/api/artists/identity"] = known({ sources: { local: "Someone", youtube: PAGE.id, soundcloud: null }, links: [{ label: "Bandcamp", url: "https://someone.bandcamp.com/", own: null }] });
    extra["/api/artists/local"] = { name: "Someone", tracks: [{ id: 7, title: "A song" }], albums: [], appears_on: [] };
    extra["/api/search/artists"] = { site: "soundcloud", query: "", results: [] };
    // The picture never comes: the look doesn't wait for it.
    const real = fetch;
    vi.stubGlobal("fetch", (u: string, i?: RequestInit) => (String(u).includes("/api/search/artist?") ? new Promise(() => {}) : real(u, i)));
    render(Shell, { view: new View(), modules: ["playback", "artists", "search"] });
    expect((await about()).textContent).toContain("Bandcamp");
    await waitFor(() => expect(calls.some((c) => c.url.includes("/api/search/artists?site=soundcloud"))).toBe(true));
    expect(calls.some((c) => c.url.includes("/api/search/artists?site=youtube"))).toBe(false);
  });

  it("asks again when the artist's page didn't load the first time", async () => {
    extra["/api/playback/state"] = stream({ pages: { artist: { site: "youtube", id: "UCbbbbbbbbbbbbbbbbbbbbbb" }, release: null, artists: [] } });
    extra["/api/search/artist?"] = PAGE;
    const real = fetch;
    let asked = 0;
    vi.stubGlobal("fetch", async (u: string, i?: RequestInit) =>
      String(u).includes("/api/search/artist?") && ++asked === 1 ? new Response(JSON.stringify({ error: "no" }), { status: 502 }) : real(u, i));
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      render(Shell, { view: new View(), modules: ["playback", "search"] });
      await waitFor(() => expect(asked).toBe(1));
      expect(screen.queryByRole("region", { name: "About Someone" })).toBeNull();
      await vi.advanceTimersByTimeAsync(5000);
      expect((await about()).textContent).toContain("Writes songs.");
    } finally {
      vi.useRealTimers();
    }
  });

  it("finds the artist of a stream that came with only names, when their page has the song", async () => {
    extra["/api/playback/state"] = stream({ pages: null });
    extra["/api/search/artists?"] = { results: [{ site: "youtube", id: PAGE.id, name: "Someone", image: null }] };
    extra["/api/search/artist?"] = { ...PAGE, popular: [{ title: "A song" }] };
    render(Shell, { view: new View(), modules: ["playback", "search"] });
    await about();
    cleanup();
    // A namesake without the song isn't taken for them.
    extra["/api/search/artist?"] = { ...PAGE, popular: [{ title: "Another one" }] };
    extra["/api/search/artist/releases?"] = { releases: [] };
    calls = [];
    render(Shell, { view: new View(), modules: ["playback", "search"] });
    await waitFor(() => expect(calls.some((c) => c.url.includes("/api/search/artist/releases?"))).toBe(true));
    await new Promise((r) => setTimeout(r, 50));
    expect(screen.queryByText("About the artist")).toBeNull();
  });

  it("uses the uploader's page only when it goes by one of the song's artists", async () => {
    const pages = { artist: { site: "soundcloud", id: "someone-music" }, release: null, artists: [] };
    extra["/api/playback/state"] = stream({ url: "https://soundcloud.com/someone-music/a-song", artist: "Someone & Other", pages });
    extra["/api/search/artist?"] = { ...PAGE, site: "soundcloud", id: "someone-music" };
    render(Shell, { view: new View(), modules: ["playback", "search"] });
    await about();
    cleanup();
    extra["/api/playback/state"] = stream({ url: "https://soundcloud.com/a-label/a-song", artist: "Someone & Other", pages: { ...pages, artist: { site: "soundcloud", id: "a-label" } } });
    extra["/api/search/artist?"] = { ...PAGE, site: "soundcloud", id: "a-label", name: "A Label" };
    calls = [];
    render(Shell, { view: new View(), modules: ["playback", "search"] });
    await waitFor(() => expect(calls.some((c) => c.url.includes("/api/search/artist?"))).toBe(true));
    await new Promise((r) => setTimeout(r, 50));
    expect(screen.queryByText("About the artist")).toBeNull();
  });
});

describe("folding the lyrics", () => {
  it("folds them to their title, asks for nothing while folded, and remembers it", async () => {
    render(Shell, { view: new View(), modules: ["playback", "lyrics"] });
    await screen.findByRole("button", { name: "second line" });
    await fireEvent.click(screen.getByRole("button", { name: "Lyrics" }));
    expect(screen.queryByRole("button", { name: "second line" })).toBeNull();
    cleanup();
    calls = [];
    render(Shell, { view: new View(), modules: ["playback", "lyrics"] });
    const head = await screen.findByRole("button", { name: "Lyrics" });
    expect(head.getAttribute("aria-expanded")).toBe("false");
    expect(calls.some((c) => c.url.includes("/api/lyrics/song"))).toBe(false);
    await fireEvent.click(head);
    await screen.findByRole("button", { name: "second line" });
  });
});

describe("comments on the waveform from the comments card", () => {
  it("is the same choice as in Settings, and is there only with the waveform", async () => {
    extra["/api/playback/state"] = { ...PLAYER_STATE, current: { uid: 1, kind: "stream", url: "https://soundcloud.com/someone/a-song", title: "A song", artist: "Someone", duration: 200, cover_url: null } };
    extra["/api/search/artist?"] = { site: "soundcloud", id: "someone", name: "Someone", image: null, audience: null, description: null, popular: [] };
    extra["/api/search/song/comments"] = { comments: [{ id: "1", text: "nice", at: 3, created: null, author: "fan", author_page: null, avatar: null }], total: 1, next: null };
    const view = new View();
    render(Shell, { view, modules: ["playback", "search"] });
    await fireEvent.click(await screen.findByRole("button", { name: "Show on waveform" }));
    expect(view.waveComments).toBe(true);
    expect(await screen.findByRole("button", { name: "Hide from waveform" })).toBeTruthy();
    // Turned off in Settings, it's off here too.
    view.setWaveComments(false);
    await screen.findByRole("button", { name: "Show on waveform" });
    view.setWideWaveform(false);
    await waitFor(() => expect(screen.queryByRole("button", { name: "Show on waveform" })).toBeNull());
  });
});

describe("the queue in the side panel", () => {
  it("closes with its X, and goes back to Now playing with the arrow", async () => {
    const view = new View();
    render(Shell, { view, modules: ["playback"] });
    const bar = await screen.findByRole("contentinfo", { name: "Player" });
    await fireEvent.click(within(bar).getByRole("button", { name: "Queue" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Back to Now playing" }));
    expect(screen.getByRole("complementary", { name: "Now playing" })).toBeTruthy();
    await fireEvent.click(within(bar).getByRole("button", { name: "Queue" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Close queue" }));
    expect(screen.queryByRole("complementary", { name: "Queue" })).toBeNull();
    expect(screen.queryByRole("complementary", { name: "Now playing" })).toBeNull();
  });
});

describe("full screen and dragging the playing song", () => {
  it("opens a full-screen view with the song and its lyrics, and Esc goes back", async () => {
    const view = new View();
    render(Shell, { view, modules: ["playback", "lyrics"] });
    await screen.findByRole("button", { name: "second line" });
    // Full screen has two buttons: the panel's, and one always at the same place in the player bar.
    const panel = screen.getByRole("complementary", { name: "Now playing" });
    const bar = screen.getByRole("contentinfo", { name: "Player" });
    await fireEvent.click(within(panel).getByRole("button", { name: "Full screen" }));
    expect(view.fullScreen).toBe(true);
    view.setFullScreen(false);
    await tick();
    const button = within(bar).getByRole("button", { name: "Full screen" });
    await fireEvent.dblClick(screen.getByRole("complementary", { name: "Now playing" }).querySelector(".art")!);
    const full = await screen.findByRole("region", { name: "Full screen" });
    expect(full.textContent).toContain("A song");
    expect(await screen.findByRole("button", { name: "second line" })).toBeTruthy();
    // The library panel and top bar give way to it; the player bar stays.
    expect(screen.queryByRole("search")).toBeNull();
    expect(screen.getByRole("contentinfo", { name: "Player" })).toBeTruthy();
    await fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("region", { name: "Full screen" })).toBeNull());
    expect(view.fullScreen).toBe(false);
    view.setNowPlaying(false);
    await tick();
    // The same button, never taken out and put back.
    expect(within(bar).getByRole("button", { name: "Full screen" })).toBe(button);
    await fireEvent.click(button);
    await screen.findByRole("region", { name: "Full screen" });
    // There in full screen too, where it goes back.
    expect(bar.contains(button)).toBe(true);
    expect(button.getAttribute("aria-pressed")).toBe("true");
    await fireEvent.click(button);
    await waitFor(() => expect(screen.queryByRole("region", { name: "Full screen" })).toBeNull());
  });

  it("shows the full view inside the middle panel, and goes on to full screen", async () => {
    const view = new View();
    render(Shell, { view, modules: ["playback", "lyrics", "downloads"] });
    await screen.findByRole("button", { name: "second line" });
    const panel = screen.getByRole("complementary", { name: "Now playing" });
    await fireEvent.click(within(panel).getByRole("button", { name: "Mini full view" }));
    const mini = await screen.findByRole("region", { name: "Mini full view" });
    expect(mini.textContent).toContain("A song");
    // Now Playing stays beside it, leaving the lyrics to it; the library and player bar stay.
    expect(screen.getByRole("complementary", { name: "Now playing" })).toBe(panel);
    expect(screen.getAllByRole("button", { name: "second line" })).toHaveLength(1);
    expect(document.querySelector(".left")).toBeTruthy();
    const bar = screen.getByRole("contentinfo", { name: "Player" });
    // With React to music off there are no effects to offer here.
    expect(within(mini).queryByRole("button", { name: "Effects" })).toBeNull();
    // On to full screen, and Esc comes back to the mini view.
    await fireEvent.click(within(bar).getByRole("button", { name: "Full screen" }));
    await screen.findByRole("region", { name: "Full screen" });
    await fireEvent.keyDown(window, { key: "Escape" });
    await screen.findByRole("region", { name: "Mini full view" });
    expect(view.fullScreen).toBe(false);
    // Esc again closes it, and the panel is back.
    await fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("region", { name: "Mini full view" })).toBeNull());
    expect(screen.getByRole("complementary", { name: "Now playing" })).toBeTruthy();
    // Going anywhere leaves it, even to the screen already under it.
    view.setMiniFull(true);
    view.go(view.screen!);
    expect(view.miniFull).toBe(false);
    view.setMiniFull(true);
    // The panel's button closes it too, and closing the panel leaves it open.
    await fireEvent.click(within(bar).getByRole("button", { name: "Now playing panel" }));
    expect(view.miniFull).toBe(true);
    await fireEvent.click(within(bar).getByRole("button", { name: "Now playing panel" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Mini full view" }));
    expect(view.miniFull).toBe(false);
  });

  it("keeps the mini view open when the library is expanded", async () => {
    const view = new View();
    render(Shell, { view, modules: ["playback", "lyrics", "artists"] });
    await screen.findByRole("button", { name: "second line" });
    await fireEvent.click(screen.getByRole("button", { name: "Mini full view" }));
    await screen.findByRole("region", { name: "Mini full view" });
    await fireEvent.click(screen.getByRole("button", { name: "Expand library" }));
    await screen.findByRole("button", { name: "Shrink library" });
    expect(screen.getByRole("region", { name: "Mini full view" })).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Shrink library" }));
    await screen.findByRole("button", { name: "Expand library" });
    expect(screen.getByRole("region", { name: "Mini full view" })).toBeTruthy();
  });

  it("shows the queue in full screen from the player bar's button", async () => {
    const view = new View();
    view.setFullScreen(true);
    render(Shell, { view, modules: ["playback", "lyrics"] });
    await screen.findByRole("button", { name: "second line" });
    const bar = screen.getByRole("contentinfo", { name: "Player" });
    await fireEvent.click(within(bar).getByRole("button", { name: "Queue" }));
    const queue = await screen.findByRole("complementary", { name: "Queue" });
    // A small panel over the view: the lyrics stay, and only what's coming is listed.
    expect(screen.getByRole("button", { name: "second line" })).toBeTruthy();
    expect(within(queue).queryByText("Now playing")).toBeNull();
    // Escape closes it before it leaves full screen; so does a click elsewhere.
    await fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("complementary", { name: "Queue" })).toBeNull());
    expect(view.fullScreen).toBe(true);
    await fireEvent.click(within(bar).getByRole("button", { name: "Queue" }));
    await fireEvent.pointerDown(screen.getByRole("region", { name: "Full screen" }));
    await waitFor(() => expect(screen.queryByRole("complementary", { name: "Queue" })).toBeNull());
  });

  it("fades the controls when left alone in full screen", async () => {
    extra["/api/playback/state"] = { ...PLAYER_STATE, playing: true };
    const view = new View();
    view.setFullScreen(true);
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      render(Shell, { view, modules: ["playback"] });
      const full = await screen.findByRole("region", { name: "Full screen" });
      await waitFor(() => expect(within(full).getByRole("heading", { name: "A song" })).toBeTruthy());
      const shell = full.closest(".shell")!;
      await vi.advanceTimersByTimeAsync(3500);
      expect(shell.classList.contains("idle")).toBe(true);
      await fireEvent.keyDown(window, { key: "Shift" });
      expect(shell.classList.contains("idle")).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });

  it("can keep the controls, with or without React to music", async () => {
    const view = new View();
    view.setFullScreen(true);
    render(Shell, { view, modules: ["playback"] });
    await fireEvent.click(await screen.findByRole("button", { name: "Effects" }));
    const panel = within(await screen.findByRole("dialog", { name: "Effects" }));
    expect(panel.queryByRole("checkbox", { name: "React to music" })).toBeNull();
    const fade = panel.getByRole("checkbox", { name: "Fade controls when idle" }) as HTMLInputElement;
    expect(fade.checked).toBe(true);
    await fireEvent.click(fade);
    expect(view.idleFade).toBe(false);
    expect(new View().idleFade).toBe(false);
  });

  it("puts the cover in the middle when the song has no lyrics", async () => {
    lyricsAnswer = { state: "none", lyrics: null, want_search: false };
    const view = new View();
    view.setFullScreen(true);
    render(Shell, { view, modules: ["playback", "lyrics"] });
    const full = await screen.findByRole("region", { name: "Full screen" });
    // In the middle from the start, not moved there once the lookup ends.
    await waitFor(() => expect(full.querySelector(".stage")).not.toBeNull());
    expect(full.querySelector(".stage.with-side")).toBeNull();
    await screen.findByText("No lyrics found for this song.");
    expect(full.querySelector(".stage:not(.with-side) .lyrics[hidden]")).not.toBeNull();
  });

  it("opens with lyrics already in hand beside the cover at once", async () => {
    const view = new View();
    render(Shell, { view, modules: ["playback", "lyrics"] });
    await screen.findByRole("button", { name: "second line" });
    const stages: string[] = [];
    const seen = new MutationObserver(() => {
      const stage = document.querySelector("section.full .stage");
      if (stage) stages.push(stage.className);
    });
    seen.observe(document.body, { subtree: true, childList: true, attributes: true });
    view.setFullScreen(true);
    await screen.findByRole("region", { name: "Full screen" });
    await waitFor(() => expect(stages.length).toBeGreaterThan(0));
    seen.disconnect();
    expect(stages.every((c) => c.includes("with-side"))).toBe(true);
  });

  it("has the effects menu at hand in full screen", async () => {
    extra["/api/react"] = {
      enabled: true, strength: "subtle", rumble: false, offset_ms: 0, move_cover: true, glow: true,
      edge: false, backdrop: false, lyrics: true, volume: true, punch: true, punch_all: false,
    };
    const view = new View();
    view.setFullScreen(true);
    render(Shell, { view, modules: ["playback", "react"] });
    const button = await screen.findByRole("button", { name: "Effects" });
    await fireEvent.click(button);
    const panel = await screen.findByRole("dialog", { name: "Effects" });
    const inPanel = within(panel);
    // No lyrics module, so no switch for the lyrics effect.
    expect(inPanel.queryByRole("checkbox", { name: "Lyrics" })).toBeNull();
    // At Subtle, shake and blur is there but can't be used.
    const shake = inPanel.getByRole("checkbox", { name: "Shake and blur" });
    expect(shake.matches(":disabled")).toBe(true);
    await fireEvent.click(inPanel.getByRole("checkbox", { name: "Edge light" }));
    await waitFor(() => expect(calls.find((c) => c.method === "PUT")?.body).toEqual({ edge: true }));
    expect(inPanel.getByRole("radio", { name: "Subtle" }).getAttribute("aria-checked")).toBe("true");
    // Esc closes the panel first, then full screen.
    await fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Effects" })).toBeNull());
    expect(view.fullScreen).toBe(true);
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(view.fullScreen).toBe(false);
  });

  it("drags the playing song by its title from the player bar and the panel", async () => {
    extra["/api/playlists"] = { playlists: [], folders: [] };
    render(Shell, { view: new View(), modules: ["playback", "playlists"] });
    await waitFor(() => expect(document.querySelectorAll('.title[draggable="true"]').length).toBe(2));
    const titles = document.querySelectorAll<HTMLElement>('.title[draggable="true"]');
    expect(titles.length).toBe(2);
    for (const t of titles) {
      const data: Record<string, string> = {};
      const dataTransfer = { setData: (k: string, v: string) => (data[k] = v), setDragImage() {}, types: [], effectAllowed: "" };
      await fireEvent.dragStart(t, { dataTransfer });
      expect(data["application/x-murmur-songs"]).toBe("1");
      expect(data["text/plain"]).toBe("A song");
      await fireEvent.dragEnd(t);
    }
  });

  it("can't drag without the playlists module", async () => {
    render(Shell, { view: new View(), modules: ["playback"] });
    await screen.findAllByText("A song");
    expect(document.querySelectorAll('[draggable="true"]').length).toBe(0);
  });
});

describe("currentLine", () => {
  const lines = [
    { time: 1, text: "a" },
    { time: 2, text: "b" },
    { time: 4, text: "c" },
  ];
  it("finds the last line that has started", () => {
    expect(currentLine(lines, 0.5)).toBe(-1);
    expect(currentLine(lines, 1)).toBe(0);
    expect(currentLine(lines, 3.9)).toBe(1);
    expect(currentLine(lines, 100)).toBe(2);
  });

  it("never picks a line without a time of its own", () => {
    const some = [
      { time: 0, text: "a", untimed: true },
      { time: 2, text: "b" },
      { time: 2, text: "c", untimed: true },
    ];
    expect(currentLine(some, 1)).toBe(-1);
    expect(currentLine(some, 3)).toBe(1);
  });
});
