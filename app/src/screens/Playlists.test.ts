import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import Shell from "../components/Shell.svelte";
import { View } from "../lib/view.svelte";
import { addedMessage, nextName } from "../lib/playlists.svelte";
import { exportMessage, fileName, folderOf } from "../lib/m3u";
import { endSongDrag, startSongDrag } from "../lib/drag.svelte";

const RESULT = {
  url: "https://music.youtube.com/watch?v=LUjGtyYEi90",
  source_id: "LUjGtyYEi90",
  title: "Weird Fishes / Arpeggi",
  artist: "Radiohead",
  album: "In Rainbows",
  duration: 319,
  cover_url: "https://lh3.googleusercontent.com/x=w544-h544-l90-rj",
  library: null as { track_id: number; downloaded: boolean } | null,
  artist_page: null,
  plays: null,
  track_number: null,
};

const TRACK = {
  id: 5,
  source: "youtube",
  source_id: "LUjGtyYEi90",
  source_url: RESULT.url,
  title: RESULT.title,
  artist: "Radiohead",
  file_path: null,
  format: null,
  added_at: "2026-12-03T00:00:00Z",
  album: "In Rainbows",
  duration: 319,
  cover_url: RESULT.cover_url,
};

const GYM = {
  id: 3,
  name: "Gym",
  description: null as string | null,
  folder_id: null as number | null,
  track_count: 1,
  downloaded_count: 0,
  duration: 319,
  covers: [{ track_id: 5, has_file: false, cover_url: RESULT.cover_url }],
  created_at: "",
  updated_at: "",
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
let inLibrary = false;
let libraryTracks: unknown[] = [];
let folders: { id: number; name: string; created_at: string }[] = [];
let gymFolder: number | null = null;

const PLAYER_STATE = {
  current: null,
  index: null,
  position: 0,
  duration: null,
  playing: false,
  loading: false,
  starting: false,
  volume: 80,
  muted: false,
  shuffle: false,
  repeat: "off",
  has_next: false,
  queue_length: 0,
  queue_version: 1,
  error: null,
  queue: [],
};

beforeEach(() => {
  localStorage.clear();
  calls = [];
  inLibrary = false;
  libraryTracks = [];
  folders = [];
  gymFolder = null;
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      calls.push({ method, url, body: init?.body ? JSON.parse(String(init.body)) : undefined });
      let body: unknown = { tracks: libraryTracks, total: libraryTracks.length };
      if (url.includes("/api/search/artists")) {
        body = { site: "youtube", query: "q", results: [] };
      } else if (url.includes("/api/search")) {
        const source = new URL(url, "http://x").searchParams.get("source");
        const r = { ...RESULT, library: inLibrary ? { track_id: 5, downloaded: false } : null };
        body = { source, query: "weird fishes", results: source === "songs" ? [r] : [], notice: null };
      } else if (url.endsWith("/api/tracks") && method === "POST") {
        const added = !inLibrary;
        inLibrary = true;
        body = { track: TRACK, added };
      } else if (url.includes("/api/downloads/settings")) {
        body = { on_add: "ask" };
      } else if (url.includes("/api/playlists/membership")) {
        body = { tracks: inLibrary ? { "5": [{ id: 3, name: "Gym" }] } : {} };
      } else if (url.includes("/api/playback/state")) {
        body = PLAYER_STATE;
      } else if (url.endsWith("/api/playlists/folders") && method === "POST") {
        const f = { id: 1, name: "New folder", created_at: "" };
        folders = [f];
        body = f;
      } else if (url.endsWith("/api/playlists/folders/1/tracks")) {
        body = { tracks: gymFolder === 1 ? [TRACK] : [] };
      } else if (url.endsWith("/api/playlists/folders/1")) {
        body = { ...folders[0], playlists: gymFolder === 1 ? [{ ...GYM, folder_id: 1 }] : [], track_count: 1, duration: 319 };
      } else if (url.endsWith("/api/playlists/3/folder")) {
        gymFolder = (JSON.parse(String(init?.body)) as { folder_id: number | null }).folder_id;
        body = { ...GYM, folder_id: gymFolder };
      } else if (url.endsWith("/api/playlists/3") && method === "PATCH") {
        const b = JSON.parse(String(init?.body)) as { description?: string };
        body = { ...GYM, description: b.description?.trim() || null };
      } else if (url.endsWith("/api/playlists/3/tracks")) {
        body = { added: 1, already: 0, added_ids: [TRACK.id], playlist: GYM };
      } else if (url.endsWith("/api/playlists/3")) {
        body = { ...GYM, folder_id: gymFolder, entries: [{ entry_id: 1, added_at: "", track: TRACK }] };
      } else if (url.endsWith("/api/playlists")) {
        body = { playlists: [{ ...GYM, folder_id: gymFolder }], folders };
      }
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => {
  endSongDrag();
  cleanup();
  vi.unstubAllGlobals();
});

function onSearch() {
  const v = new View();
  v.search("weird fishes");
  // The songs pill; the Top pill has its own tests.
  v.setSource("songs");
  return v;
}

async function openRowMenu() {
  await fireEvent.click(await screen.findByRole("button", { name: `More for ${RESULT.title}` }));
}

describe("playlists module gating", () => {
  it("leaves no trace when the module is off", async () => {
    render(Shell, { view: onSearch(), modules: ["search", "downloads"] });
    await openRowMenu();
    // No Playlists column (the Playlists pill is search's own).
    expect(screen.queryAllByText("Playlists").filter((el) => el.closest(".head"))).toEqual([]);
    expect(screen.queryByRole("menuitem", { name: /playlist/i })).toBeNull();
    expect(screen.queryAllByTitle(/In \d+ playlist/)).toEqual([]);
    expect(calls.some((c) => c.url.includes("/api/playlists"))).toBe(false);
  });

  it("lists playlists in the library panel when it's on", async () => {
    render(Shell, { view: new View(), modules: ["playlists"] });
    expect(await screen.findByRole("button", { name: /^Gym/ })).toBeTruthy();
    expect(screen.getByRole("button", { name: "New playlist or folder" })).toBeTruthy();
  });
});

describe("adding to a playlist", () => {
  it("adds a new song to the library, asks about downloading once, then adds it to the playlist", async () => {
    render(Shell, { view: onSearch(), modules: ["search", "downloads", "playlists"] });
    await openRowMenu();
    await fireEvent.click(await screen.findByRole("menuitem", { name: /Add to playlist/ }));
    await fireEvent.click(screen.getByRole("menuitemcheckbox", { name: "Gym" }));
    expect(await screen.findByText("Download this song locally so it can never be lost?")).toBeTruthy();
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/playlists/3/tracks"))?.body).toEqual({ track_ids: [5] }),
    );
    expect(calls.filter((c) => c.method === "POST" && c.url.endsWith("/api/tracks")).length).toBe(1);
    // The note waits for the boxes to be put away, so it never covers them.
    expect(screen.queryByText("Added to Gym")).toBeNull();
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(await screen.findByText("Added to Gym")).toBeTruthy();
  });

  it("doesn't ask again for a song already in the library", async () => {
    inLibrary = true;
    render(Shell, { view: onSearch(), modules: ["search", "downloads", "playlists"] });
    await openRowMenu();
    await fireEvent.click(await screen.findByRole("menuitem", { name: /Add to playlist/ }));
    await fireEvent.click(screen.getByRole("menuitemcheckbox", { name: "Gym" }));
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/api/playlists/3/tracks"))).toBe(true));
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

function fakeTransfer() {
  const data: Record<string, string> = {};
  return {
    data,
    types: ["application/x-murmur-songs", "text/plain"],
    effectAllowed: "",
    dropEffect: "",
    setData: (k: string, v: string) => (data[k] = v),
    getData: (k: string) => data[k] ?? "",
    setDragImage: () => {},
  };
}

describe("dragging songs onto a playlist", () => {
  it("adds a library song dropped on a playlist in the panel", async () => {
    libraryTracks = [{ ...TRACK, id: 9, title: "Library song" }];
    render(Shell, { view: new View(), modules: ["playlists"] });
    const row = (await screen.findByText("Library song")).closest('[role="listitem"]')!;
    expect(row.getAttribute("draggable")).toBe("true");
    const dt = fakeTransfer();
    await fireEvent.dragStart(row, { dataTransfer: dt });
    const target = screen.getByRole("button", { name: /^Gym/ });
    await fireEvent.dragOver(target, { dataTransfer: dt });
    await fireEvent.drop(target, { dataTransfer: dt });
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/playlists/3/tracks"))?.body).toEqual({ track_ids: [9] }),
    );
    expect(await screen.findByText("Added to Gym")).toBeTruthy();
  });

  it("adds a search result dropped on a playlist, through the library first", async () => {
    render(Shell, { view: onSearch(), modules: ["search", "playlists"] });
    const row = (await screen.findByText(RESULT.title)).closest("li")!;
    const dt = fakeTransfer();
    await fireEvent.dragStart(row, { dataTransfer: dt });
    const target = screen.getByRole("button", { name: /^Gym/ });
    await fireEvent.dragOver(target, { dataTransfer: dt });
    await fireEvent.drop(target, { dataTransfer: dt });
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/api/playlists/3/tracks"))).toBe(true));
    expect(calls.some((c) => c.method === "POST" && c.url.endsWith("/api/tracks"))).toBe(true);
  });

  it("adds a song dropped on the open playlist's rows", async () => {
    const view = new View();
    view.openPlaylist(GYM);
    render(Shell, { view, modules: ["playlists"] });
    const row = (await screen.findByRole("list", { name: "Gym songs" })).querySelector("li.row")!;
    startSongDrag(Object.assign(new Event("dragstart"), { dataTransfer: fakeTransfer() }) as unknown as DragEvent, {
      kind: "tracks",
      ids: [9],
      label: "Library song",
    });
    const dt = fakeTransfer();
    await fireEvent.dragOver(row, { dataTransfer: dt });
    expect(dt.dropEffect).toBe("copy");
    await fireEvent.drop(row, { dataTransfer: dt });
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/playlists/3/tracks"))?.body).toEqual({ track_ids: [9] }),
    );
  });

  it("puts a song where it's dropped among the rows", async () => {
    const view = new View();
    view.openPlaylist(GYM);
    render(Shell, { view, modules: ["playlists"] });
    const row = (await screen.findByRole("list", { name: "Gym songs" })).querySelector("li.row")!;
    startSongDrag(Object.assign(new Event("dragstart"), { dataTransfer: fakeTransfer() }) as unknown as DragEvent, {
      kind: "tracks",
      ids: [TRACK.id],
      label: TRACK.title,
    });
    const dt = fakeTransfer();
    // jsdom lays nothing out: the list's top is 0, so this is the first gap.
    const at = { dataTransfer: dt, clientY: 1 };
    await fireEvent(row, Object.assign(new MouseEvent("dragover", { bubbles: true, cancelable: true, clientY: 1 }), { dataTransfer: dt }));
    await fireEvent(row, Object.assign(new MouseEvent("drop", { bubbles: true, cancelable: true, clientY: at.clientY }), { dataTransfer: dt }));
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/playlists/3/entries/move"))?.body).toEqual({ entry_ids: [1], slot: 0 }),
    );
  });

  it("dims the banner while a song is dragged, and takes no drop there", async () => {
    const view = new View();
    view.openPlaylist(GYM);
    render(Shell, { view, modules: ["playlists"] });
    const list = await screen.findByRole("list", { name: "Gym songs" });
    const page = list.closest(".screen")!;
    startSongDrag(Object.assign(new Event("dragstart"), { dataTransfer: fakeTransfer() }) as unknown as DragEvent, {
      kind: "tracks",
      ids: [9],
      label: "Library song",
    });
    await waitFor(() => expect(page.classList.contains("holding")).toBe(true));
    const dt = fakeTransfer();
    const banner = page.querySelector(".head")!;
    await fireEvent.dragOver(banner, { dataTransfer: dt });
    expect(dt.dropEffect).toBe("");
    await fireEvent.drop(banner, { dataTransfer: dt });
    expect(calls.some((c) => c.method === "POST" && c.url.endsWith("/api/playlists/3/tracks"))).toBe(false);
  });

  it("adds to the end when dropped on the play row", async () => {
    const view = new View();
    view.openPlaylist(GYM);
    render(Shell, { view, modules: ["playlists"] });
    const list = await screen.findByRole("list", { name: "Gym songs" });
    const bar = list.closest(".screen")!.querySelector(".pinned .actions")!;
    startSongDrag(Object.assign(new Event("dragstart"), { dataTransfer: fakeTransfer() }) as unknown as DragEvent, {
      kind: "tracks",
      ids: [TRACK.id],
      label: TRACK.title,
    });
    const dt = fakeTransfer();
    await fireEvent.dragOver(bar, { dataTransfer: dt });
    await fireEvent.drop(bar, { dataTransfer: dt });
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/api/playlists/3/tracks"))).toBe(true));
    expect(calls.some((c) => c.url.endsWith("/entries/move"))).toBe(false);
  });

  it("doesn't add a playlist's own row dropped back on its page", async () => {
    const view = new View();
    view.openPlaylist(GYM);
    render(Shell, { view, modules: ["playlists"] });
    const list = await screen.findByRole("list", { name: "Gym songs" });
    const dt = fakeTransfer();
    await fireEvent.dragStart(list.querySelector("li.row")!, { dataTransfer: dt });
    await fireEvent.dragOver(list.closest(".screen")!, { dataTransfer: dt });
    await fireEvent.drop(list.closest(".screen")!, { dataTransfer: dt });
    expect(calls.some((c) => c.method === "POST" && c.url.endsWith("/api/playlists/3/tracks"))).toBe(false);
  });

  it("isn't draggable without the playlists module", async () => {
    render(Shell, { view: onSearch(), modules: ["search"] });
    const row = (await screen.findByText(RESULT.title)).closest("li")!;
    expect(row.getAttribute("draggable")).toBeNull();
  });
});

describe("which playlists a song is in", () => {
  it("shows in the saved mark's tooltip and the menu", async () => {
    inLibrary = true;
    render(Shell, { view: onSearch(), modules: ["search", "playlists"] });
    await screen.findByText(RESULT.title);
    await openRowMenu();
    // Under More, with Open on YouTube.
    await fireEvent.click(await screen.findByRole("menuitem", { name: "More" }));
    expect(screen.getByRole("menuitem", { name: "Open on YouTube" })).toBeTruthy();
    const item = await screen.findByRole("menuitem", { name: /In playlists \(1\)/ });
    await fireEvent.click(item);
    expect(screen.getByRole("menuitem", { name: "Gym" })).toBeTruthy();
    await fireEvent.keyDown(window, { key: "Escape" });

    // The saved mark's tooltip names the playlists holding the song.
    expect(await screen.findAllByTitle(/In 1 playlist: Gym/)).toBeTruthy();
  });
});

describe("playlist screen", () => {
  it("opens from the panel and shows its songs", async () => {
    render(Shell, { view: new View(), modules: ["playlists", "downloads"] });
    await fireEvent.click(await screen.findByRole("button", { name: /^Gym/ }));
    expect(await screen.findByRole("heading", { name: "Gym" })).toBeTruthy();
    expect(await screen.findByText(RESULT.title)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Download 1 song" })).toBeTruthy();
    expect(screen.queryByText(/could vanish/)).toBeNull();
    // No playback module: nothing to play with.
    expect(screen.queryByRole("button", { name: "Play Gym" })).toBeNull();
  });

  it("has no nudge to keep copies without the downloads module", async () => {
    const v = new View();
    v.openPlaylist({ id: 3, name: "Gym" });
    render(Shell, { view: v, modules: ["playlists", "playback"] });
    expect(await screen.findByText(RESULT.title)).toBeTruthy();
    expect(screen.queryByText(/only streams/)).toBeNull();
    expect(screen.queryByRole("button", { name: /Download/ })).toBeNull();
    expect(screen.getByRole("button", { name: "Play Gym" })).toBeTruthy();
  });

  it("asks before deleting and says no files are deleted", async () => {
    const v = new View();
    v.openPlaylist({ id: 3, name: "Gym" });
    render(Shell, { view: v, modules: ["playlists"] });
    await screen.findByText(RESULT.title);
    await fireEvent.click(screen.getByRole("button", { name: "More for Gym" }));
    // Export sits in this menu too, not on the page.
    expect(screen.getByRole("menuitem", { name: /Export as M3U/ })).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Export/ })).toBeNull();
    await fireEvent.click(screen.getByRole("menuitem", { name: "Delete playlist" }));
    expect(screen.getByRole("alertdialog")).toBeTruthy();
    expect(screen.getByText(/no files are deleted/)).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(calls.some((c) => c.method === "DELETE")).toBe(false);
  });
});

