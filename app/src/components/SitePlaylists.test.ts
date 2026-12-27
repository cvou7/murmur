// Saved YouTube Music and SoundCloud playlists in the library panel, and
// dropping a site playlist onto it: on the panel it's
// saved, on a folder saved there, on "+" copied, on a playlist its songs join.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import LibraryPanel from "./LibraryPanel.svelte";
import { Playlists, siteKey, type SiteDetails } from "../lib/playlists.svelte";
import { sitePlaylistOf } from "../lib/sitecopy";
import { endSitePlaylistDrag, startSitePlaylistDrag } from "../lib/drag.svelte";
import type { Library } from "../lib/library.svelte";
import type { PlaylistFolder, PlaylistSummary, SitePlaylist } from "../lib/types";
import { SCREENS } from "../lib/modules";

const own = (id: number, name: string, folderId: number | null = null): PlaylistSummary => ({
  id,
  name,
  description: null,
  folder_id: folderId,
  track_count: 1,
  downloaded_count: 0,
  duration: 0,
  covers: [{ track_id: id }],
  picture: null,
  created_at: "",
  updated_at: "",
});

const saved = (id: number, title: string, folderId: number | null = null): SitePlaylist => ({
  id,
  site: "youtube",
  site_id: `PL${String(id).padStart(16, "x")}`,
  title,
  owner: "someone",
  cover_url: "https://i.ytimg.com/c.jpg",
  track_count: 40,
  folder_id: folderId,
  link: "",
  added_at: "",
  updated_at: "",
});

const DRAGGED: SiteDetails = {
  site: "soundcloud",
  site_id: "lucybedroque/sets/unmusique",
  title: "Unmusique",
  owner: "lucybedroque",
  cover_url: null,
};

let calls: { method: string; url: string; body: unknown }[] = [];

function store(): Playlists {
  const p = new Playlists({ say() {}, notice: null } as unknown as Library);
  p.folders = [{ id: 1, name: "Rap", parent_id: null, created_at: "" } satisfies PlaylistFolder];
  p.list = [own(10, "Gym"), own(11, "Zzz")];
  p.sites = [saved(20, "Late night"), saved(21, "Internet", 1)];
  return p;
}

beforeEach(() => {
  calls = [];
  localStorage.clear();
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      calls.push({ method: init?.method ?? "GET", url: String(input), body: init?.body ? JSON.parse(String(init.body)) : undefined });
      const url = String(input);
      const answer = url.endsWith("/api/playlists/site")
        ? { ...saved(30, "Unmusique"), ...(JSON.parse(String(init?.body)) as object) }
        : url.endsWith("/api/playlists")
          ? { playlists: [], folders: [], site_playlists: [] }
          : {};
      return new Response(JSON.stringify(answer), { status: 200, headers: { "Content-Type": "application/json" } });
    }),
  );
});

afterEach(() => {
  cleanup();
  endSitePlaylistDrag();
  vi.unstubAllGlobals();
});

function panel(p: Playlists, extra: Record<string, unknown> = {}) {
  return render(LibraryPanel, {
    screens: SCREENS.filter((s) => s.id === "songs"),
    active: "songs",
    onSelect: () => {},
    playlists: p,
    openFolders: [1],
    onOpenSite: () => {},
    ...extra,
  });
}

/** Drags the site playlist over `el` and drops it there. */
async function dropOn(el: HTMLElement) {
  const dt = { setData() {}, setDragImage() {}, effectAllowed: "", dropEffect: "", types: ["application/x-murmur-site-playlist"] };
  const start = new Event("dragstart") as DragEvent;
  Object.defineProperty(start, "dataTransfer", { value: dt });
  startSitePlaylistDrag(start, DRAGGED);
  await fireEvent.dragOver(el, { dataTransfer: dt });
  await fireEvent.drop(el, { dataTransfer: dt });
}

