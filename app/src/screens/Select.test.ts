// picking several songs, the regrouped song menu, and playing a
// playlist or folder by double-clicking it in the library panel.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import Shell from "../components/Shell.svelte";
import RowMenu, { divider, tidy } from "../components/RowMenu.svelte";
import { View } from "../lib/view.svelte";
import { endSongDrag } from "../lib/drag.svelte";
import { Selection } from "../lib/selection.svelte";

const track = (id: number, title: string, file = false) => ({
  id,
  source: "youtube",
  source_id: `v${id}`,
  source_url: `https://music.youtube.com/watch?v=v${id}`,
  title,
  artist: "Radiohead",
  file_path: file ? `E:/x/${id}.opus` : null,
  format: file ? "opus" : null,
  added_at: "2026-12-03T00:00:00Z",
  album: "In Rainbows",
  duration: 200,
  cover_url: null,
});

const TRACKS = [track(1, "Alpha"), track(2, "Bravo"), track(3, "Charlie", true)];

const GYM = {
  id: 3,
  name: "Gym",
  description: null,
  folder_id: null as number | null,
  track_count: 3,
  downloaded_count: 1,
  duration: 600,
  covers: [],
  created_at: "",
  updated_at: "",
};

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
let extraPlaylists: (typeof GYM)[] = [];

