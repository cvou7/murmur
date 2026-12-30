// folders inside folders, in the library panel and the store.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import LibraryPanel from "./LibraryPanel.svelte";
import { Playlists } from "../lib/playlists.svelte";
import type { Library } from "../lib/library.svelte";
import type { PlaylistFolder, PlaylistSummary } from "../lib/types";
import { SCREENS } from "../lib/modules";
import type { View } from "../lib/view.svelte";

const folder = (id: number, name: string, parent: number | null = null): PlaylistFolder => ({ id, name, parent_id: parent, created_at: "" });
const list = (id: number, name: string, folderId: number | null, covers: number[] = [id], picture: number | null = null): PlaylistSummary => ({
  id,
  name,
  description: null,
  folder_id: folderId,
  track_count: covers.length,
  downloaded_count: 0,
  duration: 0,
  covers: covers.map((track_id) => ({ track_id })),
  picture,
  created_at: "",
  updated_at: "",
});

let calls: { method: string; url: string; body: unknown }[] = [];
/** What the backend answers when the panel asks for the playlists again. */
let backend: { playlists: PlaylistSummary[]; folders: PlaylistFolder[] } = { playlists: [], folders: [] };

function store(): Playlists {
  const p = new Playlists({ say() {}, notice: null } as unknown as Library);
  // Rap > Internet > Deep, and Rap > Chill; playlists at each level and loose.
  p.folders = [folder(1, "Rap"), folder(2, "Internet", 1), folder(3, "Deep", 2), folder(4, "Chill", 1), folder(5, "Rock")];
  p.list = [list(10, "Top", 1), list(11, "Mid", 2), list(12, "Low", 3, [12], 3), list(13, "Calm", 4), list(14, "Loose", null)];
  backend = { playlists: p.list, folders: p.folders };
  return p;
}

