// Producers of library songs, on artist pages, in credits, menus and search.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import Shell from "../components/Shell.svelte";
import { View } from "../lib/view.svelte";

const MBID = "11111111-1111-1111-1111-111111111111";
const track = (id: number, title: string, artist: string) => ({
  id,
  source: "file",
  source_id: null,
  source_url: null,
  title,
  artist,
  file_path: `C:/Music/${title}.mp3`,
  format: "mp3",
  added_at: "2026-12-01T00:00:00Z",
  album: null,
  duration: 180,
  cover_url: null,
});
const TRACKS = [track(1, "song one", "lucy"), track(2, "song two", "lucy"), track(3, "own beat", "m8i")];

const GYM = { id: 3, name: "Gym", description: null, folder_id: null, track_count: 3, downloaded_count: 3, duration: 540, covers: [], created_at: "", updated_at: "" };

class FakeEventSource {
  static CLOSED = 2;
  readyState = 1;
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  addEventListener() {}
  close() {}
}

type Prod = { name: string; mbid: string | null; tracks: number[]; shared: boolean; same_artist: boolean };
let producers: Prod[];
let produced: { tracks: unknown[]; unsure: unknown[]; others: Prod[] };
let own: Record<string, unknown[]>;
let sources: { local: string | null; youtube: string | null; soundcloud: string | null };
let enabled: boolean;
let calls: { method: string; url: string; body: any }[];

beforeEach(() => {
  localStorage.clear();
  producers = [{ name: "m8i", mbid: null, tracks: [1, 2], shared: false, same_artist: false }];
  produced = { tracks: TRACKS.slice(0, 2), unsure: [], others: [] };
  own = { "1": ["lucy"], "2": ["lucy"] };
  sources = { local: null, youtube: null, soundcloud: null };
  enabled = true;
  calls = [];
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
      const sent = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, url, body: sent });
      if (method === "DELETE") return new Response(null, { status: 204 });
      let body: unknown = { tracks: TRACKS, total: TRACKS.length };
      if (url.includes("/api/song_credits/settings")) body = { enabled, look_all: false, total: 3, left: 2 };
      else if (url.includes("/api/song_credits/producers")) body = { producers, reading: false };
      else if (url.includes("/api/song_credits/produced")) body = produced;
      else if (url.includes("/api/song_credits/by-hand")) body = { added: sent.track_ids.map((t: number, i: number) => ({ id: 40 + i, track_id: t, name: sent.name, mbid: null })) };
      else if (url.includes("/api/song_credits"))
        body = { roles: [{ role: "Producer", people: [{ name: "m8i", detail: null, sources: ["you"], mbid: null, own: 40 }] }], unreachable: [] };
      else if (url.includes("/api/artists/credits")) body = { credits: own };
      else if (url.includes("/api/artists/musicbrainz")) body = { artists: [{ id: MBID, name: "somebody", disambiguation: "producer", kind: "Person", country: null }] };
      else if (url.includes("/api/artists/identity"))
        body = { name: "m8i", state: "none", mbid: null, disambiguation: null, sources, local_names: own["3"] ? ["m8i"] : [], formerly: [], credited_as: [], aka: [], genres: [], links: [] };
      else if (url.endsWith("/api/artists/local")) body = { name: "m8i", tracks: own["3"] ? [TRACKS[2]] : [], albums: [], appears_on: [] };
      else if (url.endsWith("/api/autoplaylists") && method === "POST") body = { id: 5, ...sent, count: 2, tracks: [], covers: [], duration: 0 };
      else if (url.endsWith("/api/autoplaylists")) body = { auto_playlists: [] };
      else if (url.includes("/api/playback/plays/counts")) body = { counts: {} };
      else if (url.endsWith("/api/playlists")) body = { playlists: [GYM], folders: [{ id: 4, name: "Rap", parent_id: null, track_count: 3, covers: [], created_at: "", updated_at: "" }] };
      else if (url.endsWith("/api/playlists/3")) body = { ...GYM, entries: TRACKS.map((t, i) => ({ entry_id: 10 + i, added_at: "2026-12-01T00:00:00Z", track: t })) };
      else if (url.includes("/api/search")) body = { results: [], tracks: [], more: false };
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const ON = ["search", "playback", "artists", "song_credits", "autoplaylists"];
const asked = (part: string, method = "POST") => calls.filter((c) => c.method === method && c.url.includes(part));