describe("history", () => {
  it("keeps playlists in back/forward and forgets deleted ones", () => {
    const v = new View();
    v.settle(["songs", "playlist"]);
    v.openPlaylist({ id: 3, name: "Gym" });
    v.go("songs");
    v.back();
    expect(v.screen).toBe("playlist");
    expect(v.playlist?.id).toBe(3);
    const reopened = new View();
    reopened.settle(["songs", "playlist"]);
    expect(reopened.screen).toBe("playlist");
    v.forgetPlaylist(3, "songs");
    expect(v.screen).toBe("songs");
    expect(v.canBack).toBe(false);
  });
});

describe("helpers", () => {
  it("words what was added", () => {
    expect(addedMessage({ added: 1, already: 0 }, "Gym")).toBe("Added to Gym");
    expect(addedMessage({ added: 0, already: 1 }, "Gym")).toBe("Already in Gym");
    expect(addedMessage({ added: 3, already: 2 }, "Gym")).toBe("Added 3 songs to Gym (2 already there)");
  });

  it("names new playlists without clashing", () => {
    expect(nextName([])).toBe("My playlist 1");
    expect(nextName([{ name: "my playlist 2" }])).toBe("My playlist 3");
  });

  it("makes safe file names and export messages", () => {
    expect(fileName('Gym: "best" / 2026?')).toBe("Gym best 2026.m3u8");
    expect(fileName("...")).toBe("Playlist.m3u8");
    expect(folderOf("C:\\Music\\Gym.m3u8")).toBe("C:\\Music");
    expect(exportMessage({ path: "C:\\Music\\Gym.m3u8", left_out: 0 })).toBe("Saved Gym.m3u8.");
    expect(exportMessage({ path: "C:/x/Gym.m3u8", left_out: 2 })).toBe(
      "Saved Gym.m3u8. 2 streaming songs were left out (no file yet).",
    );
  });
});