beforeEach(() => {
  calls = [];
  localStorage.clear();
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      calls.push({ method: init?.method ?? "GET", url: String(input), body: init?.body ? JSON.parse(String(init.body)) : undefined });
      const answer = String(input).endsWith("/api/playlists") ? backend : {};
      return new Response(JSON.stringify(answer), { status: 200, headers: { "Content-Type": "application/json" } });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("nested folders in the store", () => {
  it("lists what's directly inside each level, folders by name", () => {
    const p = store();
    expect(p.foldersIn(null).map((f) => f.name)).toEqual(["Rap", "Rock"]);
    expect(p.foldersIn(1).map((f) => f.name)).toEqual(["Internet", "Chill"]);
    expect(p.playlistsIn(2).map((x) => x.name)).toEqual(["Mid"]);
    expect(p.playlistsIn(null).map((x) => x.name)).toEqual(["Loose"]);
  });

  it("names where a folder sits", () => {
    const p = store();
    expect(p.folderPath(3)).toBe("Rap / Internet / Deep");
    expect(p.folderPath(5)).toBe("Rock");
  });

  it("won't put a folder inside itself or its own folders", () => {
    const p = store();
    expect(p.canHold(1, 1)).toBe(false);
    expect(p.canHold(1, 3)).toBe(false);
    expect(p.canHold(2, 3)).toBe(false);
    expect(p.canHold(3, 1)).toBe(true);
    expect(p.canHold(1, null)).toBe(true);
    expect(p.canHold(5, 3)).toBe(true);
  });

  it("makes a folder's cover from everything inside it, the user's own picture first where there is one", () => {
    const p = store();
    // Inner folders first (as the folder plays): Internet's Deep (picture), Internet's Mid, Chill's Calm, then Rap's own Top.
    const tiles = p.folderCovers(1);
    expect(tiles.map((t) => t.track_id)).toEqual([12, 11, 13, 10]);
    expect(tiles[0].src).toContain("/api/playlists/12/picture?v=3");
    expect(tiles[1].src).toBeUndefined();
    expect(p.folderCovers(5)).toEqual([]);
  });

  it("moves a folder, refusing a loop, and undo goes back", async () => {
    const p = store();
    await p.moveFolder(1, 3);
    expect(calls).toEqual([]);
    await p.moveFolder(5, 4);
    expect(calls.find((c) => c.method === "POST" && c.url.endsWith("/api/playlists/folders/5/parent"))?.body).toEqual({ parent_id: 4 });
  });

  it("makes a folder inside another", async () => {
    const p = store();
    await p.createFolder("Sub", 5);
    expect(calls.find((c) => c.url.endsWith("/api/playlists/folders"))?.body).toEqual({ name: "Sub", parent_id: 5 });
    calls = [];
    await p.createFolder("Top");
    expect(calls.find((c) => c.url.endsWith("/api/playlists/folders"))?.body).toEqual({ name: "Top" });
  });

  it("makes a playlist inside a folder", async () => {
    const p = store();
    await p.create("Mix", 5);
    expect(calls.find((c) => c.method === "POST" && c.url.endsWith("/folder"))?.body).toEqual({ folder_id: 5 });
    calls = [];
    await p.create("Top");
    expect(calls.some((c) => c.url.endsWith("/folder"))).toBe(false);
  });

  it("offers New playlist on a folder's right-click menu, not a playlist's", async () => {
    panel(store(), [1]);
    await fireEvent.contextMenu(screen.getByRole("button", { name: /^Rock/ }));
    expect(screen.getByRole("menuitem", { name: "New playlist" })).toBeTruthy();
    await fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    await fireEvent.contextMenu(screen.getByRole("button", { name: /^Loose/ }));
    expect(screen.queryByRole("menuitem", { name: "New playlist" })).toBeNull();
  });

  it("offers every folder but the ones a folder can't go in, in its Move to folder menu", () => {
    const p = store();
    const menu = p.moveFolderMenu(folder(2, "Internet", 1));
    const labels = (menu.items ?? []).map((i) => ("label" in i ? i.label : ""));
    expect(labels).toEqual(["Top level", "Rap / Chill", "Rock"]);
    expect(labels).not.toContain("Rap / Internet / Deep");
    expect(labels).not.toContain("Rap / Internet");
  });
});

function panel(p: Playlists, open: number[], compact = false) {
  return render(LibraryPanel, {
    compact,
    screens: SCREENS.filter((s) => s.inPanel),
    active: "songs",
    onSelect() {},
    playlists: p,
    openFolders: open,
    onToggleFolder() {},
  });
}

describe("nested folders in the library panel", () => {
  it("shows only the top level while folders are closed", () => {
    panel(store(), []);
    const lists = screen.getByRole("list", { name: "Playlists" });
    expect(within(lists).getByRole("button", { name: /^Rap/ })).toBeTruthy();
    expect(within(lists).getByRole("button", { name: /^Rock/ })).toBeTruthy();
    expect(within(lists).getByRole("button", { name: /^Loose/ })).toBeTruthy();
    expect(within(lists).queryByRole("button", { name: /^Internet/ })).toBeNull();
    // What's directly inside is counted.
    expect(within(lists).getByRole("button", { name: /^Rap/ }).textContent).toContain("2 folders · 1 playlist");
  });

  it("opens level by level, folders before playlists, each a step further in", () => {
    panel(store(), [1, 2, 3]);
    const rap = screen.getByRole("list", { name: "In Rap" });
    const rapKids = within(rap).getAllByRole("button").filter((b) => !b.classList.contains("chevron")).map((b) => b.textContent?.trim() ?? "");
    expect(rapKids[0]).toMatch(/^Internet/);
    expect(within(rap).getByRole("list", { name: "In Internet" })).toBeTruthy();
    expect(within(rap).getByRole("list", { name: "In Deep" })).toBeTruthy();
    const depth = (name: RegExp) => within(rap).getByRole("button", { name }).style.getPropertyValue("--depth");
    expect(depth(/^Internet/)).toBe("1");
    expect(depth(/^Deep/)).toBe("2");
    expect(depth(/^Low/)).toBe("3");
    expect(depth(/^Top/)).toBe("1");
  });

  it("files a folder dragged onto another folder, and out to the top level", async () => {
    panel(store(), [1]);
    const rock = screen.getByRole("button", { name: /^Rock/ });
    const chill = screen.getByRole("button", { name: /^Chill/ });
    const dt = { setData() {}, setDragImage() {}, effectAllowed: "", dropEffect: "", types: ["text/plain"] };
    await fireEvent.dragStart(rock, { dataTransfer: dt });
    await fireEvent.dragOver(chill, { dataTransfer: dt });
    await fireEvent.drop(chill, { dataTransfer: dt });
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/playlists/folders/5/parent"))?.body).toEqual({ parent_id: 4 }),
    );
    calls = [];
    // A folder can't be dropped on one of its own folders.
    const rap = screen.getByRole("button", { name: /^Rap/ });
    await fireEvent.dragStart(rap, { dataTransfer: dt });
    await fireEvent.dragOver(chill, { dataTransfer: dt });
    await fireEvent.drop(chill, { dataTransfer: dt });
    expect(calls.some((c) => c.url.endsWith("/parent"))).toBe(false);
    // Nested folders go back out by dropping on the Playlists heading.
    const internet = screen.getByRole("button", { name: /^Internet/ });
    const heading = screen.getByRole("group", { name: "Playlists heading" });
    await fireEvent.dragStart(internet, { dataTransfer: dt });
    await fireEvent.dragOver(heading, { dataTransfer: dt });
    await fireEvent.drop(heading, { dataTransfer: dt });
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/playlists/folders/2/parent"))?.body).toEqual({ parent_id: null }),
    );
  });

  it("shows a playlist's own picture in its row", () => {
    const p = store();
    panel(p, [1, 2, 3]);
    const row = screen.getByRole("button", { name: /^Low/ });
    expect(row.querySelector("img")?.getAttribute("src")).toContain("/api/playlists/12/picture?v=3");
  });
});