function open(modules = ON) {
  const v = new View();
  v.settle(["songs", "search", "artist"]);
  v.openArtist({ site: "local", id: "m8i", name: "m8i" });
  render(Shell, { view: v, modules });
  return v;
}

describe("a producer's page", () => {
  it("lists what they produced, playable, with no word of missing songs", async () => {
    open();
    const list = await screen.findByLabelText("Produced");
    expect(within(list).getByText("song one")).toBeTruthy();
    expect(asked("/produced")[0].body).toEqual({ names: ["m8i"], mbids: [] });
    expect(screen.queryByText(/No songs by/)).toBeNull();
    expect(screen.getByRole("button", { name: "Play m8i" })).toBeTruthy();
  });

  it("keeps their own songs and what they produced on one page", async () => {
    own["3"] = ["m8i"];
    open();
    expect(await screen.findByLabelText("Produced")).toBeTruthy();
    expect((await screen.findAllByLabelText("Songs")).length).toBeGreaterThan(0);
    expect(screen.getByRole("button", { name: "Play everything m8i produced" })).toBeTruthy();
  });

  it("stays put when a site has the same person and only produced songs are here", async () => {
    sources = { local: null, youtube: null, soundcloud: "m8i" };
    const v = open();
    await screen.findByLabelText("Produced");
    expect(v.page).toMatchObject({ site: "local", id: "m8i" });
  });

  it("makes an auto playlist of everything they produced", async () => {
    open();
    await fireEvent.click(await screen.findByRole("button", { name: "Make auto playlist" }));
    await waitFor(() => expect(asked("/api/autoplaylists")).toHaveLength(1));
    expect(asked("/api/autoplaylists")[0].body).toMatchObject({ name: "Produced by m8i", rules: [{ field: "producer", op: "is", value: "m8i" }] });
  });

  it("sets apart songs that could be another producer's with that name", async () => {
    const other = { name: "m8i", mbid: MBID, tracks: [1], shared: true, same_artist: false };
    producers = [{ ...producers[0], shared: true, tracks: [2] }, other];
    produced = { tracks: [], unsure: [TRACKS[1]], others: [other] };
    const v = open();
    expect(await screen.findByLabelText("Produced by someone called m8i")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Make auto playlist" })).toBeNull();
    expect(screen.getByRole("heading", { name: "Other producers called m8i" })).toBeTruthy();
    await fireEvent.click(within(screen.getByLabelText("Producers")).getByRole("button", { name: /m8i/ }));
    expect(v.page).toMatchObject({ site: "musicbrainz", id: MBID });
  });

  it("has nothing about producing with the module or its switch off", async () => {
    open(["search", "playback", "artists"]);
    expect(await screen.findByText("No songs by m8i in your library.")).toBeTruthy();
    expect(calls.some((c) => c.url.includes("song_credits"))).toBe(false);
    cleanup();
    enabled = false;
    open();
    expect(await screen.findByText("No songs by m8i in your library.")).toBeTruthy();
    expect(asked("/produced")).toHaveLength(0);
  });
});

describe("adding a producer", () => {
  async function menuItem() {
    const v = new View();
    v.go("songs");
    render(Shell, { view: v, modules: ON });
    await fireEvent.contextMenu(await screen.findByText("song one"));
    await fireEvent.click(await screen.findByRole("menuitem", { name: /More/ }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: /Add a producer/ }));
    return screen.findByPlaceholderText("Producer's name");
  }

  it("takes a name as it's typed, and can be undone", async () => {
    const box = await menuItem();
    await fireEvent.input(box, { target: { value: "newkid" } });
    await fireEvent.click(await screen.findByRole("option", { name: /newkid/ }));
    await waitFor(() => expect(asked("/by-hand")).toHaveLength(1));
    expect(asked("/by-hand")[0].body).toEqual({ track_ids: [1], name: "newkid" });
    await fireEvent.click(await screen.findByRole("button", { name: "Undo" }));
    await waitFor(() => expect(asked("/by-hand?ids=40", "DELETE")).toHaveLength(1));
  });

  it("keeps who it is when picked from MusicBrainz", async () => {
    const box = await menuItem();
    await fireEvent.input(box, { target: { value: "some" } });
    await fireEvent.click(await screen.findByRole("option", { name: /somebody/ }));
    await waitFor(() => expect(asked("/by-hand")).toHaveLength(1));
    expect(asked("/by-hand")[0].body).toEqual({ track_ids: [1], name: "somebody", mbid: MBID });
  });
});

