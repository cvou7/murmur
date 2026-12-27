import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import Shell from "./Shell.svelte";
import LookUpMetadata from "./LookUpMetadata.svelte";
import { Metadata } from "../lib/metadata.svelte";
import { View } from "../lib/view.svelte";
import { countryName, fitMarks, initialTicks, lengthMark, releaseLine, splitMatches, type Offered, type Row } from "../lib/metadata.svelte";

class FakeEventSource {
  static CLOSED = 2;
  readyState = 1;
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  addEventListener() {}
  close() {}
}

const TRACK = {
  id: 7,
  source: "youtube",
  source_id: "abcdefghijk",
  source_url: "https://www.youtube.com/watch?v=abcdefghijk",
  title: "i am impossible (Official Video)",
  artist: "Lucy Bedroque",
  file_path: null,
  format: null,
  added_at: "2026-12-05T00:00:00Z",
  album: "i am impossible",
  duration: 142,
  cover_url: null,
};

const single = {
  candidate: {
    id: "mb:r:s",
    source: "musicbrainz",
    source_label: "MusicBrainz",
    title: "i am impossible",
    artists: ["Lucy Bedroque"],
    album: "i am impossible",
    kind: "single",
    kind_note: null,
    released: "2024-03-01",
    released_note: null,
    duration: 142,
    cover_url: "https://coverartarchive.org/release/s/front-500",
    release_cover: true,
    link: "https://musicbrainz.org/release/s",
    release_id: "s",
    release_site: "musicbrainz",
    track_number: "1",
    country: "XW",
    status: "Official",
  },
  fit: { title: "same", artists: "same", length_diff: 0, good: true },
  rows: [
    { field: "title", current: "i am impossible (Official Video)", new: "i am impossible", same: false, tick: true },
    { field: "artist", current: "Lucy Bedroque", new: "Lucy Bedroque", same: true, tick: false },
    { field: "kind", current: null, new: "single", same: false, tick: true },
    { field: "released", current: "2024", new: "2024-03-01", same: false, tick: true },
  ],
};

let calls: { method: string; url: string; body: unknown }[] = [];
let albumSongs = 1;
let picked: unknown = null;
let candidates: unknown[] = [];