beforeEach(() => {
  localStorage.clear();
  calls = [];
  extraPlaylists = [];
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      calls.push({ method, url, body: init?.body ? JSON.parse(String(init.body)) : undefined });
      let body: unknown = { tracks: TRACKS, total: TRACKS.length };
      if (url.includes("/api/downloads/settings")) body = { on_add: "ask" };
      else if (url.includes("/api/playback/state")) body = PLAYER_STATE;
      else if (url.includes("/api/playlists/membership")) body = { tracks: {} };
      else if (url.endsWith("/api/playlists/3/tracks")) body = { added: 3, already: 0, playlist: GYM };
      else if (url.endsWith("/api/playlists/3/entries/remove")) body = { removed: 2 };
      else if (url.endsWith("/api/playlists/3"))
        body = { ...GYM, entries: TRACKS.map((t, i) => ({ entry_id: 10 + i, added_at: "", track: t })) };
      else if (url.endsWith("/api/playlists/folders/1/tracks")) body = { tracks: [TRACKS[2], TRACKS[0]] };
      else if (url.endsWith("/api/playlists"))
        body = {
          playlists: [GYM, ...extraPlaylists],
          folders: [{ id: 1, name: "Workout", created_at: "" }],
        };
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => {
  endSongDrag();
  cleanup();
  vi.unstubAllGlobals();
});

const MODULES = ["playback", "downloads", "playlists"];

function onSongs() {
  const v = new View();
  v.go("songs");
  return v;
}

const rowOf = async (title: string) => (await screen.findByText(title)).closest<HTMLElement>('[role="listitem"], li')!;

describe("selection model", () => {
  it("picks one, toggles with Ctrl, ranges with Shift, and acts on the selection", () => {
    const s = new Selection<number>();
    const order = [1, 2, 3, 4, 5];
    s.click({ ctrlKey: false, metaKey: false, shiftKey: false }, 2, order);
    s.click({ ctrlKey: false, metaKey: false, shiftKey: true }, 4, order);
    expect(s.inOrder(order)).toEqual([2, 3, 4]);
    s.click({ ctrlKey: true, metaKey: false, shiftKey: false }, 3, order);
    expect(s.inOrder(order)).toEqual([2, 4]);
    // A right-click on a picked row acts on all of them; on another, just it.
    expect(s.target(4, order)).toEqual([2, 4]);
    expect(s.target(5, order)).toEqual([5]);
    expect(s.size).toBe(1);
  });

  it("lets go of one list when another is picked in", () => {
    const a = new Selection<number>();
    const b = new Selection<number>();
    a.all([1, 2]);
    b.click({ ctrlKey: false, metaKey: false, shiftKey: false }, 9, [9]);
    expect(a.size).toBe(0);
    expect(b.active).toBe(true);
  });
});

describe("picking songs in a list", () => {
  it("Shift+click picks a range; the menu then acts on all of them", async () => {
    render(Shell, { view: onSongs(), modules: MODULES });
    await fireEvent.click(await rowOf("Alpha"));
    await fireEvent.click(await rowOf("Charlie"), { shiftKey: true });
    for (const t of ["Alpha", "Bravo", "Charlie"]) expect((await rowOf(t)).classList.contains("selected")).toBe(true);

    await fireEvent.contextMenu(await rowOf("Bravo"));
    const menu = await screen.findByRole("menu");
    expect(within(menu).getByText("3 songs selected")).toBeTruthy();
    // Single-song items don't show for a selection.
    expect(within(menu).queryByRole("menuitem", { name: "Go to artist" })).toBeNull();
    expect(within(menu).queryByRole("menuitem", { name: /Open on/ })).toBeNull();
    await fireEvent.click(within(menu).getByRole("menuitem", { name: "Add to queue" }));
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/playback/queue/add"))?.body).toEqual({
        items: [{ track_id: 1 }, { track_id: 2 }, { track_id: 3 }],
      }),
    );
  });

  it("Ctrl+click toggles, Ctrl+A picks all, Escape lets go", async () => {
    render(Shell, { view: onSongs(), modules: MODULES });
    await fireEvent.click(await rowOf("Alpha"));
    await fireEvent.click(await rowOf("Charlie"), { ctrlKey: true });
    expect((await rowOf("Bravo")).classList.contains("selected")).toBe(false);
    expect((await rowOf("Charlie")).classList.contains("selected")).toBe(true);
    await fireEvent.click(await rowOf("Alpha"), { ctrlKey: true });
    expect((await rowOf("Alpha")).classList.contains("selected")).toBe(false);

    await fireEvent.keyDown(window, { key: "a", ctrlKey: true });
    expect(document.querySelectorAll(".row.selected").length).toBe(3);
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(document.querySelectorAll(".row.selected").length).toBe(0);
  });

  it("Shift + dragging over rows picks the rows swept over", async () => {
    render(Shell, { view: onSongs(), modules: MODULES });
    const alpha = await rowOf("Alpha");
    const bravo = await rowOf("Bravo");
    // jsdom has no layout: say which row is under the pointer.
    document.elementFromPoint = () => bravo;
    await fireEvent.mouseDown(alpha, { button: 0, shiftKey: true });
    await fireEvent.mouseMove(window, { clientX: 1, clientY: 1 });
    await fireEvent.mouseUp(window);
    // The click that ends the sweep doesn't undo it.
    await fireEvent.click(alpha, { shiftKey: true });
    expect(alpha.classList.contains("selected")).toBe(true);
    expect(bravo.classList.contains("selected")).toBe(true);
    expect((await rowOf("Charlie")).classList.contains("selected")).toBe(false);
  });

  it("drags the whole selection onto a playlist", async () => {
    render(Shell, { view: onSongs(), modules: MODULES });
    await fireEvent.click(await rowOf("Alpha"));
    await fireEvent.click(await rowOf("Bravo"), { ctrlKey: true });
    const data: Record<string, string> = {};
    const dt = {
      types: ["application/x-murmur-songs", "text/plain"],
      effectAllowed: "",
      dropEffect: "",
      setData: (k: string, v: string) => (data[k] = v),
      getData: (k: string) => data[k] ?? "",
      setDragImage: () => {},
    };
    await fireEvent.dragStart(await rowOf("Bravo"), { dataTransfer: dt });
    expect(data["text/plain"]).toBe("2 songs");
    const target = screen.getByRole("button", { name: /^Gym/ });
    await fireEvent.dragOver(target, { dataTransfer: dt });
    await fireEvent.drop(target, { dataTransfer: dt });
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/playlists/3/tracks"))?.body).toEqual({ track_ids: [1, 2] }),
    );
  });

  it("removes a selection from a playlist in one go, and lists that playlist too", async () => {
    const v = new View();
    v.openPlaylist({ id: 3, name: "Gym" });
    render(Shell, { view: v, modules: MODULES });
    const main = await screen.findByRole("list", { name: "Gym songs" });
    await fireEvent.click(await within(main).findByText("Alpha"));
    await fireEvent.click(within(main).getByText("Charlie"), { ctrlKey: true });
    await fireEvent.contextMenu(within(main).getByText("Charlie"));
    const menu = await screen.findByRole("menu");
    expect(within(menu).getByText("2 songs selected")).toBeTruthy();
    await fireEvent.click(within(menu).getByRole("menuitem", { name: "Add to playlist" }));
    const menus = screen.getAllByRole("menu");
    expect(within(menus[menus.length - 1]).getByRole("menuitemcheckbox", { name: "Gym" })).toBeTruthy();
    await fireEvent.click(within(menu).getByRole("menuitem", { name: "Remove from this playlist" }));
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/playlists/3/entries/remove"))?.body).toEqual({ entry_ids: [10, 12] }),
    );
  });

  it("keeps the menu open while boxes are ticked, so a song can go in several", async () => {
    extraPlaylists = [{ ...GYM, id: 4, name: "Chill" }];
    render(Shell, { view: onSongs(), modules: MODULES });
    await fireEvent.contextMenu(await rowOf("Alpha"));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Add to playlist" }));
    const gym = await screen.findByRole("menuitemcheckbox", { name: "Gym" });
    expect(gym.getAttribute("aria-checked")).toBe("false");
    await fireEvent.click(gym);
    await fireEvent.click(screen.getByRole("menuitemcheckbox", { name: "Chill" }));
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/api/playlists/4/tracks"))).toBe(true));
    expect(screen.getByRole("menuitemcheckbox", { name: "Gym" })).toBeTruthy();
    await fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByRole("menu")).toBeNull();
  });
});

