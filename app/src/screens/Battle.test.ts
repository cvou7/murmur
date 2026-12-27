// battle mode. Starting a battle from a selection or a playlist,
// picking with the mouse and the arrow keys, previews that stay out of the
// play log, the ranking, and suggested ratings that change nothing until
// they're applied.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import Shell from "../components/Shell.svelte";
import { View } from "../lib/view.svelte";
import { albumPreview, coverOf, picksFor, previewStart, trackItem } from "../lib/battle.svelte";
import type { SearchResult } from "../lib/types";

const track = (id: number, title: string, duration = 210) => ({
  id,
  source: "youtube",
  source_id: `v${id}`,
  source_url: `https://music.youtube.com/watch?v=v${id}`,
  title,
  artist: "Otuka",
  file_path: `E:/x/${id}.opus`,
  format: "opus",
  added_at: "2026-12-03T00:00:00Z",
  album: "LP",
  duration,
  cover_url: null,
});

const TRACKS = [track(1, "Alpha"), track(2, "Bravo"), track(3, "Charlie")];

class FakeEventSource {
  static CLOSED = 2;
  readyState = 1;
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  constructor(public url: string) {}
  addEventListener() {}
  close() {}
}

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

/** A tiny stand-in for the backend's battle module. */
interface FakeBattle {
  id: number;
  kind: string;
  title: string;
  source: string;
  items: unknown[];
  votes: { a: number; b: number; winner: number | null }[];
  finished: boolean;
}
let battle: FakeBattle | null = null;
let openOne: unknown = null;
let calls: { method: string; url: string; body: unknown }[] = [];

function viewOf(b: FakeBattle) {
  const n = b.items.length;
  const met = new Set(b.votes.map((v) => `${Math.min(v.a, v.b)}-${Math.max(v.a, v.b)}`));
  let pair: [number, number] | null = null;
  for (let i = 0; i < n && !pair; i++)
    for (let j = i + 1; j < n && !pair; j++) if (!met.has(`${i}-${j}`)) pair = [i, j];
  const wins = Array(n).fill(0);
  const losses = Array(n).fill(0);
  for (const v of b.votes) {
    if (v.winner == null) continue;
    wins[v.winner]++;
    losses[v.winner === v.a ? v.b : v.a]++;
  }
  const ranking = [...Array(n).keys()]
    .map((index) => ({ index, strength: wins[index] - losses[index], wins: wins[index], losses: losses[index] }))
    .sort((x, y) => y.strength - x.strength || x.index - y.index);
  return {
    ...b,
    picks: b.votes.filter((v) => v.winner != null).length,
    skips: b.votes.filter((v) => v.winner == null).length,
    target: picksFor(n),
    pair,
    ranking,
  };
}

beforeEach(() => {
  localStorage.clear();
  calls = [];
  battle = null;
  openOne = null;
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal("ResizeObserver", FakeResizeObserver);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      const sent = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, url, body: sent });
      let body: unknown = { tracks: TRACKS, total: TRACKS.length };
      const m = url.match(/\/api\/battle\/(\d+)(\/\w+)?$/);
      if (url.includes("/api/playback/state"))
        body = { current: null, index: null, position: 0, duration: null, playing: false, loading: false, starting: false, volume: 80, muted: false, shuffle: false, repeat: "off", has_next: false, queue_length: 0, queue_version: 1, error: null, queue: [] };
      else if (url.includes("/api/playback/plays/counts")) body = { counts: {} };
      else if (url.includes("/api/playback/")) return new Response(null, { status: 204 });
      else if (url.endsWith("/api/ratings") && method === "GET")
        body = { ratings: [{ track_id: 1, rating: 7.0, counts: true }] };
      else if (url.endsWith("/api/ratings/each"))
        body = { ratings: sent.ratings.map((r: { track_id: number; rating: number }) => ({ ...r, counts: true })) };
      else if (url.includes("/api/battle/open")) body = { battle: openOne };
      else if (url.endsWith("/api/battle") && method === "POST") {
        battle = { id: 5, ...sent, votes: [], finished: false };
        return new Response(JSON.stringify({ battle: viewOf(battle!) }), { status: 201 });
      } else if (m && battle) {
        const what = m[2];
        if (what === "/pick") battle.votes.push(sent);
        else if (what === "/undo") battle.votes.pop();
        else if (what === "/finish") battle.finished = true;
        else if (what === "/suggest") {
          const order = viewOf(battle).ranking.map((r) => r.index);
          const ratings = battle.items.map((_, i) => 9 - order.indexOf(i));
          return new Response(JSON.stringify({ ratings }), { status: 200 });
        }
        body = { battle: viewOf(battle) };
      } else if (/\/api\/playlists\/\d+$/.test(url))
        body = { id: 4, name: "Night", entries: TRACKS.map((t) => ({ id: t.id, track: t })) };
      else if (url.includes("/api/playlists"))
        body = { playlists: [{ id: 4, name: "Night", description: null, track_count: 3, covers: [], folder_id: null }], folders: [] };
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const ALL = ["playback", "playlists", "ratings", "battle"];

