import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import Shell from "./Shell.svelte";
import { View } from "../lib/view.svelte";
import { artistsForBox, changesOf, formOf, sharedForm, type TagSong } from "../lib/tageditor.svelte";

let events: Record<string, (e: { data: string }) => void> = {};
class FakeEventSource {
  static CLOSED = 2;
  readyState = 1;
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  addEventListener(name: string, f: (e: { data: string }) => void) {
    events[name] = f;
  }
  close() {}
}

const URL_ = "https://www.youtube.com/watch?v=abcdefghijk";
const track = (id: number, title: string, source = "local") => ({
  id,
  source,
  source_id: null,
  source_url: source === "local" ? null : URL_,
  title,
  artist: "Tyler, the Creator, Frank Ocean",
  file_path: source === "local" ? `C:\\Music\\${title}.mp3` : null,
  format: null,
  added_at: "2026-12-05T00:00:00Z",
  album: "Album",
  duration: 142,
  cover_url: null,
});

const song = (over: Partial<TagSong> = {}): TagSong => ({
  track_id: 7,
  title: "Song seven",
  artist: "Tyler, the Creator, Frank Ocean",
  album: "Album",
  released: "2017",
  source: "local",
  url: null,
  path: "C:\\Music\\Song seven.mp3",
  state: "file",
  tags: { title: "song 7", artist: "Tyler, the Creator; Frank Ocean", album: "Album", date: "2017", genre: "Rap", track: "3", track_total: "12" },
  problem: null,
  last_edit: null,
  ...over,
});

let calls: { method: string; url: string; body: any }[] = [];
let songs: TagSong[] = [];
let tracks: unknown[] = [];