describe("songs on a folder's page", () => {
  // "Deep" sits in a folder inside "Workout"; both playlists hold Alpha.
  const DEEP = { ...GYM, id: 4, name: "Deep", folder_id: 2 };
  beforeEach(() => {
    const real = globalThis.fetch;
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input);
        const res = await real(input, init);
        let body: unknown;
        if (url.endsWith("/api/playlists"))
          body = {
            playlists: [{ ...GYM, folder_id: 1 }, DEEP],
            folders: [
              { id: 1, name: "Workout", parent_id: null, created_at: "" },
              { id: 2, name: "Inner", parent_id: 1, created_at: "" },
            ],
          };
        else if (url.endsWith("/api/playlists/folders/1"))
          body = { id: 1, name: "Workout", parent_id: null, created_at: "", folders: [], playlists: [GYM], track_count: 2, duration: 400 };
        else if (url.includes("/api/playlists/membership"))
        {
          const asked = url.split("tracks=")[1].split(",");
          body = { tracks: Object.fromEntries(Object.entries({ "1": [DEEP, GYM], "3": [DEEP] }).filter(([id]) => asked.includes(id))) };
        }
        else if (url.endsWith("/api/playlists/4"))
          body = { ...DEEP, entries: [TRACKS[2], TRACKS[0]].map((t, i) => ({ entry_id: 40 + i, added_at: "", track: t })) };
        else return res;
        return new Response(JSON.stringify(body), { status: 200 });
      }),
    );
  });

  const open = async () => {
    const v = new View();
    v.openFolder({ id: 1, name: "Workout" });
    render(Shell, { view: v, modules: MODULES });
    return { v, main: await screen.findByRole("list", { name: "Workout songs" }) };
  };
  const removed = (id: number) => calls.find((c) => c.url.endsWith(`/api/playlists/${id}/entries/remove`))?.body;

  it("jumps to a song in a playlist of a folder inside", async () => {
    const { v, main } = await open();
    await fireEvent.contextMenu(await within(main).findByText("Charlie"));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Show in Deep" }));
    expect(v.playlist?.id).toBe(4);
  });

  it("queues what a search shows, not the whole folder", async () => {
    const { main } = await open();
    await fireEvent.click(screen.getByRole("button", { name: "Search in Workout" }));
    const box = screen.getByRole("textbox", { name: "Search in Workout" });
    await fireEvent.input(box, { target: { value: "alpha" } });
    const queued = () =>
      calls.filter((c) => c.url.endsWith("/api/playback/play")).map((c) => (c.body as { items: unknown[] }).items);
    await fireEvent.dblClick(within(main).getByText("Alpha"));
    await waitFor(() => expect(queued()).toEqual([[{ track_id: 1 }]]));
    await fireEvent.click(screen.getByRole("button", { name: "Play Workout" }));
    await waitFor(() => expect(queued()).toEqual([[{ track_id: 1 }], [{ track_id: 1 }]]));
    // Nothing found: nothing to play.
    await fireEvent.input(box, { target: { value: "nothing like it" } });
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Play Workout" }).disabled).toBe(true);
    expect(screen.getByRole<HTMLButtonElement>("button", { name: "Shuffle Workout" }).disabled).toBe(true);
  });

  it("removes a song from the one playlist that holds it", async () => {
    const { main } = await open();
    await fireEvent.contextMenu(await within(main).findByText("Charlie"));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Remove from Deep" }));
    await waitFor(() => expect(removed(4)).toEqual({ entry_ids: [40] }));
    expect(removed(3)).toBeUndefined();
  });

  it("removes with Delete from every playlist in the folder that holds the song", async () => {
    const { main } = await open();
    await fireEvent.click(await within(main).findByText("Alpha"));
    await fireEvent.keyDown(window, { key: "Delete" });
    await waitFor(() => {
      expect(removed(4)).toEqual({ entry_ids: [41] });
      expect(removed(3)).toEqual({ entry_ids: [10] });
    });
    expect(await screen.findByText("Removed 1 song from 2 playlists")).toBeTruthy();
  });
});

