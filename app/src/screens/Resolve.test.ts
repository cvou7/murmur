import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import Shell from "../components/Shell.svelte";
import { byAlbum, howLong, plainFix, problemText, type Troubled } from "../lib/resolve.svelte";
import { View } from "../lib/view.svelte";

class FakeEventSource {
  static CLOSED = 2;
  readyState = 1;
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  addEventListener() {}
  close() {}
}

const track = (id: number, title: string, more: object = {}) => ({
  id,
  source: "youtube",
  source_id: `id${id}`,
  source_url: `https://www.youtube.com/watch?v=id${id}`,
  title,
  artist: "bleood",
  file_path: null,
  format: null,
  added_at: "2026-12-05T00:00:00Z",
  album: "pain",
  duration: 142,
  cover_url: null,
  source_gone: false,
  ...more,
});

const candidate = {
  id: "itunes:1",
  source: "itunes",
  source_label: "Apple Music",
  title: "pain",
  artists: ["bleood"],
  album: "pain",
  duration: 142,
  cover_url: null,
  link: "https://music.apple.com/x",
};
const choice = (id: string, released: string, more: object = {}) => ({
  id,
  candidate: { ...candidate, id },
  rows: [{ field: "released", current: "2024", new: released, same: false, tick: true }],
  sources: ["Apple Music", "Deezer"],
  confirmed: true,
  ...more,
});
const troubled = (id: number, title: string, more: object = {}) => ({
  track_id: id,
  title,
  artist: "bleood",
  album: "pain",
  released: "2024",
  duration: 142,
  source: "youtube",
  source_url: "https://www.youtube.com/watch?v=x",
  problems: [{ kind: "date", detail: "2024" }],
  gone_since: null,
  gone_note: null,
  choices: [],
  copies: [],
  site: null,
  asked: false,
  ...more,
});
const IDLE = { running: false, done: 0, total: 0, error: null, waiting: [] };

let calls: { method: string; url: string; body: unknown }[] = [];
let page: { items: unknown[]; dismissed: unknown[]; changed: unknown[]; progress: unknown };
let tracks: unknown[];

