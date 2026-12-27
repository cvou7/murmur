import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import Shell from "../components/Shell.svelte";
import { View } from "../lib/view.svelte";

const TRACK = {
  id: 5,
  source: "youtube",
  source_id: "abc",
  source_url: "https://music.youtube.com/watch?v=abc",
  title: "Loose Song",
  artist: "Otuka",
  file_path: null,
  format: null,
  added_at: "2026-12-03T00:00:00Z",
  album: null,
  duration: 200,
  cover_url: null,
};

const FOLDER = { id: 2, name: "internet", parent_id: null, created_at: "" };

const SAVED = {
  id: 7,
  name: "Not in a playlist",
  match_all: true,
  rules: [{ field: "playlists", op: "is", value: 0, scope: { kind: "any" } }],
  sort: "added",
  descending: true,
  limit: null,
  created_at: "",
  updated_at: "",
  track_count: 1,
  problem: null as string | null,
  covers: [{ track_id: 5 }],
  picture: null as number | null,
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
let autos: (typeof SAVED)[] = [];
let preview = { count: 1, duration: 200, tracks: [TRACK] };

beforeEach(() => {
  localStorage.clear();
  calls = [];
  autos = [SAVED];
  preview = { count: 1, duration: 200, tracks: [TRACK] };
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      const sent = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, url, body: sent });
      let body: unknown = { tracks: [TRACK], total: 1 };
      let status = 200;
      const one = /\/api\/autoplaylists\/(\d+)$/.exec(url);
      const found = one ? autos.find((a) => a.id === Number(one[1])) : undefined;
      if (url.endsWith("/api/autoplaylists/preview")) {
        body = preview;
      } else if (url.endsWith("/api/autoplaylists") && method === "POST") {
        const made = { ...SAVED, id: 8, ...sent, track_count: 0, covers: [] };
        autos = [...autos, made];
        body = made;
        status = 201;
      } else if (one && method === "DELETE") {
        autos = autos.filter((a) => a !== found);
        return new Response(null, { status: 204 });
      } else if (one && method === "PUT") {
        autos = autos.map((a) => (a === found ? { ...a, ...sent } : a));
        body = autos.find((a) => a.id === Number(one[1]));
      } else if (one) {
        const songs = found && found.rules.length === 0 ? [] : [TRACK];
        body = found ? { ...found, tracks: songs, duration: songs.length * 200 } : { error: "gone" };
        if (!found) status = 404;
      } else if (url.endsWith("/api/autoplaylists")) {
        body = { auto_playlists: autos };
      } else if (url.endsWith("/api/playlists")) {
        body = { playlists: [], folders: [FOLDER] };
      } else if (url.includes("/api/playback/state")) {
        body = { current: null, index: null, position: 0, duration: null, playing: false, loading: false, starting: false, volume: 80, muted: false, shuffle: false, repeat: "off", has_next: false, queue_length: 0, queue_version: 1, error: null, queue: [] };
      }
      return new Response(JSON.stringify(body), { status });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("auto playlists in the app", () => {
  it("leaves no trace when the module is off", async () => {
    render(Shell, { view: new View(), modules: ["playlists"] });
    await screen.findByRole("button", { name: "New playlist or folder" });
    expect(screen.queryByText(/Not in a playlist/)).toBeNull();
    expect(calls.some((c) => c.url.includes("/api/autoplaylists"))).toBe(false);
    await fireEvent.click(screen.getByRole("button", { name: "New playlist or folder" }));
    expect(screen.queryByRole("menuitem", { name: /auto playlist/i })).toBeNull();
  });

  it("lists them in the panel beside the playlists, with their song count", async () => {
    render(Shell, { view: new View(), modules: ["playlists", "autoplaylists"] });
    const row = await screen.findByRole("button", { name: /Not in a playlist/ });
    expect(within(row).getByText("Auto · 1 song")).toBeTruthy();
  });

  it("has its own section when the playlists module is off", async () => {
    render(Shell, { view: new View(), modules: ["autoplaylists"] });
    expect(await screen.findByRole("button", { name: /Not in a playlist/ })).toBeTruthy();
    expect(screen.getByRole("button", { name: "New auto playlist" })).toBeTruthy();
  });

  it("opens one as a read-only list with its rules in words", async () => {
    render(Shell, { view: new View(), modules: ["playlists", "autoplaylists"] });
    await fireEvent.click(await screen.findByRole("button", { name: /Not in a playlist/ }));
    expect(await screen.findByTitle("Songs where it's in no playlist")).toBeTruthy();
    expect(screen.getByText("Loose Song")).toBeTruthy();
    expect(screen.getByText("Sorted by date added, descending")).toBeTruthy();
    // Nothing to reorder or drop into it.
    expect(screen.queryByRole("button", { name: /Remove from playlist/ })).toBeNull();
  });

  it("can remove a song from the library from its menu, after asking", async () => {
    render(Shell, { view: new View(), modules: ["playlists", "autoplaylists"] });
    await fireEvent.click(await screen.findByRole("button", { name: /Not in a playlist/ }));
    await fireEvent.click(await screen.findByRole("button", { name: "More for Loose Song" }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Remove from library" }));
    expect(await screen.findByRole("alertdialog")).toBeTruthy();
    expect(calls.some((c) => c.method === "DELETE")).toBe(false);
  });

  async function makeOne() {
    await fireEvent.click(await screen.findByRole("button", { name: "New playlist or folder" }));
    await fireEvent.click(screen.getByRole("menuitem", { name: "New auto playlist" }));
    expect(await screen.findByRole("heading", { name: "My auto playlist 1" })).toBeTruthy();
  }

  it("makes a new one at once, and its rules are added from its page", async () => {
    render(Shell, { view: new View(), modules: ["playlists", "autoplaylists"] });
    await makeOne();
    expect(screen.queryByRole("dialog")).toBeNull();
    const post = calls.find((c) => c.method === "POST" && c.url.endsWith("/api/autoplaylists"))!;
    expect(post.body).toMatchObject({ name: "My auto playlist 1", rules: [], limit: null });

    await fireEvent.click(await screen.findByRole("button", { name: "Add rules" }));
    const dialog = await screen.findByRole("region", { name: "Add rules" });
    expect(within(dialog).getByText("Type what to look for")).toBeTruthy();
    expect((within(dialog).getByRole("button", { name: "Save" }) as HTMLButtonElement).disabled).toBe(true);
    await fireEvent.input(within(dialog).getByLabelText("Value"), { target: { value: "otuka" } });
    // The live count asks the backend with the typed rules.
    expect(await within(dialog).findByText("1 song matches")).toBeTruthy();
    await fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(screen.queryByRole("region", { name: "Add rules" })).toBeNull());
    const put = calls.find((c) => c.method === "PUT")!;
    expect(put.url).toMatch(/autoplaylists\/8$/);
    expect(put.body).toMatchObject({ name: "My auto playlist 1", rules: [{ field: "title", op: "contains", value: "otuka" }] });
    expect(await screen.findByTitle("Songs where title contains “otuka”")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Add rules" })).toBeNull();
  });

  it("puts OR inside AND with a group, each row saying how it joins", async () => {
    render(Shell, { view: new View(), modules: ["playlists", "autoplaylists"] });
    await makeOne();
    await fireEvent.click(await screen.findByRole("button", { name: "Add rules" }));
    const dialog = await screen.findByRole("region", { name: "Add rules" });
    await fireEvent.click(within(dialog).getByRole("button", { name: "Add a group" }));
    const group = within(dialog).getByRole("group", { name: "Group 2" });
    expect(within(group).getByRole("button", { name: "Group match: any of these" })).toBeTruthy();
    expect(within(group).getByText("or")).toBeTruthy();
    const values = within(dialog).getAllByLabelText("Value");
    for (const [i, v] of ["x", "a", "b"].entries()) await fireEvent.input(values[i], { target: { value: v } });
    await fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));
    expect(
      await screen.findByTitle("Songs where title contains “x” and (title contains “a” or title contains “b”)"),
    ).toBeTruthy();
  });

  it("opens and closes its rules on the page, from the sentence or the panel", async () => {
    render(Shell, { view: new View(), modules: ["playlists", "autoplaylists"] });
    const row = await screen.findByRole("button", { name: /Not in a playlist/ });
    await fireEvent.contextMenu(row);
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Edit rules" }));
    const card = await screen.findByRole("region", { name: "Edit rules" });
    await fireEvent.keyDown(card, { key: "Escape" });
    expect(screen.queryByRole("region", { name: "Edit rules" })).toBeNull();
    await fireEvent.click(screen.getByTitle("Songs where it's in no playlist"));
    const again = await screen.findByRole("region", { name: "Edit rules" });
    await fireEvent.click(within(again).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("region", { name: "Edit rules" })).toBeNull();
    expect(calls.some((c) => c.method === "PUT")).toBe(false);
  });

  it("renames it from Edit details, keeping its rules", async () => {
    render(Shell, { view: new View(), modules: ["playlists", "autoplaylists"] });
    await fireEvent.click(await screen.findByRole("button", { name: /Not in a playlist/ }));
    const heading = await screen.findByRole("heading", { name: "Not in a playlist" });
    await fireEvent.click(within(heading).getByRole("button"));
    const dialog = await screen.findByRole("dialog", { name: "Edit details" });
    expect(within(dialog).queryByText("Description")).toBeNull();
    await fireEvent.input(within(dialog).getByLabelText("Name"), { target: { value: "Loose ones" } });
    await fireEvent.click(within(dialog).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(calls.some((c) => c.method === "PUT")).toBe(true));
    expect(calls.find((c) => c.method === "PUT")!.body).toMatchObject({ name: "Loose ones", rules: SAVED.rules });
  });

  it("deletes one after asking, leaving the songs alone", async () => {
    render(Shell, { view: new View(), modules: ["playlists", "autoplaylists"] });
    const row = await screen.findByRole("button", { name: /Not in a playlist/ });
    await fireEvent.contextMenu(row);
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Delete auto playlist" }));
    expect(await screen.findByText("Only the rules go. Your songs and playlists are not touched.")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Delete auto playlist" }));
    await waitFor(() => expect(calls.some((c) => c.method === "DELETE" && c.url.endsWith("/api/autoplaylists/7"))).toBe(true));
    await waitFor(() => expect(screen.queryByRole("button", { name: /Not in a playlist/ })).toBeNull());
  });

  it("shows why one can't be worked out", async () => {
    autos = [{ ...SAVED, track_count: null as unknown as number, problem: "ratings are off" }];
    render(Shell, { view: new View(), modules: ["autoplaylists"] });
    const row = await screen.findByRole("button", { name: /Not in a playlist/ });
    expect(within(row).getByText("Can't be worked out")).toBeTruthy();
  });
});