describe("the song menu", () => {
  it("groups one song's items in the same order everywhere", async () => {
    render(Shell, { view: onSongs(), modules: MODULES });
    await fireEvent.contextMenu(await rowOf("Bravo"));
    const menu = await screen.findByRole("menu");
    const labels = [...menu.querySelectorAll(":scope > .items > *")].map((e) =>
      e.getAttribute("role") === "separator" ? "—" : e.textContent?.trim(),
    );
    expect(labels).toEqual([
      "Play",
      "Play next",
      "Add to queue",
      "—",
      "Add to playlist",
      "—",
      "Download",
      "—",
      "Copy link",
      "—",
      "More",
      "—",
      "Remove from library",
    ]);
  });

  it("moves with the keyboard: arrows, into a list and back, Escape", async () => {
    const onClose = vi.fn();
    const run = vi.fn();
    render(RowMenu, {
      x: 0,
      y: 0,
      onClose,
      items: [
        { label: "Play", run },
        divider,
        { label: "Add to playlist", items: [{ label: "Gym", run }] },
      ],
    });
    const play = await screen.findByRole("menuitem", { name: "Play" });
    await waitFor(() => expect(document.activeElement).toBe(play));
    await fireEvent.keyDown(play, { key: "ArrowDown" });
    const add = screen.getByRole("menuitem", { name: "Add to playlist" });
    expect(document.activeElement).toBe(add);
    await fireEvent.keyDown(add, { key: "ArrowRight" });
    const gym = await screen.findByRole("menuitem", { name: "Gym" });
    await waitFor(() => expect(document.activeElement).toBe(gym));
    await fireEvent.keyDown(gym, { key: "ArrowLeft" });
    expect(screen.queryByRole("menuitem", { name: "Gym" })).toBeNull();
    expect(document.activeElement).toBe(add);
    await fireEvent.keyDown(add, { key: "Escape" });
    expect(onClose).toHaveBeenCalled();
    expect(run).not.toHaveBeenCalled();
  });

  it("drops lines that would sit at an end or next to another", () => {
    const a = { label: "a" };
    expect(tidy([divider, a, divider, divider, a, divider])).toEqual([a, divider, a]);
  });
});