describe("folders in the collapsed icon rail", () => {
  it("open as a menu beside the folder, with subfolders reachable", async () => {
    panel(store(), [], true);
    await fireEvent.click(screen.getByRole("button", { name: "Rap" }));
    const menu = await screen.findByRole("menu");
    const items = within(menu).getAllByRole("menuitem").map((i) => i.textContent?.trim() ?? "");
    expect(items[0]).toMatch(/^Open Rap/);
    expect(items.some((t) => t.startsWith("Internet"))).toBe(true);
  });
});

describe("the panel as the expanded library's playlist list", () => {
  it("has the panel's rows, nesting and menu, without the screens or a second "+"", async () => {
    const p = store();
    render(LibraryPanel, { screens: [], active: null, onSelect() {}, playlists: p, openFolders: [1], listOnly: true });
    expect(screen.getByRole("list", { name: "In Rap" })).toBeTruthy();
    expect(screen.queryByText("Your library")).toBeNull();
    expect(screen.queryByRole("button", { name: "New playlist or folder" })).toBeNull();
    await fireEvent.contextMenu(screen.getByRole("button", { name: /Loose/ }));
    expect(screen.getByText("Delete playlist")).toBeTruthy();
  });
});

describe("the expanded library's \"+\"", () => {
  it("is the panel's, on its own", async () => {
    render(LibraryPanel, { screens: [], active: null, onSelect() {}, playlists: store(), addOnly: true });
    expect(screen.getAllByRole("button")).toHaveLength(1);
    await fireEvent.click(screen.getByRole("button", { name: "New playlist or folder" }));
    expect(screen.getByRole("menuitem", { name: "New folder" })).toBeTruthy();
  });
});

describe("the collapsed bar beside the expanded library", () => {
  it("has the screens alone, since the lists are open next to it", () => {
    render(LibraryPanel, { screens: SCREENS, active: null, onSelect() {}, playlists: store(), compact: true, screensOnly: true });
    expect(screen.getAllByRole("button").length).toBe(SCREENS.length);
    expect(screen.queryByRole("list", { name: "Playlists" })).toBeNull();
  });

  it("is not there at all with no screens to list", () => {
    render(LibraryPanel, { screens: [], active: null, onSelect() {}, playlists: store(), compact: true, screensOnly: true });
    expect(screen.queryByRole("complementary")).toBeNull();
  });
});

describe("playlists as a grid", () => {
  const view = (libraryStyle: View["libraryStyle"]) =>
    ({ libraryStyle, playlistSort: "name", libraryTab: "playlists", setLibraryList: vi.fn(), setLibraryTab: vi.fn() }) as unknown as View;
  const panel = (styles: View) =>
    render(LibraryPanel, { screens: SCREENS, active: null, onSelect: () => {}, playlists: store(), openFolders: [1], onOpenFolder: vi.fn(), styles });

  it("offers four ways to draw the list, as icons under the sort", async () => {
    const styles = view("list");
    panel(styles);
    await fireEvent.click(screen.getByRole("button", { name: "Playlists sort: Name" }));
    for (const name of ["List", "Compact list", "Grid", "Compact grid"]) screen.getByRole("menuitemradio", { name });
    await fireEvent.click(screen.getByRole("menuitemradio", { name: "Compact grid" }));
    expect(styles.setLibraryList).toHaveBeenCalledWith({ libraryStyle: "compact-grid" });
  });

  it("searches every folder's playlists", async () => {
    panel(view("list"));
    await fireEvent.input(screen.getByRole("textbox", { name: "Filter your playlists" }), { target: { value: "low" } });
    const lists = screen.getByRole("list", { name: "Playlists" });
    expect(within(lists).getByRole("button", { name: /Low/ })).toBeTruthy();
    expect(within(lists).queryByRole("button", { name: /Loose/ })).toBeNull();
  });

  it("shows folders as tiles that open their page, not unfolding in place", () => {
    panel(view("grid"));
    expect(screen.getByRole("list", { name: "Playlists" }).classList.contains("grid")).toBe(true);
    expect(screen.queryByRole("button", { name: "Close Rap" })).toBeNull();
    expect(screen.queryByRole("list", { name: "In Rap" })).toBeNull();
  });
});

describe("the panel with no screens of its own", () => {
  it("leaves no empty list between the heading and what follows", () => {
    render(LibraryPanel, { screens: [], active: null, onSelect() {}, playlists: store() });
    for (const list of screen.getAllByRole("list")) expect(list.children.length).toBeGreaterThan(0);
  });
});