describe("saved site playlists in the panel", () => {
  it("sit among the playlists by name, in their folder, and open their page", async () => {
    const opened: SitePlaylist[] = [];
    panel(store(), { onOpenSite: (p: SitePlaylist) => opened.push(p) });
    const top = screen.getByRole("list", { name: "Playlists" });
    const names = within(top)
      .getAllByRole("button")
      .filter((b) => !b.classList.contains("chevron"))
      .map((b) => b.textContent?.trim().split(/\d/)[0].trim());
    expect(names).toEqual(["Rap", "Internet", "Gym", "Late night", "Zzz"]);
    expect(within(screen.getByRole("list", { name: "In Rap" })).getByText("Internet")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: /^Late night/ }));
    expect(opened.map((p) => p.title)).toEqual(["Late night"]);
  });

  it("aren't shown without search (no way to open them)", () => {
    panel(store(), { onOpenSite: undefined });
    expect(screen.queryByText("Late night")).toBeNull();
  });

  it("are removed from the library from their menu, with nothing else touched", async () => {
    panel(store());
    await fireEvent.contextMenu(screen.getByRole("button", { name: /^Late night/ }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: /Remove from library/ }));
    await waitFor(() => expect(calls.some((c) => c.method === "DELETE" && c.url.endsWith("/api/playlists/site/20"))).toBe(true));
    expect(calls.some((c) => c.url.includes("/api/tracks"))).toBe(false);
  });
});

describe("dropping a site playlist on the panel", () => {
  it("saves it at the top level when dropped on the panel", async () => {
    panel(store());
    await dropOn(screen.getByRole("complementary", { name: "Your library" }));
    await waitFor(() => {
      const c = calls.find((x) => x.method === "POST" && x.url.endsWith("/api/playlists/site"));
      expect(c?.body).toMatchObject({ site: "soundcloud", site_id: "lucybedroque/sets/unmusique", title: "Unmusique" });
      expect(c?.body).not.toHaveProperty("folder_id");
    });
  });

  it("saves it into a folder dropped on", async () => {
    panel(store());
    await dropOn(screen.getByRole("button", { name: /^Rap/ }));
    await waitFor(() =>
      expect(calls.find((x) => x.method === "POST" && x.url.endsWith("/api/playlists/site"))?.body).toMatchObject({ folder_id: 1 }),
    );
  });

  it("copies it when dropped on +, and adds its songs when dropped on a playlist", async () => {
    const copied: SiteDetails[] = [];
    const added: [SiteDetails, PlaylistSummary][] = [];
    panel(store(), {
      onCopySite: (d: SiteDetails) => copied.push(d),
      onAddSiteTo: (d: SiteDetails, to: PlaylistSummary) => added.push([d, to]),
    });
    await dropOn(screen.getByRole("button", { name: "New playlist or folder" }));
    expect(copied.map((d) => d.title)).toEqual(["Unmusique"]);
    await dropOn(screen.getByRole("button", { name: /^Gym/ }));
    expect(added.map(([d, to]) => [d.title, to.name])).toEqual([["Unmusique", "Gym"]]);
    expect(calls.some((x) => x.url.endsWith("/api/playlists/site"))).toBe(false);
  });
});

describe("site playlist links", () => {
  it("knows YouTube and SoundCloud playlists, and leaves the rest to the import review", () => {
    expect(sitePlaylistOf("https://music.youtube.com/playlist?list=PL6W8_Tj9ix7zLi-zY19nprluehUAZVtV9&si=x")).toEqual({
      site: "youtube",
      id: "PL6W8_Tj9ix7zLi-zY19nprluehUAZVtV9",
    });
    expect(sitePlaylistOf("youtube.com/playlist?list=PL6W8_Tj9ix7zLi-zY19nprluehUAZVtV9")?.site).toBe("youtube");
    expect(sitePlaylistOf("https://music.youtube.com/browse/VLRDCLAK5uy_kVw6rKDpIywcT-mk6XP22eBttFGAvkTJU")?.id).toBe(
      "RDCLAK5uy_kVw6rKDpIywcT-mk6XP22eBttFGAvkTJU",
    );
    expect(sitePlaylistOf("https://soundcloud.com/LucyBedroque/sets/Unmusique?si=1")).toEqual({
      site: "soundcloud",
      id: "lucybedroque/sets/unmusique",
    });
    for (const no of [
      "https://music.youtube.com/playlist?list=OLAK5uy_abcdefghijklmnopqrstuvwxyz12345",
      "https://soundcloud.com/lucybedroque/sets/unmusique/s-SECRET",
      "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M",
      "https://music.apple.com/us/playlist/x/pl.123",
      "https://soundcloud.com/lucybedroque/song",
      "https://youtube.com:8080/playlist?list=PL6W8_Tj9ix7zLi-zY19nprluehUAZVtV9",
      "digicore",
    ]) {
      expect(sitePlaylistOf(no), no).toBeNull();
    }
  });

  it("tells a saved one by its kept form", () => {
    const p = store();
    expect(p.savedSite("youtube", `VL${p.sites[0].site_id}`)?.id).toBe(20);
    expect(siteKey("soundcloud", "A/sets/B")).toBe(siteKey("soundcloud", "a/sets/b"));
  });
});
