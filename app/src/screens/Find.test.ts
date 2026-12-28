// searching and sorting inside lists, the status icons, the
// nudge to keep copies, and the download card.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import Shell from "../components/Shell.svelte";
import { View } from "../lib/view.svelte";
import type { Job, Track } from "../lib/types";

class FakeEventSource {
  static all: FakeEventSource[] = [];
  static CLOSED = 2;
  readyState = 1;
  listeners: Record<string, (e: MessageEvent) => void> = {};
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  constructor(public url: string) {
    FakeEventSource.all.push(this);
  }
  addEventListener(name: string, fn: (e: MessageEvent) => void) {
    this.listeners[name] = fn;
  }
  close() {}
}

function emit(job: Partial<Job> & { url: string }) {
  const es = FakeEventSource.all.find((e) => e.url.includes("/api/downloads/events"));
  const full = {
    id: 1,
    status: "queued",
    stage: null,
    progress: null,
    title: null,
    error: null,
    updated_at: new Date().toISOString(),
    ...job,
  };
  es?.listeners.job?.(new MessageEvent("job", { data: JSON.stringify(full) }));
}

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

function track(id: number, over: Partial<Track>): Track {
  return {
    id,
    source: "youtube",
    source_id: `v${id}`,
    source_url: `https://music.youtube.com/watch?v=v${id}`,
    title: `Song ${id}`,
    artist: null,
    file_path: null,
    format: null,
    added_at: "2026-12-01T00:00:00Z",
    album: null,
    duration: 200,
    cover_url: null,
    ...over,
  };
}

const TRACKS = [
  track(1, { title: "Don't Stop", artist: "Zed", album: "B Side", duration: 120 }),
  track(2, { title: "Another One", artist: "AC/DC", album: "A Side", duration: 300, file_path: "x.flac", format: "flac" }),
  track(3, { title: "Beyoncé Song", artist: "Mila", album: null, duration: 240, source: "soundcloud", source_url: "https://soundcloud.com/mila/song" }),
];

const LIST = {
  id: 3,
  name: "Gym",
  description: null,
  folder_id: null,
  track_count: 3,
  downloaded_count: 1,
  duration: 660,
  covers: [],
  created_at: "",
  updated_at: "",
};

let calls: { method: string; url: string; body: unknown }[] = [];
let pictureVersion: number | null = null;

beforeEach(() => {
  localStorage.clear();
  calls = [];
  pictureVersion = null;
  FakeEventSource.all = [];
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, url, body });
      let answer: unknown = { tracks: TRACKS, total: TRACKS.length };
      if (url.includes("/api/downloads/settings")) answer = { on_add: "ask" };
      else if (url.includes("/api/downloads/jobs")) answer = { jobs: [] };
      else if (url.endsWith("/api/downloads") && method === "POST") {
        answer = { result: "queued", job: { id: 9, url: body.url, status: "queued", title: null } };
      } else if (url.endsWith("/api/playlists")) answer = { playlists: [{ ...LIST, picture: pictureVersion }], folders: [] };
      else if (url.endsWith("/api/playlists/3")) {
        answer = {
          ...LIST,
          picture: pictureVersion,
          entries: TRACKS.map((t, i) => ({ entry_id: 10 + i, added_at: `2026-12-0${i + 1}T00:00:00Z`, track: t })),
        };
      }
      return new Response(JSON.stringify(answer), { status: 200, headers: { "Content-Type": "application/json" } });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

function onGym(): View {
  const v = new View();
  v.openPlaylist({ id: 3, name: "Gym" });
  return v;
}

/** Opens the Sort menu and picks a sort (or the list's own order). */
async function pickSort(name: string) {
  await fireEvent.click(screen.getByRole("button", { name: /^Sort/ }));
  await fireEvent.click(await screen.findByRole("menuitemradio", { name }));
}

function titles(): string[] {
  const list = screen.getByRole("list", { name: "Gym songs" });
  return within(list)
    .getAllByRole("listitem")
    .map((li) => li.querySelector(".t")?.textContent ?? "");
}