beforeEach(() => {
  localStorage.clear();
  calls = [];
  albumSongs = 1;
  picked = null;
  candidates = [single];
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
      let body: unknown = { tracks: [TRACK], total: 1 };
      if (url.includes("/api/metadata/7/lookup") && url.includes("album="))
        body = {
          lookup_id: 4,
          track_id: 7,
          current: { title: TRACK.title, artist: TRACK.artist, album: TRACK.album, kind: null, released: "2024", duration: 142, chosen_cover: null },
          picked: null,
          candidates: [
            {
              candidate: { ...single.candidate, id: "ytmrel:MPREb_x", source: "youtube_music", source_label: "YouTube Music", release_site: "youtube", release_id: "MPREb_x" },
              fit: { title: "same", artists: "same", length_diff: null, good: false },
              rows: [],
            },
          ],
          releases: true,
          asked: true,
          problems: [],
          file: "none",
          album_songs: 2,
        };
      else if (url.includes("/api/metadata/7/lookup"))
        body = {
          lookup_id: 3,
          track_id: 7,
          current: { title: TRACK.title, artist: TRACK.artist, album: TRACK.album, kind: null, released: "2024", duration: 142, chosen_cover: null },
          picked,
          candidates,
          problems: ["YouTube didn't answer: timed out"],
          file: "left_alone",
          album_songs: albumSongs,
          asked: url.includes("ask=false") ? false : true,
        };
      else if (url.includes("/api/metadata/7/typed")) body = { track: TRACK, file: "left_alone", note: null };
      else if (url.includes("/api/metadata/7/apply")) body = { track: TRACK, file: "left_alone", note: null };
      else if (url.includes("/api/metadata/7/none") || url.includes("/api/metadata/7/undo")) return new Response(null, { status: 204 });
      else if (url.includes("/api/metadata/album/plan"))
        body = {
          plan_id: 9,
          release: { title: "i am impossible", kind: "single", released: "2024-03-01", cover_url: null, source_label: "MusicBrainz", link: null },
          pairs: [{ track_id: 7, title: TRACK.title, number: "1", candidate: single.candidate, rows: single.rows }],
          songs_left: [{ track_id: 8, number: null, title: "bonus", duration: 50 }],
          tracks_left: [],
        };
      else if (url.includes("/api/metadata/album/apply")) body = { applied: 1, batch: "b1", note: null };
      else if (url.includes("/api/downloads/settings")) body = { on_add: "ask" };
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const rowOf = async (title: string) => (await screen.findByText(title)).closest<HTMLElement>('[role="listitem"], li')!;

async function openLookUp(searchToo = true) {
  await fireEvent.contextMenu(await rowOf(TRACK.title));
  const menu = await screen.findByRole("menu");
  await fireEvent.click(within(menu).getByRole("menuitem", { name: "Look up metadata…" }));
  const d = await screen.findByRole("dialog", { name: "Look up metadata" });
  if (searchToo) await fireEvent.click(await within(d).findByRole("button", { name: "Search" }));
  return d;
}

describe("look up metadata", () => {
  it("leaves no trace when the module is off", async () => {
    render(Shell, { view: new View(), modules: [] });
    await fireEvent.contextMenu(await rowOf(TRACK.title));
    const menu = await screen.findByRole("menu");
    expect(within(menu).queryByRole("menuitem", { name: "Look up metadata…" })).toBeNull();
  });

  it("shows the matches with plain fit marks and what went wrong", async () => {
    render(Shell, { view: new View(), modules: ["metadata"] });
    const d = await openLookUp();
    expect(await within(d).findByText("YouTube didn't answer: timed out")).toBeTruthy();
    expect(within(d).getByText("same title")).toBeTruthy();
    expect(within(d).getByText("same length")).toBeTruthy();
    expect(within(d).getByRole("button", { name: "None of these" })).toBeTruthy();
  });

  it("takes only the switched-on details", async () => {
    render(Shell, { view: new View(), modules: ["metadata"] });
    const d = await openLookUp();
    await fireEvent.click(await within(d).findByRole("button", { name: /i am impossible.*MusicBrainz/s }));
    expect(within(d).getByText(/only Murmur's own details change/)).toBeTruthy();
    // Turn the title off; the rest stay as ticked.
    await fireEvent.click(within(d).getByTitle("Take the title").querySelector("input")!);
    await fireEvent.click(within(d).getByRole("button", { name: "Apply" }));
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/metadata/7/apply"))?.body).toEqual({
        lookup_id: 3,
        candidate: "mb:r:s",
        fields: ["kind", "released"],
      }),
    );
    // Undo is offered right after.
    expect(await screen.findByRole("button", { name: "Undo" })).toBeTruthy();
  });

  it("remembers None of these", async () => {
    render(Shell, { view: new View(), modules: ["metadata"] });
    const d = await openLookUp();
    await fireEvent.click(await within(d).findByRole("button", { name: "None of these" }));
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/api/metadata/7/none"))).toBe(true));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Look up metadata" })).toBeNull());
  });

  it("uses a release for the whole album", async () => {
    albumSongs = 2;
    render(Shell, { view: new View(), modules: ["metadata"] });
    const d = await openLookUp();
    await fireEvent.click(await within(d).findByRole("button", { name: /i am impossible.*MusicBrainz/s }));
    await fireEvent.click(within(d).getByRole("button", { name: "Use this release for the album…" }));
    expect(await within(d).findByText(/Not on this release/)).toBeTruthy();
    await fireEvent.click(within(d).getByRole("button", { name: "Apply to 1 song" }));
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/metadata/album/apply"))?.body).toEqual({
        plan_id: 9,
        songs: [{ track_id: 7, fields: ["title", "kind", "released"] }],
      }),
    );
  });

  it("asks no site until Search", async () => {
    render(Shell, { view: new View(), modules: ["metadata"] });
    const d = await openLookUp(false);
    expect(await within(d).findByText(/then Search to ask/)).toBeTruthy();
    const looks = calls.filter((c) => c.url.includes("/api/metadata/7/lookup"));
    expect(looks.map((c) => c.url.split("/lookup")[1])).toEqual(["?ask=false"]);
    expect(within(d).queryByText("same title")).toBeNull();
  });

  it("searches with the user's own words", async () => {
    render(Shell, { view: new View(), modules: ["metadata"] });
    const d = await openLookUp(false);
    const title = await within(d).findByRole("textbox", { name: "Title to search" });
    expect((title as HTMLInputElement).value).toBe(TRACK.title);
    await fireEvent.input(title, { target: { value: "impossible" } });
    await fireEvent.input(within(d).getByRole("textbox", { name: "Artist to search" }), { target: { value: "" } });
    await fireEvent.click(within(d).getByRole("button", { name: "Search" }));
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/api/metadata/7/lookup?title=impossible"))).toBe(true));
  });

  it("gives a streaming song its site details back after an edit", async () => {
    picked = { state: "picked", source_label: "Edited by you", title: "my title", album: null, kind: null, released: null, fields: ["title"], picked_at: "", can_undo: false };
    candidates = [
      {
        candidate: { ...single.candidate, id: "own", source: "own", source_label: "YouTube", title: "i am impossible (Official Video)" },
        fit: single.fit,
        rows: [{ field: "title", current: "my title", new: "i am impossible (Official Video)", same: false, tick: true }],
      },
    ];
    render(Shell, { view: new View(), modules: ["metadata"] });
    const d = await openLookUp();
    expect(await within(d).findByText("Edited by you")).toBeTruthy();
    expect(within(d).getByText(/title typed in Murmur/)).toBeTruthy();
    await fireEvent.click(await within(d).findByRole("button", { name: "Use site details" }));
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/metadata/7/apply"))?.body).toEqual({ lookup_id: 3, candidate: "own", fields: ["title"] }),
    );
  });

  it("takes typed details, streaming songs too", async () => {
    render(Shell, { view: new View(), modules: ["metadata"] });
    const d = await openLookUp();
    await fireEvent.click(await within(d).findByRole("button", { name: "Type it in…" }));
    const apply = within(d).getByRole("button", { name: "Apply" }) as HTMLButtonElement;
    expect(apply.disabled).toBe(true);
    await fireEvent.input(within(d).getByRole("textbox", { name: "Album" }), { target: { value: "tapes" } });
    await fireEvent.click(within(d).getByRole("button", { name: "EP" }));
    await fireEvent.click(apply);
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/metadata/7/typed"))?.body).toEqual({
        title: TRACK.title,
        artist: TRACK.artist,
        album: "tapes",
        kind: "ep",
        released: "2024",
      }),
    );
    expect(await screen.findByRole("button", { name: "Undo" })).toBeTruthy();
  });

  it("offers no album step for a song alone on its album", async () => {
    render(Shell, { view: new View(), modules: ["metadata"] });
    const d = await openLookUp();
    await fireEvent.click(await within(d).findByRole("button", { name: /i am impossible.*MusicBrainz/s }));
    expect(within(d).queryByRole("button", { name: "Use this release for the album…" })).toBeNull();
  });
});