describe("double-clicking in the library panel", () => {
  it("plays a playlist from its start", async () => {
    render(Shell, { view: new View(), modules: MODULES });
    await fireEvent.dblClick(await screen.findByRole("button", { name: /^Gym/ }));
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/playback/play"))?.body).toEqual({
        items: [{ track_id: 1 }, { track_id: 2 }, { track_id: 3 }],
        start: 0,
        // Played from the panel: the playlist itself.
        from: { screen: "playlist", playlist: { id: 3, name: "Gym" } },
      }),
    );
  });

  it("plays a folder's songs", async () => {
    render(Shell, { view: new View(), modules: MODULES });
    await fireEvent.dblClick(await screen.findByRole("button", { name: /^Workout/ }));
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/playback/play"))?.body).toEqual({
        items: [{ track_id: 3 }, { track_id: 1 }],
        start: 0,
        from: { screen: "folder", folder: { id: 1, name: "Workout" } },
      }),
    );
  });

  it("does nothing with playback off", async () => {
    render(Shell, { view: new View(), modules: ["playlists"] });
    await fireEvent.dblClick(await screen.findByRole("button", { name: /^Gym/ }));
    await new Promise((r) => setTimeout(r, 20));
    expect(calls.some((c) => c.url.includes("/api/playback"))).toBe(false);
  });
});

describe("picking finished downloads", () => {
  const FILES = [track(1, "Alpha", true), track(2, "Bravo", true)];
  let gone: Set<number>;
  beforeEach(() => {
    gone = new Set();
    const real = globalThis.fetch;
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input);
        const res = await real(input, init);
        const one = url.match(/\/api\/tracks\/(\d+)/);
        let body: unknown;
        if (url.includes("/api/downloads/jobs"))
          body = {
            // A removed song's job stays, with its link to the song cut.
            jobs: FILES.map((t) => ({
              id: t.id,
              url: t.source_url,
              status: "done",
              track_id: gone.has(t.id) ? null : t.id,
              title: t.title,
              source: "youtube",
              attempts: 1,
              duplicate: false,
              updated_at: "2026-12-03T00:00:00Z",
            })),
          };
        else if (one && init?.method === "DELETE") {
          gone.add(Number(one[1]));
          body = { undo: 100 + Number(one[1]), recycled: url.includes("recycle_file=true") };
        } else if (one) body = FILES.find((t) => t.id === Number(one[1]));
        else return res;
        return new Response(JSON.stringify(body), { status: 200 });
      }),
    );
  });

  const open = async () => {
    const v = new View();
    v.go("downloads");
    render(Shell, { view: v, modules: MODULES });
    await screen.findByRole("button", { name: "More for Bravo" });
    return { alpha: await rowOf("Alpha"), bravo: await rowOf("Bravo") };
  };
  const deletes = () => calls.filter((c) => c.method === "DELETE").map((c) => c.url.replace(/^.*\/api/, "/api"));

  it("removes the picked songs with Delete, keeping their files, and drops their rows", async () => {
    const { alpha, bravo } = await open();
    await fireEvent.click(alpha);
    await fireEvent.click(bravo, { ctrlKey: true });
    await fireEvent.keyDown(window, { key: "Delete" });
    await screen.findByText("Remove 2 songs from your library?");
    await fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(deletes()).toEqual(["/api/tracks/1?keep_file=true", "/api/tracks/2?keep_file=true"]));
    await waitFor(() => expect(screen.queryByRole("button", { name: /^More for/ })).toBeNull());
  });

  it("can delete their files too, from the menu", async () => {
    const { alpha, bravo } = await open();
    await fireEvent.click(alpha);
    await fireEvent.click(bravo, { shiftKey: true });
    await fireEvent.contextMenu(bravo);
    const menu = await screen.findByRole("menu");
    expect(within(menu).getByText("2 songs selected")).toBeTruthy();
    await fireEvent.click(within(menu).getByRole("menuitem", { name: "Remove from library" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Delete files too…" }));
    await fireEvent.click(screen.getByRole("button", { name: "Delete files" }));
    await waitFor(() => expect(deletes()).toEqual(["/api/tracks/1?recycle_file=true", "/api/tracks/2?recycle_file=true"]));
  });
});