describe("playlist search and sort", () => {
  it("filters as you type, ignoring punctuation and accents", async () => {
    render(Shell, { view: onGym(), modules: ["playlists", "downloads"] });
    await screen.findByText("Don't Stop");
    await fireEvent.click(screen.getByRole("button", { name: "Search in Gym" }));
    const box = screen.getByRole("textbox", { name: "Search in Gym" });
    await fireEvent.input(box, { target: { value: "dont" } });
    expect(titles()).toEqual(["Don't Stop"]);
    await fireEvent.input(box, { target: { value: "acdc" } });
    expect(titles()).toEqual(["Another One"]);
    await fireEvent.input(box, { target: { value: "beyonce" } });
    expect(titles()).toEqual(["Beyoncé Song"]);
    await fireEvent.input(box, { target: { value: "nothing like it" } });
    expect(screen.getByText(/Nothing in this playlist matches/)).toBeTruthy();
    await fireEvent.keyDown(box, { key: "Escape" });
    expect(titles()).toHaveLength(3);
  });

  it("sorts from the Sort menu, can reverse, goes back to its own order; remembered", async () => {
    const v = onGym();
    render(Shell, { view: v, modules: ["playlists", "downloads"] });
    await screen.findByText("Don't Stop");
    expect(titles()).toEqual(["Don't Stop", "Another One", "Beyoncé Song"]);
    await pickSort("Title");
    expect(titles()).toEqual(["Another One", "Beyoncé Song", "Don't Stop"]);
    expect(v.sortOf("playlist:3")).toEqual({ key: "title", desc: false });
    await fireEvent.click(screen.getByRole("button", { name: "Reverse order" }));
    expect(titles()).toEqual(["Don't Stop", "Beyoncé Song", "Another One"]);
    await pickSort("Playlist order");
    expect(titles()).toEqual(["Don't Stop", "Another One", "Beyoncé Song"]);
    expect(v.sortOf("playlist:3")).toBeNull();
    await pickSort("Length");
    expect(titles()).toEqual(["Don't Stop", "Beyoncé Song", "Another One"]);
    // Saved with the view, so it's there after a restart.
    expect(new View().sortOf("playlist:3")).toEqual({ key: "length", desc: false });
  });

  it("sorts by artist from the same menu (the artist sort moved there)", async () => {
    render(Shell, { view: onGym(), modules: ["playlists", "downloads"] });
    await screen.findByText("Don't Stop");
    await fireEvent.click(screen.getByRole("button", { name: /^Sort/ }));
    const menu = await screen.findByRole("menu");
    const names = within(menu).getAllByRole("menuitemradio").map((x) => x.textContent?.trim());
    expect(names).toEqual(expect.arrayContaining(["Playlist order", "Title", "Artist", "Album", "Date added", "Length"]));
    expect(names).toEqual(expect.arrayContaining(["Source", "File type", "Downloaded first"]));
  });

  it("an artist sort puts each song under its album's artist, as the library lists say", async () => {
    const before = globalThis.fetch;
    const album = { title: "B Side", artist: "Abe", compilation: false, loose: false, kind: null, tracks: [1], added_at: "", released: null };
    vi.stubGlobal("fetch", (input: RequestInfo | URL, init?: RequestInit) =>
      String(input).endsWith("/api/artists/library")
        ? Promise.resolve(new Response(JSON.stringify({ albums: [album], artists: [], durations: {}, reading: false })))
        : before(input, init),
    );
    render(Shell, { view: onGym(), modules: ["playlists", "downloads", "artists"] });
    await screen.findByText("Don't Stop");
    await pickSort("Artist");
    // "Zed"'s song is on Abe's album, so it leads.
    await waitFor(() => expect(titles()).toEqual(["Don't Stop", "Another One", "Beyoncé Song"]));
  });

  it("sorts by clicking a column heading, and flips on the next click", async () => {
    const v = onGym();
    render(Shell, { view: v, modules: ["playlists", "downloads"] });
    await screen.findByText("Don't Stop");
    await fireEvent.click(screen.getByRole("button", { name: "Album" }));
    expect(v.sortOf("playlist:3")).toEqual({ key: "album", desc: false });
    await fireEvent.click(screen.getByRole("button", { name: "Album" }));
    expect(v.sortOf("playlist:3")).toEqual({ key: "album", desc: true });
    await fireEvent.click(screen.getByRole("button", { name: "Title" }));
    expect(v.sortOf("playlist:3")).toEqual({ key: "title", desc: false });
  });

  it("# goes back to the custom order, and the next click reverses it", async () => {
    const v = onGym();
    v.setSort("playlist:3", { key: "title", desc: false });
    render(Shell, { view: v, modules: ["playlists", "downloads"] });
    await screen.findByText("Don't Stop");
    await fireEvent.click(screen.getByRole("button", { name: "#" }));
    expect(v.sortOf("playlist:3")).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "#" }));
    expect(v.sortOf("playlist:3")).toEqual({ key: "own", desc: true });
    const list = screen.getByRole("list", { name: "Gym songs" });
    expect(within(list).getAllByRole("listitem")[0].textContent).toContain("Beyoncé Song");
    // The reverse arrow works on the custom order too.
    await fireEvent.click(screen.getByRole("button", { name: "Reverse order" }));
    expect(v.sortOf("playlist:3")).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Reverse order" }));
    expect(v.sortOf("playlist:3")).toEqual({ key: "own", desc: true });
  });

  it("turns columns on and off, remembered, with the menu staying open", async () => {
    const v = onGym();
    render(Shell, { view: v, modules: ["playlists", "downloads"] });
    await screen.findByText("Don't Stop");
    const head = () => document.querySelector(".head-row")!.textContent ?? "";
    expect(head()).toContain("Album");
    await fireEvent.click(screen.getByRole("button", { name: "Columns" }));
    await fireEvent.click(await screen.findByRole("menuitemcheckbox", { name: "Album" }));
    expect(head()).not.toContain("Album");
    expect(screen.getByRole("menu")).toBeTruthy();
    await fireEvent.click(screen.getByRole("menuitemcheckbox", { name: "Length" }));
    expect(head()).not.toContain("Length");
    expect(new View().hiddenOf("playlist")).toEqual(["Album".toLowerCase(), "length"]);
    // Other kinds of list keep their own choices.
    expect(new View().hiddenOf("songs")).toEqual(["length"]);
  });

  it("changes the picture from the menu, and removes it only when it has one", async () => {
    render(Shell, { view: onGym(), modules: ["playlists", "downloads"] });
    await screen.findByText("Don't Stop");
    await fireEvent.click(screen.getByRole("button", { name: "More for Gym" }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Edit details" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Change picture" }));
    expect(await screen.findByRole("menuitem", { name: "Choose picture…" })).toBeTruthy();
    expect(screen.queryByRole("menuitem", { name: "Use the songs' cover" })).toBeNull();
    cleanup();

    pictureVersion = 2;
    render(Shell, { view: onGym(), modules: ["playlists", "downloads"] });
    await screen.findByText("Don't Stop");
    // The picture replaces the cover from the songs.
    await waitFor(() => expect(document.querySelector('.head .cover img')?.getAttribute("src")).toContain("/api/playlists/3/picture?v=2"));
    await fireEvent.click(screen.getByRole("button", { name: "More for Gym" }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Edit details" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Change picture" }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Use the songs' cover" }));
    await waitFor(() => expect(calls.some((c) => c.method === "DELETE" && c.url.endsWith("/api/playlists/3/picture"))).toBe(true));
  });

  it("doesn't reorder by drag while sorted", async () => {
    const v = onGym();
    v.setSort("playlist:3", { key: "title", desc: false });
    render(Shell, { view: v, modules: ["playlists", "downloads"] });
    await screen.findByText("Don't Stop");
    const list = screen.getByRole("list", { name: "Gym songs" });
    const row = within(list).getAllByRole("listitem")[0];
    const dt = { setData() {}, setDragImage() {}, effectAllowed: "", dropEffect: "", types: [] as string[] };
    await fireEvent.dragStart(row, { dataTransfer: dt });
    await fireEvent.dragOver(list, { dataTransfer: dt, clientY: 200 });
    await fireEvent.drop(list, { dataTransfer: dt, clientY: 200 });
    expect(calls.some((c) => c.url.includes("/move") || (c.method === "PUT" && c.url.includes("/api/playlists/3")))).toBe(false);
  });
});