beforeEach(() => {
  localStorage.clear();
  calls = [];
  events = {};
  songs = [song()];
  tracks = [track(7, "Song seven")];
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
      if (url.includes("/api/tag_editor/songs")) body = { songs };
      else if (url.includes("/api/tag_editor/save")) body = { batch: "t1-1", saved: songs.map((s) => s.track_id), failed: [] };
      else if (url.includes("/undo")) body = { undone: [7], failed: [] };
      else if (url.includes("/api/downloads/settings")) body = { on_add: "ask" };
      else if (url.includes("/api/downloads/jobs")) body = { jobs: [] };
      else if (url.endsWith("/api/downloads")) body = { result: "queued", job: { url: URL_, status: "queued", title: "Stream" } };
      else if (url.includes("/lookup"))
        body = {
          lookup_id: 1,
          track_id: 7,
          current: { title: "Song seven", artist: "A", album: null, kind: null, released: null, duration: 100, chosen_cover: null },
          picked: null,
          candidates: [],
          problems: [],
          file: "none",
          album_songs: 1,
          asked: false,
        };
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

async function open(modules = ["library", "tag_editor"], title = "Song seven") {
  render(Shell, { props: { view: new View(), modules } });
  const row = (await screen.findByText(title)).closest<HTMLElement>('[role="listitem"], li')!;
  await fireEvent.contextMenu(row);
  const menu = await screen.findByRole("menu");
  await fireEvent.click(within(menu).getByText("Edit tags…"));
  return screen.findByRole("dialog");
}
const saved = () => calls.find((c) => c.url.includes("/tag_editor/save"))?.body;

describe("edit tags", () => {
  it("leaves no trace while the module is off", async () => {
    render(Shell, { props: { view: new View(), modules: ["library"] } });
    await fireEvent.contextMenu((await screen.findByText("Song seven")).closest<HTMLElement>('[role="listitem"], li')!);
    expect(within(await screen.findByRole("menu")).queryByText("Edit tags…")).toBeNull();
  });

  it("shows what the file says where it differs, saves the difference and offers Undo", async () => {
    const d = await open();
    const title = (await within(d).findByLabelText("Title")) as HTMLInputElement;
    expect(title.value).toBe("Song seven");
    within(d).getByText("The file says: song 7");
    expect((within(d).getByLabelText("Artists") as HTMLInputElement).value).toBe("Tyler, the Creator; Frank Ocean");
    await fireEvent.input(within(d).getByLabelText("Genres"), { target: { value: "" } });
    await fireEvent.input(within(d).getByLabelText("Disc"), { target: { value: "1" } });
    within(d).getByText(/Save changes the title, disc, genres in the song's file/);
    await fireEvent.click(within(d).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(saved()).toEqual({ track_ids: [7], changes: { title: "Song seven", disc: "1", genre: null } });
    await screen.findByText("Edited tags of Song seven");
    await fireEvent.click(screen.getByRole("button", { name: /^Undo/ }));
    await waitFor(() => expect(calls.some((c) => c.url.includes("/tag_editor/batch/t1-1/undo"))).toBe(true));
  });

  it("opens a song from a site locked, until Edit anyway", async () => {
    songs = [song({ source: "youtube", url: URL_ })];
    const d = await open();
    expect(((await within(d).findByLabelText("Title")) as HTMLInputElement).disabled).toBe(true);
    within(d).getByText(/come from YouTube, and are meant to match it/);
    expect(within(d).queryByText("Look up metadata…")).toBeNull();
    expect((within(d).getByRole("button", { name: "Save" }) as HTMLButtonElement).disabled).toBe(true);
    await fireEvent.click(within(d).getByText("Edit anyway"));
    expect((within(d).getByLabelText("Title") as HTMLInputElement).disabled).toBe(false);
  });

  it("offers a download first for a streaming song, and opens when it's done", async () => {
    tracks = [track(7, "Song seven", "youtube")];
    songs = [song({ source: "youtube", url: URL_, state: "streaming", tags: null, path: null })];
    const d = await open(["library", "tag_editor", "downloads"]);
    await fireEvent.click(await within(d).findByRole("button", { name: "Download first" }));
    await within(d).findByText(/Downloading/);
    songs = [song({ source: "youtube", url: URL_ })];
    events.job({ data: JSON.stringify({ url: URL_, status: "done", progress: 1, error: null, title: "Song seven" }) });
    expect(((await within(d).findByLabelText("Title")) as HTMLInputElement).disabled).toBe(false);
  });

  it("sends typing details in to Look up metadata's own boxes", async () => {
    tracks = [track(7, "Song seven", "youtube")];
    songs = [song({ source: "youtube", url: URL_, state: "streaming", tags: null, path: null })];
    const d = await open(["library", "tag_editor", "metadata"]);
    expect(within(d).queryByRole("button", { name: "Download first" })).toBeNull();
    await fireEvent.click(await within(d).findByRole("button", { name: "Type it in…" }));
    await screen.findByText("Edited by you");
    expect((screen.getByLabelText("Title") as HTMLInputElement).value).toBe("Song seven");
  });
});

describe("tag forms", () => {
  it("keeps the file's artist names whole", () => {
    expect(artistsForBox("Tyler, the Creator, Frank Ocean", "Tyler, the Creator")).toBe("Tyler, the Creator; Frank Ocean");
    expect(artistsForBox("A, B", undefined)).toBe("A; B");
    expect(artistsForBox(null, "A; B")).toBe("A; B");
  });

  it("writes only the changed boxes for several songs", () => {
    const two = [song(), song({ track_id: 8, title: "Eight", released: "2018" })];
    const { form, mixed } = sharedForm(two);
    expect(form.album).toBe("Album");
    expect([...mixed]).toEqual(["date"]);
    expect(changesOf(two, form, { ...form })).toEqual({});
    expect(changesOf(two, form, { ...form, date: "2019", genre: "" })).toEqual({ date: "2019", genre: null });
  });

  it("sends nothing when the file already says what Murmur shows", () => {
    const s = song({ title: "song 7" });
    expect(changesOf([s], formOf(s), formOf(s))).toEqual({});
  });
});
