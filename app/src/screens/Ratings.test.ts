// play counts and ratings in lists, the player bar's rating and
// the R key, rating from the song menu, and album and artist scores.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import Shell from "../components/Shell.svelte";
import { View } from "../lib/view.svelte";
import { formatRating, nudge, parseRating, scoreText } from "../lib/ratings.svelte";
import { isReversed, sortBy, startSort } from "../lib/find";
import { keyAction } from "../lib/keys";

const track = (id: number, title: string, duration = 200) => ({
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

const playerState = (current: unknown) => ({
  current,
  index: current ? 0 : null,
  position: 0,
  duration: 200,
  playing: !!current,
  loading: false,
  starting: false,
  volume: 80,
  muted: false,
  shuffle: false,
  repeat: "off",
  has_next: false,
  queue_length: current ? 1 : 0,
  queue_version: 1,
  error: null,
  queue: current ? [current] : [],
});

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

class FakeResizeObserver {
  observe() {}
  unobserve() {}
  disconnect() {}
}

let calls: { method: string; url: string; body: unknown }[] = [];
let current: unknown = null;
let counts: Record<string, number> = { "1": 3, "3": 12 };

beforeEach(() => {
  localStorage.clear();
  calls = [];
  current = null;
  counts = { "1": 3, "3": 12 };
  FakeEventSource.all = [];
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
      if (url.includes("/api/playback/state")) body = playerState(current);
      else if (url.includes("/api/playback/plays/counts")) body = { counts };
      else if (url.endsWith("/api/ratings") && method === "GET")
        body = { ratings: [{ track_id: 1, rating: 7.4, counts: true }] };
      else if (url.endsWith("/api/ratings") && method === "POST")
        body = {
          ratings: sent.track_ids.map((id: number) => ({
            track_id: id,
            rating: "rating" in sent ? sent.rating : id === 1 ? 7.4 : null,
            counts: sent.counts ?? true,
          })),
        };
      else if (/\/api\/tracks\/\d+$/.test(url)) body = TRACKS.find((t) => url.endsWith(`/api/tracks/${t.id}`));
      else if (url.includes("/api/search/release"))
        body = {
          site: "youtube",
          id: "MPREb_lp",
          title: "LP",
          kind: "album",
          year: 2024,
          artist: "Otuka",
          artist_page: null,
          cover_url: "https://x/lp.jpg",
          tracks: [],
          track_count: 0,
          link: "",
        };
      else if (url.includes("/api/playlists")) body = { playlists: [], folders: [] };
      else if (url.endsWith("/api/later") && method === "GET") body = { items: [], pick: null };
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const ALL = ["playback", "playlists", "ratings"];

function onSongs() {
  const v = new View();
  v.go("songs");
  return v;
}

const rowOf = async (title: string) => (await screen.findByText(title)).closest<HTMLElement>('[role="listitem"]')!;
const ratingPosts = () => calls.filter((c) => c.method === "POST" && c.url.endsWith("/api/ratings"));

describe("rating helpers", () => {
  it("reads what's typed: a point or a comma, 0 to 10, one decimal; empty clears", () => {
    expect(parseRating("7.4")).toBe(7.4);
    expect(parseRating(" 7,4 ")).toBe(7.4);
    expect(parseRating("10")).toBe(10);
    expect(parseRating("0")).toBe(null);
    expect(parseRating("0.0")).toBe(null);
    expect(parseRating("8.25")).toBe(8.3);
    expect(parseRating(".5")).toBe(0.5);
    expect(parseRating("")).toBeNull();
    expect(parseRating("–")).toBeNull();
    expect(parseRating("11")).toBeUndefined();
    expect(parseRating("-1")).toBeUndefined();
    expect(parseRating("seven")).toBeUndefined();
    expect(parseRating("7.4.1")).toBeUndefined();
  });

  it("nudges by 0.1 within 0 to 10, from 5.0 when unrated", () => {
    expect(nudge(7.4, 1)).toBe(7.5);
    expect(nudge(7.4, -1)).toBe(7.3);
    expect(nudge(10, 1)).toBe(10);
    expect(nudge(null, 1)).toBe(5);
    expect(nudge(null, -1)).toBe(null);
    // No 0.0: below 0.1 is unrated.
    expect(nudge(0.1, -1)).toBe(null);
    expect(nudge(0.5, -10)).toBe(null);
    expect(nudge(0, 1)).toBe(0.1);
  });

  it("shows scores with one decimal, partial until everything is rated", () => {
    expect(formatRating(7)).toBe("7.0");
    expect(scoreText({ score: 7.4, rated: 3, total: 12 })).toBe("7.4 · 3 of 12 rated");
    expect(scoreText({ score: 7.4, rated: 12, total: 12 })).toBe("7.4");
    expect(scoreText({ score: null, rated: 0, total: 12 })).toBeNull();
  });

  it("sorts plays and ratings highest first, unrated last either way", () => {
    const s = startSort("rating");
    expect(s).toEqual({ key: "rating", desc: true });
    expect(isReversed(s)).toBe(false);
    expect(isReversed({ key: "rating", desc: false })).toBe(true);
    // Text sorts still start from A.
    expect(startSort("title")).toEqual({ key: "title", desc: false });
    const items = [
      { title: "a", rating: null },
      { title: "b", rating: 9 },
      { title: "c", rating: 2 },
    ];
    const get = (i: (typeof items)[number]) => ({ ...i, artist: null, album: null, duration: null, added: "" });
    expect(sortBy(items, s, get).map((i) => i.title)).toEqual(["b", "c", "a"]);
    expect(sortBy(items, { key: "rating", desc: false }, get).map((i) => i.title)).toEqual(["c", "b", "a"]);
  });

  it("R opens the rating box, but not with a modifier or while typing", () => {
    const base = { ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, repeat: false, target: document.body };
    expect(keyAction({ ...base, key: "r" })).toBe("rate");
    expect(keyAction({ ...base, key: "r", ctrlKey: true })).toBeNull();
    const input = document.createElement("input");
    expect(keyAction({ ...base, key: "r", target: input })).toBeNull();
  });
});

describe("plays and ratings in lists", () => {
  it("shows Plays and Rating columns, a faint dash when unrated", async () => {
    render(Shell, { view: onSongs(), modules: ALL });
    const alpha = await rowOf("Alpha");
    await waitFor(() => expect(within(alpha).getByRole("button", { name: /Alpha: rated 7.4/ })).toBeTruthy());
    expect(within(alpha).getByText("3")).toBeTruthy();
    const bravo = await rowOf("Bravo");
    expect(within(bravo).getByRole("button", { name: "Rate Bravo" }).textContent?.trim()).toBe("–");
    await fireEvent.click(screen.getByRole("button", { name: /^Sort/ }));
    const menu = await screen.findByRole("menu");
    expect(within(menu).getByRole("menuitemradio", { name: "Plays" })).toBeTruthy();
    expect(within(menu).getByRole("menuitemradio", { name: "Rating" })).toBeTruthy();
  });

  it("click, type, Enter saves; Escape and bad numbers don't", async () => {
    render(Shell, { view: onSongs(), modules: ALL });
    const bravo = await rowOf("Bravo");
    await fireEvent.click(within(bravo).getByRole("button", { name: "Rate Bravo" }));
    let box = within(bravo).getByRole("textbox", { name: /Bravo, 0 to 10/ });
    await fireEvent.input(box, { target: { value: "8" } });
    await fireEvent.keyDown(box, { key: "Escape" });
    expect(within(bravo).queryByRole("textbox")).toBeNull();
    expect(ratingPosts()).toHaveLength(0);

    await fireEvent.click(within(bravo).getByRole("button", { name: "Rate Bravo" }));
    box = within(bravo).getByRole("textbox", { name: /Bravo, 0 to 10/ });
    await fireEvent.input(box, { target: { value: "11" } });
    await fireEvent.keyDown(box, { key: "Enter" });
    expect(box.classList.contains("bad")).toBe(true);
    expect(ratingPosts()).toHaveLength(0);
    // The wheel moves the number while the box is open.
    await fireEvent.input(box, { target: { value: "8,4" } });
    await fireEvent.wheel(box, { deltaY: -100 });
    expect((box as HTMLInputElement).value).toBe("8.5");
    await fireEvent.keyDown(box, { key: "Enter" });
    await waitFor(() => expect(ratingPosts()[0]?.body).toEqual({ track_ids: [2], rating: 8.5 }));
    expect(within(bravo).getByRole("button", { name: /Bravo: rated 8.5/ })).toBeTruthy();
  });

  it("an empty box clears the rating; the wheel over a list cell does nothing", async () => {
    render(Shell, { view: onSongs(), modules: ALL });
    const alpha = await rowOf("Alpha");
    const value = await within(alpha).findByRole("button", { name: /Alpha: rated 7.4/ });
    await fireEvent.wheel(value, { deltaY: -100 });
    expect(value.textContent?.trim()).toBe("7.4");
    await fireEvent.click(value);
    const box = within(alpha).getByRole("textbox");
    await fireEvent.input(box, { target: { value: "" } });
    await fireEvent.keyDown(box, { key: "Enter" });
    await waitFor(() => expect(ratingPosts()[0]?.body).toEqual({ track_ids: [1], rating: null }));
  });

  it("sorts by rating, highest first", async () => {
    render(Shell, { view: onSongs(), modules: ALL });
    await rowOf("Alpha");
    const list = screen.getByRole("list", { name: "Songs" });
    const order = () => within(list).getAllByRole("listitem").map((r) => r.querySelector(".title")?.textContent);
    await fireEvent.click(screen.getByRole("button", { name: /^Sort/ }));
    await fireEvent.click(await screen.findByRole("menuitemradio", { name: "Plays" }));
    expect(order()).toEqual(["Charlie", "Alpha", "Bravo"]);
    await fireEvent.click(screen.getByRole("button", { name: /^Sorted by plays/ }));
    await fireEvent.click(await screen.findByRole("menuitemradio", { name: "Rating" }));
    expect(order()[0]).toBe("Alpha");
  });

  it("leaves no trace with the modules off", async () => {
    render(Shell, { view: onSongs(), modules: ["playlists"] });
    await rowOf("Alpha");
    await fireEvent.click(screen.getByRole("button", { name: /^Sort/ }));
    const sortMenu = await screen.findByRole("menu");
    expect(within(sortMenu).queryByRole("menuitemradio", { name: "Rating" })).toBeNull();
    expect(within(sortMenu).queryByRole("menuitemradio", { name: "Plays" })).toBeNull();
    await fireEvent.keyDown(sortMenu, { key: "Escape" });
    expect(screen.queryByRole("button", { name: "Rate Bravo" })).toBeNull();
    await fireEvent.contextMenu(await rowOf("Alpha"));
    const menu = await screen.findByRole("menu");
    expect(within(menu).queryByRole("menuitem", { name: "Rate…" })).toBeNull();
    expect(within(menu).queryByRole("menuitemcheckbox")).toBeNull();
    expect(calls.some((c) => c.url.includes("/api/ratings"))).toBe(false);
  });

  it("counts are fetched again when a song counts as a play", async () => {
    render(Shell, { view: onSongs(), modules: ALL });
    const bravo = await rowOf("Bravo");
    counts = { ...counts, "2": 1 };
    const es = FakeEventSource.all.find((e) => e.url.includes("/api/playback/events"))!;
    es.listeners.played(new MessageEvent("played", { data: JSON.stringify({ track_id: 2, url: null }) }));
    await waitFor(() => expect(within(bravo).getByText("1")).toBeTruthy());
  });
});

describe("rating from the song menu", () => {
  it("rates a selection together, and turns Count in album score off", async () => {
    render(Shell, { view: onSongs(), modules: ALL });
    await fireEvent.click(await rowOf("Bravo"));
    await fireEvent.click(await rowOf("Charlie"), { ctrlKey: true });
    await fireEvent.contextMenu(await rowOf("Charlie"));
    let menu = await screen.findByRole("menu");
    await fireEvent.click(within(menu).getByRole("menuitem", { name: "Rate…" }));
    const pop = await screen.findByRole("dialog", { name: "Rate 2 songs" });
    const box = within(pop).getByRole("textbox");
    await fireEvent.input(box, { target: { value: "6" } });
    await fireEvent.keyDown(box, { key: "Enter" });
    await waitFor(() => expect(ratingPosts()[0]?.body).toEqual({ track_ids: [2, 3], rating: 6 }));
    expect(screen.queryByRole("dialog", { name: "Rate 2 songs" })).toBeNull();

    await fireEvent.contextMenu(await rowOf("Alpha"));
    menu = await screen.findByRole("menu");
    const count = within(menu).getByRole("menuitemcheckbox", { name: "Count in album score" });
    expect(count.getAttribute("aria-checked")).toBe("true");
    await fireEvent.click(count);
    await waitFor(() => expect(ratingPosts()[1]?.body).toEqual({ track_ids: [1], counts: false }));
  });
});

describe("the player bar's rating", () => {
  it("shows the playing song's rating; R opens the box and Enter saves", async () => {
    current = { uid: 1, kind: "track", track_id: 1, title: "Alpha", artist: "Otuka", duration: 200, cover_url: null };
    render(Shell, { view: onSongs(), modules: ALL });
    const bar = await screen.findByRole("contentinfo", { name: "Player" });
    await waitFor(() => expect(within(bar).getByRole("button", { name: /Alpha: rated 7.4/ })).toBeTruthy());
    await fireEvent.keyDown(window, { key: "r" });
    const box = await within(bar).findByRole("textbox", { name: /Alpha, 0 to 10/ });
    await fireEvent.input(box, { target: { value: "9.1" } });
    await fireEvent.keyDown(box, { key: "Enter" });
    await waitFor(() => expect(ratingPosts()[0]?.body).toEqual({ track_ids: [1], rating: 9.1 }));
  });

  it("the wheel nudges it by 0.1 and saves once the wheel rests", async () => {
    current = { uid: 1, kind: "track", track_id: 1, title: "Alpha", artist: "Otuka", duration: 200, cover_url: null };
    render(Shell, { view: onSongs(), modules: ALL });
    const bar = await screen.findByRole("contentinfo", { name: "Player" });
    const value = await within(bar).findByRole("button", { name: /Alpha: rated 7.4/ });
    await fireEvent.wheel(value, { deltaY: -100 });
    await fireEvent.wheel(value, { deltaY: -100 });
    expect(value.textContent?.trim()).toBe("7.6");
    // Shift moves a whole point; Windows sends Shift+wheel sideways.
    await fireEvent.wheel(value, { deltaY: 0, deltaX: 100, shiftKey: true });
    expect(value.textContent?.trim()).toBe("6.6");
    await fireEvent.wheel(value, { deltaY: -100, shiftKey: true });
    expect(value.textContent?.trim()).toBe("7.6");
    expect(ratingPosts()).toHaveLength(0);
    await waitFor(() => expect(ratingPosts()[0]?.body).toEqual({ track_ids: [1], rating: 7.6 }), { timeout: 2000 });
  });

  it("isn't there with the ratings module off", async () => {
    current = { uid: 1, kind: "track", track_id: 1, title: "Alpha", artist: "Otuka", duration: 200, cover_url: null };
    render(Shell, { view: onSongs(), modules: ["playback"] });
    const bar = await screen.findByRole("contentinfo", { name: "Player" });
    await within(bar).findByText("Alpha");
    expect(within(bar).queryByRole("button", { name: /Rate|rated/ })).toBeNull();
  });
});

describe("feedback round 1", () => {
  it("a draggable row stays put while its box is open, so the number can be selected", async () => {
    render(Shell, { view: onSongs(), modules: ALL });
    const bravo = await rowOf("Bravo");
    const row = bravo.closest("[draggable]")!;
    expect(row.getAttribute("draggable")).toBe("true");
    await fireEvent.click(within(bravo).getByRole("button", { name: "Rate Bravo" }));
    const box = await within(bravo).findByRole("textbox");
    expect(row.getAttribute("draggable")).toBe("false");
    await fireEvent.keyDown(box, { key: "Escape" });
    await waitFor(() => expect(row.getAttribute("draggable")).toBe("true"));
  });

  it("Escape closes the box without saving, even after the focus has left it", async () => {
    render(Shell, { view: onSongs(), modules: ALL });
    const bravo = await rowOf("Bravo");
    await fireEvent.click(bravo);
    await fireEvent.click(within(bravo).getByRole("button", { name: "Rate Bravo" }));
    const box = await within(bravo).findByRole("textbox");
    // Not a rating, so clicking elsewhere leaves the box open.
    await fireEvent.input(box, { target: { value: "11" } });
    await fireEvent.blur(box);
    await fireEvent.keyDown(document.body, { key: "Escape" });
    expect(within(bravo).queryByRole("textbox")).toBeNull();
    expect(ratingPosts()).toHaveLength(0);
    // The selection behind it is left alone.
    expect(bravo.closest(".row")!.classList.contains("selected")).toBe(true);
  });

  it("the dash is gone while the box is open", async () => {
    render(Shell, { view: onSongs(), modules: ALL });
    const bravo = await rowOf("Bravo");
    await fireEvent.click(within(bravo).getByRole("button", { name: "Rate Bravo" }));
    const box = within(bravo).getByRole("textbox") as HTMLInputElement;
    expect(box.value).toBe("");
    expect(box.placeholder).toBe("");
  });

  it("library songs can be saved for later from their menu", async () => {
    render(Shell, { view: onSongs(), modules: [...ALL, "later"] });
    await fireEvent.contextMenu(await rowOf("Alpha"));
    const menu = await screen.findByRole("menu");
    await fireEvent.click(within(menu).getByRole("menuitem", { name: "Save for later" }));
    await waitFor(() =>
      expect(calls.find((c) => c.method === "POST" && c.url.endsWith("/api/later"))?.body).toMatchObject({
        kind: "song",
        url: TRACKS[0].source_url,
        title: "Alpha",
      }),
    );
  });
});

describe("feedback round 2: save the playing song for later", () => {
  const playing = {
    uid: 1,
    kind: "track",
    track_id: 1,
    title: "Alpha",
    artist: "Otuka",
    duration: 200,
    cover_url: null,
    pages: { release: { site: "youtube", id: "MPREb_lp" } },
  };
  const laterPosts = () => calls.filter((c) => c.method === "POST" && c.url.endsWith("/api/later"));

  it("the player bar's More menu saves the playing song from any page", async () => {
    current = playing;
    render(Shell, { view: onSongs(), modules: [...ALL, "later"] });
    const bar = await screen.findByRole("contentinfo", { name: "Player" });
    await fireEvent.click(await within(bar).findByRole("button", { name: "More for the playing song" }));
    const menu = await screen.findByRole("menu");
    expect(await within(menu).findByRole("menuitem", { name: "Open on YouTube" })).toBeTruthy();
    await fireEvent.click(await within(menu).findByRole("menuitem", { name: "Save song for later" }));
    await waitFor(() =>
      expect(laterPosts()[0]?.body).toMatchObject({ kind: "song", url: TRACKS[0].source_url, title: "Alpha" }),
    );
  });

  it("right-clicking the playing song offers the song and its album", async () => {
    current = playing;
    render(Shell, { view: onSongs(), modules: [...ALL, "later"] });
    const bar = await screen.findByRole("contentinfo", { name: "Player" });
    await within(bar).findByText("Alpha");
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/api/tracks/1"))).toBe(true));
    await fireEvent.contextMenu(within(bar).getByText("Alpha"));
    const menu = await screen.findByRole("menu");
    expect(await within(menu).findByRole("menuitem", { name: "Save song for later" })).toBeTruthy();
    await fireEvent.click(within(menu).getByRole("menuitem", { name: "Save album for later" }));
    await waitFor(() =>
      expect(laterPosts()[0]?.body).toMatchObject({ kind: "release", id: "MPREb_lp", title: "LP", artist: "Otuka" }),
    );
  });

  it("offers no saving with the listen-later module off", async () => {
    current = playing;
    render(Shell, { view: onSongs(), modules: ALL });
    const bar = await screen.findByRole("contentinfo", { name: "Player" });
    await fireEvent.click(await within(bar).findByRole("button", { name: "More for the playing song" }));
    const menu = await screen.findByRole("menu");
    expect(within(menu).queryByRole("menuitem", { name: /for later/ })).toBeNull();
  });
});