describe("look up an album", () => {
  it("searches releases by album name and goes straight to the album step", async () => {
    const m = new Metadata(
      { changed() {}, say() {} } as never,
      { push() {} } as never,
    );
    m.open([7, 8], true);
    render(LookUpMetadata, { metadata: m });
    const d = await screen.findByRole("dialog", { name: "Look up metadata" });
    const album = await within(d).findByRole("textbox", { name: "Album to search" });
    expect((album as HTMLInputElement).value).toBe(TRACK.album);
    expect(within(d).queryByRole("textbox", { name: "Title to search" })).toBeNull();
    await fireEvent.click(within(d).getByRole("button", { name: "Search" }));
    await waitFor(() =>
      expect(calls.some((c) => c.url.includes("/api/metadata/7/lookup?album=i+am+impossible&artist=Lucy+Bedroque"))).toBe(true),
    );
    await fireEvent.click(await within(d).findByRole("button", { name: /YouTube Music/ }));
    await waitFor(() =>
      expect(calls.find((c) => c.url.endsWith("/api/metadata/album/plan"))?.body).toEqual({
        lookup_id: 4,
        candidate: "ytmrel:MPREb_x",
        track_ids: [7, 8],
      }),
    );
  });
});

describe("metadata helpers", () => {
  it("says lengths and releases plainly", () => {
    expect(lengthMark(2)).toBe("same length");
    expect(lengthMark(12)).toBe("+12 s");
    expect(lengthMark(-5)).toBe("−5 s");
    expect(releaseLine({ kind: "album", kind_note: "Compilation", released: "2025" })).toBe("Album · Compilation · 2025");
    expect(fitMarks({ title: "other", artists: "some", length_diff: null, good: false }).map((m) => m.text)).toEqual([
      "title differs",
      "an artist in common",
    ]);
  });

  it("names countries in words", () => {
    expect(countryName("XW")).toBe("Worldwide");
    expect(countryName("GB")).toBe("United Kingdom");
    expect(countryName(null)).toBeNull();
  });

  it("keeps matches by other artists behind a line", () => {
    const o = (source: string, artists: string) => ({ candidate: { source }, fit: { artists } }) as unknown as Offered;
    const s = splitMatches([o("own", "other"), o("musicbrainz", "same"), o("musicbrainz", "other")]);
    expect(s.main.length).toBe(2);
    expect(s.others.length).toBe(1);
  });

  it("ticks only rows that differ", () => {
    const rows: Row[] = [
      { field: "title", current: "a", new: "a", same: true, tick: true },
      { field: "album", current: null, new: "b", same: false, tick: true },
      { field: "released", current: "2024-01-01", new: "2024", same: false, tick: false },
    ];
    expect([...initialTicks(rows)]).toEqual(["album"]);
  });
});