beforeEach(() => {
  localStorage.clear();
  calls = [];
  tracks = [track(1, "pain")];
  page = { items: [], dismissed: [], changed: [], progress: IDLE };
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
      let body: unknown = { tracks, total: tracks.length };
      if (url.endsWith("/resolve/count")) body = { songs: page.items.length, ready: 1 };
      else if (url.endsWith("/resolve/apply")) body = { applied: [1, 2], batch: "b1-1" };
      else if (url.endsWith("/batch/b1-1/undo")) body = { undone: 1, changed_since: 1 };
      else if (url.endsWith("/apply") || url.endsWith("/undo") || url.endsWith("/copy")) body = { note: null };
      else if (url.endsWith("/dismiss") || url.endsWith("/show")) return new Response(null, { status: 204 });
      else if (url.endsWith("/find") || url.endsWith("/stop")) body = IDLE;
      else if (url.endsWith("/search")) body = { lookup_id: 1, query: "bleood gone song", results: [], missed: [] };
      else if (url.endsWith("/api/metadata/resolve")) body = page;
      else if (url.includes("/api/library/")) body = { missing: [] };
      else if (url.endsWith("/api/duplicates")) body = { groups: [] };
      else if (url.endsWith("/api/duplicates/videos")) body = { items: [] };
      else if (url.endsWith("/api/duplicates/status")) {
        const job = { running: false, done: 0, total: 0, error: null, waiting: 0 };
        body = { sound: { ...job, available: true }, videos: job };
      }
      else if (url.endsWith("/api/credits")) body = { pending: [], changed: [] };
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function open(modules = ["metadata"]) {
  const v = new View();
  v.go("resolve");
  render(Shell, { view: v, modules });
  return v;
}
const sent = (end: string) => calls.find((c) => c.method === "POST" && c.url.endsWith(end))?.body;

/** A screen's icon in the top bar, or null. */
async function topIcon(name: RegExp) {
  return within(await screen.findByRole("navigation", { name: "Views" })).queryByRole("button", { name });
}

describe("Resolve metadata", () => {
  it("offers another copy from a removed song's menu, and only there", async () => {
    tracks = [track(1, "gone song", { source_gone: true }), track(2, "other")];
    render(Shell, { view: new View(), modules: ["metadata"] });
    await fireEvent.contextMenu((await screen.findByText("other")).closest(".row")!);
    expect(screen.queryByRole("menuitem", { name: /Find another copy/ })).toBeNull();
    await fireEvent.keyDown(document.body, { key: "Escape" });
    await fireEvent.contextMenu(screen.getByTitle("Not on YouTube any more"));
    await fireEvent.click(await screen.findByRole("menuitem", { name: /Find another copy/ }));
    expect(await screen.findByRole("dialog", { name: "Find another copy" })).toBeTruthy();
    await waitFor(() => expect(sent("/resolve/1/search")).toEqual({}));
    expect(calls.some((c) => c.url.endsWith("/pick"))).toBe(false);
  });

  it("leaves no trace when its modules are off: no entry, no calls, nothing dimmed", async () => {
    tracks = [track(1, "gone song", { source_gone: true })];
    render(Shell, { view: new View(), modules: [] });
    const row = (await screen.findByText("gone song")).closest(".row")!;
    expect(row.classList.contains("gone")).toBe(false);
    expect(screen.queryByRole("button", { name: /Resolve metadata/ })).toBeNull();
    expect(calls.some((c) => c.url.includes("/resolve"))).toBe(false);
  });

  it("is in the panel while something is wrong, and dims a removed song in place", async () => {
    tracks = [track(1, "gone song", { source_gone: true }), track(2, "other")];
    page.items = [troubled(1, "pain")];
    render(Shell, { view: new View(), modules: ["metadata"] });
    const entry = await waitFor(async () => {
      const item = await topIcon(/Resolve metadata/);
      expect(item).toBeTruthy();
      return item!;
    });
    expect(entry.textContent).toContain("1");
    const row = screen.getByTitle("Not on YouTube any more");
    expect(row.classList.contains("gone")).toBe(true);
    expect(within(row).getByText("gone song")).toBeTruthy();
    expect(screen.getByText("other").closest(".row")!.classList.contains("gone")).toBe(false);
  });

  it("shows a fix before it's taken, takes it, and Undo puts it back", async () => {
    page.items = [troubled(1, "pain", { asked: true, choices: [choice("itunes:1", "2024-05-16")] })];
    open();
    expect(await screen.findByText("2024, May 16")).toBeTruthy();
    expect(screen.getByText("From Apple Music and Deezer")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Apply" }));
    await waitFor(() => expect(sent("/resolve/1/apply")).toEqual({ choice: "itunes:1" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Undo" }));
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/api/metadata/1/undo"))).toBe(true));
  });

  it("takes together only fixes a catalog confirmed with no other version", async () => {
    page.items = [
      troubled(1, "one", { choices: [choice("a", "2024-05-16")] }),
      troubled(2, "two", { choices: [choice("b", "2024-05-16")] }),
      troubled(3, "title only", { choices: [choice("title", "2024-05-16", { confirmed: false })] }),
      troubled(4, "two versions", { choices: [choice("c", "2024-05-16"), choice("d", "2024-06-01")] }),
    ];
    open();
    await fireEvent.click(await screen.findByRole("button", { name: "Apply all 2" }));
    await waitFor(() =>
      expect(sent("/resolve/apply")).toEqual({
        songs: [
          { track_id: 1, choice: "a" },
          { track_id: 2, choice: "b" },
        ],
      }),
    );
    await fireEvent.click(screen.getByRole("tab", { name: "Choose a match 1" }));
    expect(screen.getByRole("group", { name: "Fixes for two versions" }).querySelectorAll("button")).toHaveLength(2);
  });

  it("lists names read from titles before applying them, and leaves out the ones turned off", async () => {
    const named = (id: number, was: string, title: string) => {
      const c = choice("title", "", { confirmed: false });
      c.candidate = { ...c.candidate, title, artists: ["bleood"] };
      return troubled(id, was, { choices: [c] });
    };
    page.items = [named(1, "bleood - one", "one"), named(2, "bleood - two", "two"), named(3, "bleood - three", "three")];
    open();
    await fireEvent.click(await screen.findByRole("button", { name: "Check 3 name fixes…" }));
    const dialog = screen.getByRole("dialog", { name: "3 name fixes to check" });
    expect(within(dialog).getByText(/bleood - two/)).toBeTruthy();
    expect(sent("/resolve/apply")).toBeUndefined();
    await fireEvent.click(within(dialog).getAllByRole("checkbox")[1]);
    await fireEvent.click(within(dialog).getByRole("button", { name: "Apply 2 fixes" }));
    await waitFor(() =>
      expect(sent("/resolve/apply")).toEqual({
        songs: [
          { track_id: 1, choice: "title", read: { title: "one", artists: ["bleood"] } },
          { track_id: 3, choice: "title", read: { title: "three", artists: ["bleood"] } },
        ],
      }),
    );
    await fireEvent.click(await screen.findByRole("button", { name: "Undo" }));
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/batch/b1-1/undo"))).toBe(true));
  });

  it("fixes a removed song's details too", async () => {
    page.items = [
      troubled(1, "pain", { problems: [{ kind: "gone", detail: "" }, { kind: "date", detail: "2024" }], choices: [choice("a", "2024-05-16")] }),
    ];
    open();
    expect(await screen.findByText("2024, May 16")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Apply" })).toBeTruthy();
    await fireEvent.click(screen.getByRole("tab", { name: "No longer online 1" }));
    expect(screen.getByRole("button", { name: "Find another copy" })).toBeTruthy();
  });

  it("says when Undo of several left some because they changed again since", async () => {
    page.items = [
      troubled(1, "one", { choices: [choice("a", "2024-05-16")] }),
      troubled(2, "two", { choices: [choice("b", "2024-05-16")] }),
    ];
    open();
    await fireEvent.click(await screen.findByRole("button", { name: "Apply all 2" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Undo" }));
    expect(await screen.findByText("1 song was changed again since, so it stays as it is")).toBeTruthy();
  });

  it("asks the catalogs only when Find fixes is pressed", async () => {
    page.items = [
      troubled(1, "one"),
      troubled(2, "two", { album: null, problems: [{ kind: "album", detail: "" }] }),
      troubled(3, "asked", { asked: true }),
    ];
    open();
    const find = await screen.findByRole("button", { name: "Find fixes" });
    expect(calls.some((c) => c.url.endsWith("/find"))).toBe(false);
    await fireEvent.click(find);
    await waitFor(() => expect(sent("/resolve/find")).toEqual({ track_ids: [1, 2], first: false }));
  });

  it("shows one list at a time, and opens where there's something to do", async () => {
    page.items = [
      troubled(1, "ready", { choices: [choice("a", "2024-05-16")] }),
      troubled(2, "unasked", { album: null }),
      troubled(3, "no luck", { album: null, asked: true }),
    ];
    open();
    expect(await screen.findByText("ready")).toBeTruthy();
    expect(screen.queryByText("no luck")).toBeNull();
    await fireEvent.click(screen.getByRole("tab", { name: "Missing info 3" }));
    expect(screen.queryByText("no luck")).toBeNull();
    expect(screen.getByText("unasked")).toBeTruthy();
    await fireEvent.click(screen.getByRole("tab", { name: "No match 1" }));
    expect(screen.getByText("no luck")).toBeTruthy();
    expect(screen.queryByText("unasked")).toBeNull();
  });

  it("goes on to the next list when the last of one is dealt with", async () => {
    page.items = [
      troubled(1, "ready", { choices: [choice("a", "2024-05-16")] }),
      troubled(2, "two versions", { choices: [choice("c", "2024-05-16"), choice("d", "2024-06-01")] }),
    ];
    open();
    await screen.findByText("ready");
    page.items = [page.items[1]];
    await fireEvent.click(screen.getByRole("button", { name: "Apply" }));
    expect(await screen.findByText("two versions")).toBeTruthy();
    expect(screen.getByRole("tab", { name: "Choose a match 1" }).getAttribute("aria-selected")).toBe("true");
  });

  it("shows how far a search is, and stops it", async () => {
    page.items = [troubled(1, "one")];
    page.progress = { ...IDLE, running: true, done: 3, total: 12 };
    open();
    expect(await screen.findByText("3 of 12")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Stop" }));
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/resolve/stop"))).toBe(true));
  });

  it("keeps an album on one line, and dismisses it with Undo", async () => {
    page.items = [troubled(1, "one"), troubled(2, "two")];
    open();
    const songs = await screen.findByRole("button", { name: "2 songs" });
    expect(screen.queryByText("one")).toBeNull();
    await fireEvent.click(songs);
    expect(screen.getByText("one")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "It's fine" }));
    await waitFor(() => expect(sent("/resolve/2/dismiss")).toEqual({ kinds: ["date"] }));
    await fireEvent.click(await screen.findByRole("button", { name: "Undo" }));
    await waitFor(() => expect(sent("/resolve/2/show")).toEqual({ kinds: ["date"] }));
  });

  it("offers another copy of a removed song", async () => {
    page.items = [
      troubled(1, "pain", {
        problems: [{ kind: "gone", detail: "" }],
        gone_note: "removed",
        gone_since: "2026-12-20T10:00:00Z",
        copies: [choice("copy:ytm:x", "", { rows: [], sources: ["YouTube Music"] })],
      }),
    ];
    open();
    expect(await screen.findByText(/^Removed from YouTube, seen/)).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Play this one" }));
    await waitFor(() => expect(sent("/resolve/1/copy")).toEqual({ choice: "copy:ytm:x" }));
  });

  it("has the duplicates tabs only with that module, and only those without its own", async () => {
    page.items = [troubled(1, "pain")];
    open(["metadata", "library"]);
    await screen.findByText("pain");
    expect(screen.queryByRole("tab", { name: "Duplicates" })).toBeNull();
    cleanup();
    open(["metadata", "duplicates"]);
    await fireEvent.click(await screen.findByRole("tab", { name: "Duplicates" }));
    expect(await screen.findByText(/^No song is in your library twice/)).toBeTruthy();
    cleanup();
    open(["duplicates"]);
    expect(await screen.findByRole("heading", { name: "Find duplicates" })).toBeTruthy();
    expect(screen.getAllByRole("tab").map((t) => t.textContent?.trim())).toEqual(["Duplicates", "Music videos"]);
    expect(screen.queryByRole("button", { name: /Resolve metadata/ })).toBeNull();
  });
});

describe("resolve helpers", () => {
  const t = (id: number, more: object = {}) => troubled(id, `song ${id}`, more) as unknown as Troubled;

  it("bunches an album by its first artist, and leaves single songs alone", () => {
    const b = byAlbum([t(1), t(2, { artist: "bleood, m4ri" }), t(3, { artist: "someone" }), t(4, { album: null }), t(5, { album: null })]);
    expect(b.map((x) => [x.album, x.songs.length])).toEqual([
      ["pain", 2],
      [null, 1],
      [null, 1],
      [null, 1],
    ]);
  });

  it("says problems in plain words", () => {
    const by = { source: "soundcloud", artist: "archive", gone_note: null } as const;
    const say = (kind: "gone" | "date" | "reupload", detail = "") => problemText({ kind, detail }, by);
    expect(say("gone")).toBe("Removed from SoundCloud");
    expect(say("date")).toBe("No release date");
    expect(say("date", "2024")).toBe("Only a year (2024)");
    expect(say("date", "2024-05")).toBe("Only a month (2024-05)");
    expect(say("reupload")).toBe("Uploaded by archive");
    expect(plainFix(t(1))).toBeNull();
    expect([howLong(1), howLong(100), howLong(2000)]).toEqual(["about a minute", "about 6 minutes", "about 2 hours"]);
  });
});