describe("finding producers", () => {
  async function searchIn(v: View, where: string, text: string) {
    render(Shell, { view: v, modules: [...ON, "playlists"] });
    await screen.findByText("song one");
    await fireEvent.click(screen.getByRole("button", { name: `Search in ${where}` }));
    await fireEvent.input(screen.getByRole("textbox", { name: `Search in ${where}` }), { target: { value: text } });
  }

  it("finds a playlist's songs by who produced them", async () => {
    const v = new View();
    v.openPlaylist({ id: 3, name: "Gym" });
    await searchIn(v, "Gym", "m8i");
    const list = screen.getByRole("list", { name: "Gym songs" });
    // Their own song says so by its artist.
    await waitFor(() => expect(within(list).getAllByRole("listitem")).toHaveLength(3));
    expect(within(list).getAllByText(/prod. m8i/)).toHaveLength(2);
    expect(await screen.findByText(/2 of your 3 songs haven't had their credits looked up/)).toBeTruthy();
    // Nothing about producers when the search isn't one.
    await fireEvent.input(screen.getByRole("textbox", { name: "Search in Gym" }), { target: { value: "song one" } });
    expect(within(list).getAllByRole("listitem")).toHaveLength(1);
    expect(screen.queryByText(/prod. m8i/)).toBeNull();
    expect(screen.queryByText(/credits looked up/)).toBeNull();
    // A name nobody known has may just not be looked up.
    await fireEvent.input(screen.getByRole("textbox", { name: "Search in Gym" }), { target: { value: "sorrow" } });
    expect(await screen.findByText(/credits looked up/)).toBeTruthy();
  });

  it("finds songs in Songs by who produced them", async () => {
    const v = new View();
    v.go("songs");
    await searchIn(v, "Songs", "m8i");
    expect(await screen.findByText(/3 of 3 songs/)).toBeTruthy();
    expect(await screen.findByText(/credits looked up/)).toBeTruthy();
  });

  it("shows the songs of the producer whose name is typed, and what's not looked up", async () => {
    const v = new View();
    render(Shell, { view: v, modules: ON });
    v.go("search");
    v.query = "m8i";
    const songs = await screen.findByLabelText("Produced by m8i");
    expect(within(songs).getByText("song one")).toBeTruthy();
    expect(within(songs).queryByText("own beat")).toBeNull();
    expect(screen.getByText(/2 of your 3 songs haven't had their credits looked up/)).toBeTruthy();
    await fireEvent.click(screen.getByRole("tab", { name: /Library/ }));
    // Two they made, and their own.
    const mine = await screen.findByLabelText("Library results");
    expect(within(mine).getAllByRole("listitem")).toHaveLength(3);
    expect(within(mine).getAllByText(/prod. m8i/)).toHaveLength(2);
    const go = vi.spyOn(v, "go").mockImplementation(() => {});
    await fireEvent.click(screen.getByRole("button", { name: "Look up every song in Settings" }));
    expect(go).toHaveBeenCalledWith("settings");
    expect(v.settingsSection).toBe("lyrics");
  });

  it("shows them under Library in search", async () => {
    const v = new View();
    render(Shell, { view: v, modules: ON });
    v.go("search");
    v.query = "m8i";
    await fireEvent.click(await screen.findByRole("tab", { name: /Library/ }));
    const cards = await screen.findByLabelText("Producers");
    expect(within(cards).getByText("Produced 2 songs")).toBeTruthy();
    await fireEvent.click(within(cards).getByRole("button", { name: /m8i/ }));
    expect(v.page).toMatchObject({ site: "local", id: "m8i" });
  });
});
