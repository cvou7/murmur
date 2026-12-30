import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, within, render, screen, waitFor } from "@testing-library/svelte";
import Shell from "./Shell.svelte";
import { View } from "../lib/view.svelte";

const TRACK = {
  id: 7,
  source: "youtube",
  source_id: "abcdefghijk",
  source_url: null,
  title: "A song",
  artist: "Someone",
  file_path: "C:/music/a.opus",
  format: "opus",
  added_at: "2026-12-01T00:00:00Z",
};

const PLAYER_STATE = {
  current: { uid: 1, kind: "track", track_id: 7, title: "A song", artist: "Someone", duration: 200, cover_url: null },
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
  queue: [{ uid: 1, kind: "track", track_id: 7, title: "A song", artist: "Someone", duration: 200, cover_url: null }],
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

beforeEach(() => {
  localStorage.clear();
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL) => {
      const u = String(input);
      const body = u.includes("/api/playback/state")
        ? PLAYER_STATE
        : u.includes("/api/playback/waveform")
          ? { status: "computing" }
          : { tracks: [TRACK], total: 1 };
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("shell", () => {
  it("goes back and forward with Alt and the arrows", async () => {
    const view = new View();
    render(Shell, { view, modules: ["downloads"] });
    const back = vi.spyOn(view, "back");
    const forward = vi.spyOn(view, "forward");
    await fireEvent.keyDown(window, { key: "ArrowLeft", altKey: true });
    await fireEvent.keyDown(window, { key: "ArrowRight", altKey: true });
    expect(back).toHaveBeenCalledTimes(1);
    expect(forward).toHaveBeenCalledTimes(1);
  });

  it("leaves no trace of downloads when the module is off", () => {
    const { container } = render(Shell, { view: new View(), modules: [] });
    expect(screen.queryByText("Downloads")).toBeNull();
    expect(container.textContent?.toLowerCase()).not.toContain("download");
    expect(screen.getByRole("button", { name: "Songs" })).toBeTruthy();
  });

  it("has Downloads in the top bar when the module is on", async () => {
    render(Shell, { view: new View(), modules: ["downloads"] });
    // Once: the screens are no longer listed in the library panel too.
    expect(screen.getAllByRole("button", { name: "Downloads" })).toHaveLength(1);
    expect(screen.queryByRole("button", { name: "Other views" })).toBeNull();
  });

  it("leaves no trace of playback when the module is off", async () => {
    const { container } = render(Shell, { view: new View(), modules: ["downloads"] });
    await screen.findByText("A song");
    expect(container.querySelector("footer")).toBeNull();
    expect(screen.queryByLabelText(/now playing/i)).toBeNull();
    expect(screen.queryByLabelText(/queue/i)).toBeNull();
    expect(screen.queryByRole("button", { name: /^more/i })).toBeNull();
    expect(screen.queryByRole("button", { name: "Play" })).toBeNull();
  });

  it("shows the player bar, now playing and song actions when playback is on", async () => {
    const { container } = render(Shell, { view: new View(), modules: ["playback"] });
    expect(container.querySelector("footer")).not.toBeNull();
    expect(screen.getByRole("button", { name: "Play" })).toBeTruthy();
    expect(screen.getByRole("slider", { name: "Seek" })).toBeTruthy();
    expect(await screen.findByLabelText("Now playing")).toBeTruthy();
    await screen.findByRole("button", { name: "More for A song" });
    // The playing song's row is marked.
    await waitFor(() => expect(container.querySelector('[aria-current="true"]')?.textContent).toContain("A song"));
  });

  it("keeps the now-playing panel hidden after a restart", async () => {
    const v = new View();
    v.setNowPlaying(false);
    render(Shell, { view: new View(), modules: ["playback"] });
    expect(screen.queryByRole("complementary", { name: "Now playing" })).toBeNull();
  });

  it("shows the full-width waveform with playback, and remembers turning it off", async () => {
    const view = new View();
    render(Shell, { view, modules: ["playback"] });
    expect(screen.getByRole("slider", { name: "Seek (waveform)" })).toBeTruthy();
    // The player bar's own seek bar stays, plain, so the song isn't drawn twice.
    expect(screen.getByRole("slider", { name: "Seek" })).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Full-width waveform" }));
    expect(screen.queryByRole("slider", { name: "Seek (waveform)" })).toBeNull();
    expect(new View().wideWaveform).toBe(false);
  });

  it("loads a playing stream's waveform by its link", async () => {
    const url = "https://soundcloud.com/someone/a-song";
    const stream = { uid: 1, kind: "stream", url, title: "A song", artist: "Someone", duration: 200, cover_url: null };
    const state = { ...PLAYER_STATE, current: stream, queue: [stream] };
    const fetch = vi.fn(async (input: RequestInfo | URL) => {
      const u = String(input);
      const body = u.includes("/api/playback/state")
        ? state
        : u.includes("/api/playback/waveform")
          ? { track_id: 0, url, duration: 200, loudness: -7, peaks: [10, 200, 90] }
          : { tracks: [TRACK], total: 1 };
      return new Response(JSON.stringify(body), { status: 200 });
    });
    vi.stubGlobal("fetch", fetch);
    render(Shell, { view: new View(), modules: ["playback"] });
    await waitFor(() =>
      expect(fetch.mock.calls.map((c) => String(c[0]))).toContain(
        `/api/playback/waveform/stream?url=${encodeURIComponent(url)}`,
      ),
    );
  });

  it("shows loading icons while a stream starts and its waveform is made", async () => {
    const url = "https://soundcloud.com/someone/a-song";
    const stream = { uid: 1, kind: "stream", url, title: "A song", artist: "Someone", duration: 200, cover_url: null };
    const state = { ...PLAYER_STATE, current: stream, queue: [stream], position: 0, starting: true, loading: true };
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL) => {
        const u = String(input);
        if (u.includes("/api/playback/waveform")) return new Response(JSON.stringify({ status: "pending" }), { status: 202 });
        const body = u.includes("/api/playback/state") ? state : { tracks: [TRACK], total: 1 };
        return new Response(JSON.stringify(body), { status: 200 });
      }),
    );
    render(Shell, { view: new View(), modules: ["playback"] });
    // The full-width waveform: a loading icon, not a bar.
    expect(await screen.findByRole("status", { name: "Loading the waveform" })).toBeTruthy();
    // The player bar's seek bar: loading, not a position.
    expect(screen.getByRole("status", { name: "Loading the song" })).toBeTruthy();
  });

  for (const [status, what] of [
    [409, "a retry"],
    [410, "that it's protected"],
  ] as const) {
    it(`never shows a plain bar for a stream's waveform; ${status} offers ${what}`, async () => {
      const url = "https://soundcloud.com/someone/a-song";
      const stream = { uid: 1, kind: "stream", url, title: "A song", artist: "Someone", duration: 200, cover_url: null };
      const state = { ...PLAYER_STATE, current: stream, queue: [stream], position: 3, starting: false };
      vi.stubGlobal(
        "fetch",
        vi.fn(async (input: RequestInfo | URL) => {
          const u = String(input);
          if (u.includes("/api/playback/waveform")) return new Response(JSON.stringify({ error: "no" }), { status });
          const body = u.includes("/api/playback/state") ? state : { tracks: [TRACK], total: 1 };
          return new Response(JSON.stringify(body), { status: 200 });
        }),
      );
      render(Shell, { view: new View(), modules: ["playback"] });
      if (status === 409) expect(await screen.findByRole("button", { name: /Retry waveform/ })).toBeTruthy();
      else expect(await screen.findByText(/Protected song/)).toBeTruthy();
      const wave = screen.getByRole("slider", { name: "Seek (waveform)" });
      expect(wave.getAttribute("data-shape")).toBe("none");
    });
  }

  it("adds the playing song to a playlist from the player bar", async () => {
    const posted: { url: string; body: unknown }[] = [];
    const gym = { id: 3, name: "Gym", description: null, folder_id: null, track_count: 0, downloaded_count: 0, duration: 0, covers: [] };
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const u = String(input);
        if (init?.method === "POST") {
          posted.push({ url: u, body: JSON.parse(String(init.body)) });
          return new Response(JSON.stringify({ added: 1, already: 0, playlist: { ...gym, track_count: 1 } }), { status: 200 });
        }
        const body = u.includes("/api/playback/state")
          ? PLAYER_STATE
          : u.includes("/api/playlists")
            ? { playlists: [gym], folders: [] }
            : u.includes("/api/playback/waveform")
              ? { status: "computing" }
              : u.endsWith("/api/tracks/7")
                ? TRACK
                : { tracks: [TRACK], total: 1 };
        return new Response(JSON.stringify(body), { status: 200 });
      }),
    );
    const { container } = render(Shell, { view: new View(), modules: ["playback", "playlists"] });
    await screen.findByText("Gym");
    const footer = container.querySelector("footer")!;
    const more = await waitFor(() => footer.querySelector<HTMLButtonElement>('button[aria-label="More for the playing song"]')!);
    await fireEvent.click(more);
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Add to playlist" }));
    const item = await screen.findByRole("menuitemcheckbox", { name: "Gym" });
    await fireEvent.click(item);
    await waitFor(() => expect(posted).toEqual([{ url: "/api/playlists/3/tracks", body: { track_ids: [7] } }]));

    // The menu stays open for more playlists; Escape closes it.
    await fireEvent.keyDown(window, { key: "Escape" });
    await fireEvent.contextMenu(within(footer).getByRole("button", { name: "Next" }));
    await fireEvent.contextMenu(within(footer).getByRole("slider", { name: "Seek" }));
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.queryByRole("menu")).toBeNull();
    await fireEvent.contextMenu(footer.querySelector(".right")!);
    expect(await screen.findByRole("menuitem", { name: "Add to queue" })).toBeTruthy();
  });

  it("has no full-width waveform or its switch without playback", () => {
    render(Shell, { view: new View(), modules: ["downloads"] });
    expect(screen.queryByRole("slider", { name: "Seek (waveform)" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Full-width waveform" })).toBeNull();
  });

  it("plays a playlist double-clicked in the panel in its page's sort", async () => {
    const posted: { url: string; body: unknown }[] = [];
    const gym = { id: 3, name: "Gym", description: null, folder_id: null, track_count: 3, downloaded_count: 3, duration: 600, covers: [] };
    const entries = ["Cello", "Alto", "Bass"].map((title, i) => ({
      entry_id: i + 1,
      position: i,
      added_at: "2026-12-01T00:00:00Z",
      track: { ...TRACK, id: i + 1, title },
    }));
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const u = String(input);
        if (init?.method === "POST") {
          posted.push({ url: u, body: init.body ? JSON.parse(String(init.body)) : null });
          return new Response(null, { status: 204 });
        }
        const body = u.includes("/api/playback/state")
          ? PLAYER_STATE
          : u.match(/\/api\/playlists\/3/)
            ? { ...gym, entries }
            : u.includes("/api/playlists")
              ? { playlists: [gym], folders: [] }
              : u.includes("/api/playback/waveform")
                ? { status: "computing" }
                : { tracks: [], total: 0 };
        return new Response(JSON.stringify(body), { status: 200 });
      }),
    );
    const view = new View();
    view.setSort("playlist:3", { key: "title", desc: false });
    render(Shell, { view, modules: ["playback", "playlists"] });
    await fireEvent.dblClick((await screen.findByText("Gym")).closest("button")!);
    await waitFor(() => expect(posted.find((p) => p.url.endsWith("/play"))?.body).toMatchObject({ items: [{ track_id: 2 }, { track_id: 3 }, { track_id: 1 }], start: 0 }));

    // The button on its cover does the same, without opening the page.
    posted.length = 0;
    await fireEvent.click(screen.getByRole("button", { name: "Play Gym in the library" }));
    await waitFor(() => expect(posted.find((p) => p.url.endsWith("/play"))?.body).toMatchObject({ items: [{ track_id: 2 }, { track_id: 3 }, { track_id: 1 }], start: 0 }));
    expect(view.screen).not.toBe("playlist");
  });

  it("shows pause on the cover of the playlist that's playing", async () => {
    const posted: string[] = [];
    const gym = { id: 3, name: "Gym", description: null, folder_id: null, track_count: 1, downloaded_count: 1, duration: 200, covers: [] };
    const state = { ...PLAYER_STATE, playing: true, from: { screen: "playlist", playlist: { id: 3, name: "Gym" } } };
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const u = String(input);
        if (init?.method === "POST") {
          posted.push(u);
          return new Response(null, { status: 204 });
        }
        const body = u.includes("/api/playback/state")
          ? state
          : u.includes("/api/playlists")
            ? { playlists: [gym], folders: [] }
            : u.includes("/api/playback/waveform")
              ? { status: "computing" }
              : { tracks: [], total: 0 };
        return new Response(JSON.stringify(body), { status: 200 });
      }),
    );
    render(Shell, { view: new View(), modules: ["playback", "playlists"] });
    await fireEvent.click(await screen.findByRole("button", { name: "Pause Gym in the library" }));
    await waitFor(() => expect(posted.some((u) => u.endsWith("/toggle"))).toBe(true));
    expect(posted.some((u) => u.endsWith("/play"))).toBe(false);
    // Paused, the same button goes on where it was.
    await fireEvent.click(await screen.findByRole("button", { name: "Play Gym in the library" }));
    await waitFor(() => expect(posted.filter((u) => u.endsWith("/toggle"))).toHaveLength(2));
    expect(posted.some((u) => u.endsWith("/play"))).toBe(false);
  });

  it("sends where a song is played from, and locates it there from the More menu", async () => {
    const posted: { url: string; body: unknown }[] = [];
    const gym = { id: 3, name: "Gym", description: null, folder_id: null, track_count: 1, downloaded_count: 1, duration: 200, covers: [] };
    let state: Record<string, unknown> = { ...PLAYER_STATE, from: { screen: "playlist", playlist: { id: 3, name: "Gym" } } };
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const u = String(input);
        if (init?.method === "POST") {
          posted.push({ url: u, body: init.body ? JSON.parse(String(init.body)) : null });
          if (u.endsWith("/stop-after")) state = { ...state, stop_after: true };
          return new Response(null, { status: 204 });
        }
        const body = u.includes("/api/playback/state")
          ? state
          : u.match(/\/api\/playlists\/3/)
            ? { ...gym, entries: [{ entry_id: 1, position: 0, added_at: "2026-12-01T00:00:00Z", track: TRACK }] }
            : u.includes("/api/playlists")
              ? { playlists: [gym], folders: [] }
              : u.includes("/api/playback/waveform")
                ? { status: "computing" }
                : { tracks: [TRACK], total: 1 };
        return new Response(JSON.stringify(body), { status: 200 });
      }),
    );
    const view = new View();
    const { container } = render(Shell, { view, modules: ["playback", "playlists"] });
    await screen.findByText("Gym");
    // A double-click in Songs plays from Songs.
    const row = await waitFor(() => {
      const r = container.querySelector<HTMLElement>("main [aria-current='true']");
      if (!r) throw new Error("no row");
      return r;
    });
    await fireEvent.dblClick(row);
    await waitFor(() => expect(posted.find((p) => p.url.endsWith("/play"))?.body).toMatchObject({ from: { screen: "songs" } }));

    // Locate: the playlist it was played from opens.
    const footer = container.querySelector("footer")!;
    const more = await waitFor(() => footer.querySelector<HTMLButtonElement>('button[aria-label="More for the playing song"]')!);
    await fireEvent.click(more);
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Locate playing song" }));
    await waitFor(() => expect(view.screen).toBe("playlist"));
    expect(view.playlist?.id).toBe(3);

    // Stop after this song: a switch in the same menu.
    await fireEvent.click(more);
    await fireEvent.click(await screen.findByRole("menuitemcheckbox", { name: "Stop after this song" }));
    await waitFor(() => expect(posted.some((p) => p.url.endsWith("/stop-after") && (p.body as { on: boolean }).on)).toBe(true));
    expect(await screen.findByRole("button", { name: "Stops after this song" })).toBeTruthy();
  });

  it("picks the output device in Settings, and says when the chosen one is gone", async () => {
    const posted: { url: string; body: unknown }[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const u = String(input);
        if (init?.method === "POST") {
          posted.push({ url: u, body: JSON.parse(String(init.body)) });
          return new Response(null, { status: 204 });
        }
        const body = u.includes("/api/playback/devices")
          ? { devices: [{ name: "wasapi/{a}", description: "Headphones" }], chosen: "wasapi/{gone}", missing: true }
          : u.includes("/api/playback/state")
            ? PLAYER_STATE
            : u.includes("/api/playback/waveform")
              ? { status: "computing" }
              : { tracks: [TRACK], total: 1 };
        return new Response(JSON.stringify(body), { status: 200 });
      }),
    );
    const view = new View();
    view.go("settings");
    render(Shell, { view, modules: ["playback"] });
    expect(await screen.findByText(/isn't connected, so the system default is playing/)).toBeTruthy();
    // One compact pick: only the choice shows until it's opened.
    // The chosen one is gone, so the default plays and the button says so.
    const pick = screen.getByRole("button", { name: "Output device: System default" });
    expect(screen.queryByRole("menuitemradio")).toBeNull();
    await fireEvent.click(pick);
    const items = await screen.findAllByRole("menuitemradio");
    expect(items.map((i) => [i.textContent?.trim(), i.getAttribute("aria-checked")])).toEqual([
      ["System default", "true"],
      ["Headphones", "false"],
    ]);
    await fireEvent.click(items[1]);
    await waitFor(() => expect(posted).toEqual([{ url: "/api/playback/device", body: { name: "wasapi/{a}" } }]));
    await waitFor(() => expect(screen.queryByText(/isn.t connected/)).toBeNull());
    expect(screen.getByRole("button", { name: "Output device: Headphones" })).toBeTruthy();
  });

  it("has no output device without playback", async () => {
    const view = new View();
    view.go("settings");
    render(Shell, { view, modules: ["downloads"] });
    await screen.findByRole("heading", { name: "Settings" });
    expect(screen.queryByText("Output device")).toBeNull();
  });
});