function onSongs() {
  const v = new View();
  v.go("songs");
  return v;
}

const rowOf = async (title: string) => (await screen.findByText(title)).closest<HTMLElement>('[role="listitem"]')!;
const posts = (end: string) => calls.filter((c) => c.method === "POST" && c.url.endsWith(end));

async function battleTwo() {
  render(Shell, { view: onSongs(), modules: ALL });
  await fireEvent.click(await rowOf("Alpha"));
  await fireEvent.click(await rowOf("Bravo"), { ctrlKey: true });
  await fireEvent.contextMenu(await rowOf("Bravo"));
  const menu = await screen.findByRole("menu");
  await fireEvent.click(within(menu).getByRole("menuitem", { name: "Battle" }));
  const dialog = await screen.findByRole("dialog", { name: "2 songs" });
  expect(dialog.textContent).toContain("2 songs · about 1 picks");
  await fireEvent.click(within(dialog).getByRole("button", { name: "Start" }));
  await screen.findByRole("button", { name: "Pick Alpha" });
}

describe("battle helpers", () => {
  it("counts picks like the backend: about n·log2(n)/2", () => {
    expect([0, 1, 2, 3, 4, 12, 50].map(picksFor)).toEqual([0, 0, 1, 3, 4, 22, 142]);
  });

  it("starts previews a third of the way in, with 20 seconds left at least", () => {
    expect(previewStart(210)).toBe(70);
    expect(previewStart(25)).toBe(5);
    expect(previewStart(10)).toBe(0);
    expect(previewStart(null)).toBe(0);
  });

  it("plays an album's best-rated song, else the first that isn't an intro", () => {
    const t = (title: string, id: number | null = null) =>
      ({ url: `https://x/${title}`, title, library: id == null ? null : { track_id: id, downloaded: true } }) as SearchResult;
    const tracks = [t("Intro"), t("Song A"), t("Song B", 2), t("Song C", 3)];
    const none = () => null;
    expect(albumPreview(tracks, none)?.title).toBe("Song A");
    expect(albumPreview(tracks, none, 1)?.title).toBe("Song B");
    expect(albumPreview(tracks, none, 3)?.title).toBe("Intro");
    const rated = (id: number | null) => (id === 3 ? 8 : id === 2 ? 6 : null);
    expect(albumPreview(tracks, rated)?.title).toBe("Song C");
    expect(albumPreview(tracks, rated, 1)?.title).toBe("Song B");
  });
});

describe("battle covers", () => {
  it("a library song shows its one cover (trackArt), a site's song its picture there", () => {
    expect(coverOf(trackItem(track(1, "Alpha")))).toEqual({ trackId: 1, src: null });
    // Streaming or file gone: still the song's own cover, which the backend
    // resolves to the site's art.
    const streaming = { ...track(2, "Bravo"), file_path: null, cover_url: "https://i.ytimg.com/b.jpg" };
    expect(coverOf(trackItem(streaming))).toEqual({ trackId: 2, src: null });
    expect(coverOf({ ...trackItem(streaming), track_id: null }).src).toContain("/api/tracks/2/cover");
  });
});