describe("status icons and keeping copies", () => {
  it("shows saved and streaming songs as marks, and downloads a streaming one in one click", async () => {
    render(Shell, { view: onGym(), modules: ["playlists", "downloads"] });
    await screen.findByText("Don't Stop");
    expect(screen.getByRole("img", { name: /Another One: Saved on this computer · FLAC · from YouTube Music/ })).toBeTruthy();
    const sc = screen.getByRole("button", { name: "Download Beyoncé Song" });
    expect(sc.closest(".marks")?.getAttribute("title")).toMatch(/Streaming from SoundCloud/);
    await fireEvent.click(screen.getByRole("button", { name: "Download Don't Stop" }));
    await waitFor(() =>
      expect(calls.find((c) => c.method === "POST" && c.url.endsWith("/api/downloads"))?.body).toEqual({ url: TRACKS[0].source_url }),
    );
    // Now waiting: the button gives way to the loader.
    expect(screen.queryByRole("button", { name: "Download Don't Stop" })).toBeNull();
  });

  it("nudges to keep copies only while some songs only stream, and keeps them all", async () => {
    render(Shell, { view: onGym(), modules: ["playlists", "downloads"] });
    expect(await screen.findByRole("button", { name: "Download 2 songs" })).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Download 2 songs" }));
    // Asks first: cancelling downloads nothing.
    await fireEvent.click(await screen.findByRole("button", { name: "Cancel" }));
    expect(calls.some((c) => c.method === "POST" && c.url.endsWith("/api/downloads"))).toBe(false);
    await fireEvent.click(screen.getByRole("button", { name: "Download 2 songs" }));
    expect(screen.getByText("Download 2 songs?")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Download 2" }));
    await waitFor(() => expect(calls.filter((c) => c.method === "POST" && c.url.endsWith("/api/downloads"))).toHaveLength(2));
    await waitFor(() => expect(screen.queryByRole("button", { name: /^Download \d+ songs?$/ })).toBeNull());
  });

  it("has no download marks or nudge without the downloads module", async () => {
    render(Shell, { view: onGym(), modules: ["playlists"] });
    await screen.findByText("Don't Stop");
    expect(screen.queryByRole("button", { name: /^Download / })).toBeNull();
    expect(screen.queryByRole("button", { name: /^Download \d+ songs?$/ })).toBeNull();
  });
});

describe("download card", () => {
  it("shows while songs download and says how it went", async () => {
    render(Shell, { view: onGym(), modules: ["playlists", "downloads"] });
    await screen.findByText("Don't Stop");
    await fireEvent.click(screen.getByRole("button", { name: "Download 2 songs" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Download 2" }));
    const a = TRACKS[0].source_url!;
    const b = TRACKS[2].source_url!;
    await waitFor(() => expect(screen.getByText("Downloading")).toBeTruthy());
    expect(await screen.findByText("1 of 2")).toBeTruthy();
    emit({ url: a, status: "downloading", progress: 0.5, title: "Don't Stop" });
    expect(await screen.findByText("Don't Stop", { selector: ".card .title" })).toBeTruthy();
    emit({ url: a, status: "done", progress: 1, title: "Don't Stop" });
    emit({ url: b, status: "downloading", progress: 0.1, title: "Beyoncé Song" });
    expect(await screen.findByText("2 of 2")).toBeTruthy();
    emit({ url: b, status: "done", progress: 1, title: "Beyoncé Song" });
    expect(await screen.findByText("2 songs saved")).toBeTruthy();
  });

  it("isn't there without downloads running", async () => {
    render(Shell, { view: onGym(), modules: ["playlists", "downloads"] });
    await screen.findByText("Don't Stop");
    expect(screen.queryByText("Downloading")).toBeNull();
  });
});

describe("Songs", () => {
  it("searches and sorts the library", async () => {
    const v = new View();
    v.settle(["songs"]);
    v.go("songs");
    render(Shell, { view: v, modules: ["library", "downloads"] });
    await screen.findByText("Don't Stop");
    await pickSort("Artist");
    expect(v.sortOf("songs")).toEqual({ key: "artist", desc: false });
    await fireEvent.click(screen.getByRole("button", { name: "Search in Songs" }));
    await fireEvent.input(screen.getByRole("textbox", { name: "Search in Songs" }), { target: { value: "mila" } });
    expect(screen.getByText(/1 of 3/)).toBeTruthy();
    expect(screen.queryByText("Don't Stop")).toBeNull();
  });
});