describe("folders", () => {
  it("makes a folder from +, opens it, and remembers it open", async () => {
    const v = new View();
    render(Shell, { view: v, modules: ["playlists"] });
    await screen.findByRole("button", { name: /^Gym/ });
    await fireEvent.click(screen.getByRole("button", { name: "New playlist or folder" }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "New folder" }));
    await waitFor(() => expect(calls.some((c) => c.method === "POST" && c.url.endsWith("/api/playlists/folders"))).toBe(true));
    expect(await screen.findByText("Folder")).toBeTruthy();
    expect(v.screen).toBe("folder");
    expect(v.openFolders).toEqual([1]);
    expect(new View().openFolders).toEqual([1]);
    expect(await screen.findByText(/This folder is empty/)).toBeTruthy();
  });

  it("makes a playlist inside the folder from its page, and opens it", async () => {
    folders = [{ id: 1, name: "Workout", created_at: "" }];
    const v = new View();
    v.openFolder({ id: 1, name: "Workout" });
    render(Shell, { view: v, modules: ["playlists"] });
    await fireEvent.click(await screen.findByRole("button", { name: "More for Workout" }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "New playlist" }));
    await waitFor(() => expect(calls.some((c) => c.method === "POST" && c.url.endsWith("/folder"))).toBe(true));
    expect(calls.find((c) => c.method === "POST" && c.url.endsWith("/folder"))?.body).toEqual({ folder_id: 1 });
    await waitFor(() => expect(v.screen).toBe("playlist"));
    expect(v.openFolders).toEqual([1]);
  });

  it("files a playlist dragged onto a folder, and plays the folder", async () => {
    folders = [{ id: 1, name: "Workout", created_at: "" }];
    const v = new View();
    v.setFolderOpen(1, true);
    render(Shell, { view: v, modules: ["playlists", "playback"] });
    const gym = await screen.findByRole("button", { name: /^Gym/ });
    const dt = fakeTransfer();
    await fireEvent.dragStart(gym, { dataTransfer: dt });
    const target = screen.getByRole("button", { name: /^Workout/ });
    await fireEvent.dragOver(target, { dataTransfer: dt });
    await fireEvent.drop(target, { dataTransfer: dt });
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/playlists/3/folder"))?.body).toEqual({ folder_id: 1 }),
    );
    expect(await screen.findByText("Moved Gym to Workout")).toBeTruthy();
    // Now inside the open folder.
    expect(within(screen.getByRole("list", { name: "In Workout" })).getByRole("button", { name: /^Gym/ })).toBeTruthy();

    // The folder's page lists the songs of its playlists, not the playlists.
    await fireEvent.click(target);
    const songs = await screen.findByRole("list", { name: "Workout songs" });
    expect(within(songs).getByText(RESULT.title)).toBeTruthy();
    await fireEvent.click(await screen.findByRole("button", { name: "Play Workout" }));
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/playback/play"))?.body).toEqual({
        items: [{ track_id: 5 }],
        start: 0,
        from: { screen: "folder", folder: { id: 1, name: "Workout" } },
      }),
    );
  });

  it("closes a folder from its chevron, remembered", async () => {
    folders = [{ id: 1, name: "Workout", created_at: "" }];
    gymFolder = 1;
    const v = new View();
    v.setFolderOpen(1, true);
    render(Shell, { view: v, modules: ["playlists"] });
    expect(await screen.findByRole("list", { name: "In Workout" })).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Close Workout" }));
    expect(screen.queryByRole("list", { name: "In Workout" })).toBeNull();
    expect(new View().openFolders).toEqual([]);
  });

  it("moves a playlist to a folder from its menu", async () => {
    folders = [{ id: 1, name: "Workout", created_at: "" }];
    const v = new View();
    v.openPlaylist({ id: 3, name: "Gym" });
    render(Shell, { view: v, modules: ["playlists"] });
    await fireEvent.click(await screen.findByRole("button", { name: "More for Gym" }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: /Move to folder/ }));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Workout" }));
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/playlists/3/folder"))?.body).toEqual({ folder_id: 1 }),
    );
  });
});

describe("descriptions", () => {
  it("adds a description in Edit details", async () => {
    const v = new View();
    v.openPlaylist({ id: 3, name: "Gym" });
    render(Shell, { view: v, modules: ["playlists"] });
    await screen.findByText(RESULT.title);
    await fireEvent.click(screen.getByRole("button", { name: "More for Gym" }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Edit details" }));
    const box = await screen.findByRole("textbox", { name: "Description" });
    await fireEvent.input(box, { target: { value: "Loud songs for lifting" } });
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() =>
      expect(calls.find((c) => c.method === "PATCH" && c.url.endsWith("/api/playlists/3"))?.body).toEqual({
        description: "Loud songs for lifting",
      }),
    );
    expect(await screen.findByRole("button", { name: "Loud songs for lifting" })).toBeTruthy();
  });
});