describe("a battle", () => {
  it("starts from a selection, plays a preview that isn't logged, and picks with a click", async () => {
    await battleTwo();
    expect(posts("/api/battle")[0].body).toMatchObject({
      kind: "songs",
      title: "2 songs",
      items: [
        { kind: "song", title: "Alpha", track_id: 1, spec: { track_id: 1 } },
        { kind: "song", title: "Bravo", track_id: 2, spec: { track_id: 2 } },
      ],
    });
    await waitFor(() =>
      expect(posts("/api/playback/play").at(-1)?.body).toEqual({
        items: [{ track_id: 1 }],
        start: 0,
        at: 70,
        preview: true,
      }),
    );
    await fireEvent.click(screen.getByRole("button", { name: "Pick Bravo" }));
    await waitFor(() => expect(posts("/pick")[0]?.body).toEqual({ a: 0, b: 1, winner: 1 }));
    // One pick settles two songs: the ranking shows.
    expect(await screen.findByText(/every pair met/i)).toBeTruthy();
  });

  it("picks with the arrow keys, skips with ↓, and Ctrl+Z takes a pick back", async () => {
    render(Shell, { view: onSongs(), modules: ALL });
    for (const [t, ctrl] of [["Alpha", false], ["Bravo", true], ["Charlie", true]] as const)
      await fireEvent.click(await rowOf(t), { ctrlKey: ctrl });
    await fireEvent.contextMenu(await rowOf("Charlie"));
    await fireEvent.click(within(await screen.findByRole("menu")).getByRole("menuitem", { name: "Battle" }));
    await fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Start" }));
    await screen.findByRole("button", { name: "Pick Alpha" });

    await fireEvent.keyDown(window, { key: "ArrowLeft" });
    await waitFor(() => expect(posts("/pick")[0]?.body).toEqual({ a: 0, b: 1, winner: 0 }));
    await screen.findByRole("button", { name: "Pick Charlie" });
    await fireEvent.keyDown(window, { key: "ArrowDown" });
    await waitFor(() => expect(posts("/pick")[1]?.body).toEqual({ a: 0, b: 2, winner: null }));
    await screen.findByRole("button", { name: "Pick Bravo" });
    await fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    await waitFor(() => expect(posts("/undo").length).toBe(1));
    await screen.findByRole("button", { name: "Pick Charlie" });
    // The arrows pick here; they don't seek the player.
    expect(posts("/api/playback/seek")).toEqual([]);
  });

  it("suggests ratings and applies only the ticked ones, together", async () => {
    await battleTwo();
    await fireEvent.click(screen.getByRole("button", { name: "Pick Bravo" }));
    await screen.findByText(/every pair met/i);
    // Bravo won: 9.0; Alpha (rated 7.0 already) is left alone unless ticked.
    const apply = await screen.findByRole("button", { name: "Apply 1 rating" });
    expect(posts("/suggest")[0].body).toEqual({ anchors: [{ index: 0, rating: 7 }] });
    expect(posts("/api/ratings/each")).toEqual([]);
    await fireEvent.click(apply);
    await waitFor(() =>
      expect(posts("/api/ratings/each")[0]?.body).toEqual({ ratings: [{ track_id: 2, rating: 9 }] }),
    );
  });

  it("Done finishes it and goes back", async () => {
    await battleTwo();
    await fireEvent.click(screen.getByRole("button", { name: "Pick Alpha" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Done" }));
    await waitFor(() => expect(posts("/finish").length).toBe(1));
    expect(await screen.findByText("Charlie")).toBeTruthy();
  });

  it("offers to pick up an unfinished battle from the same playlist", async () => {
    openOne = { id: 9, kind: "songs", title: "Night", source: "playlist:4", items: 3, picks: 1, target: 3, finished: false };
    render(Shell, { view: onSongs(), modules: ALL });
    const row = (await screen.findAllByText("Night"))[0].closest("button")!;
    await fireEvent.contextMenu(row);
    await fireEvent.click(within(await screen.findByRole("menu")).getByRole("menuitem", { name: "Battle" }));
    const dialog = await screen.findByRole("dialog", { name: "Night" });
    expect(dialog.textContent).toContain("1 of about 3 picks");
    expect(calls.some((c) => c.url.endsWith("/api/battle/open?source=playlist%3A4"))).toBe(true);
    expect(within(dialog).getByRole("button", { name: "Start over" })).toBeTruthy();
    expect(within(dialog).getByRole("button", { name: "Pick up" })).toBeTruthy();
  });

  it("leaves no trace with the battle module off", async () => {
    render(Shell, { view: onSongs(), modules: ["playback", "playlists", "ratings"] });
    await fireEvent.click(await rowOf("Alpha"));
    await fireEvent.click(await rowOf("Bravo"), { ctrlKey: true });
    await fireEvent.contextMenu(await rowOf("Bravo"));
    const menu = await screen.findByRole("menu");
    expect(within(menu).queryByRole("menuitem", { name: "Battle" })).toBeNull();
  });
});
