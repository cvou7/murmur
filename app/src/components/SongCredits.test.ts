// The credits section: names, who says so, and which are links.
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import SongCredits from "./SongCredits.svelte";
import { SongCreditsStore } from "../lib/songcredits.svelte";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

function answering(body: object) {
  const store = new SongCreditsStore();
  vi.spyOn(store, "credits").mockResolvedValue(body as never);
  return store;
}

const SONG = { kind: "track", track_id: 7 } as const;

describe("song credits", () => {
  it("adds and takes back a library song's producers, never a stream's", async () => {
    const people = [
      { name: "mine", detail: null, sources: ["you"], mbid: null, own: 4 },
      { name: "found", detail: null, sources: ["the title"], mbid: null },
    ];
    const store = answering({ roles: [{ role: "Producer", people }], unreachable: [] });
    const remove = vi.spyOn(store, "removeProducer").mockResolvedValue();
    render(SongCredits, { store, song: SONG });
    await fireEvent.click(await screen.findByRole("button", { name: "Add a producer" }));
    expect(store.adding?.ids).toEqual([7]);
    expect(screen.queryByRole("button", { name: "Remove found as a producer" })).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Remove mine as a producer" }));
    expect(remove).toHaveBeenCalledWith(7, people[0]);
    cleanup();
    render(SongCredits, { store, song: { kind: "stream", url: "https://soundcloud.com/a/b", title: "b", artist: "a" } as never });
    await screen.findByText("found");
    expect(screen.queryByRole("button", { name: "Add a producer" })).toBeNull();
  });

  it("links only names that surely are someone", async () => {
    const onArtist = vi.fn();
    const store = answering({
      roles: [
        {
          role: "Producer",
          people: [
            { name: "Own Artist", detail: null, sources: ["the title"], mbid: null },
            { name: "Stranger", detail: "co", sources: ["YouTube's description"], mbid: null },
          ],
        },
      ],
      unreachable: ["Discogs"],
    });
    render(SongCredits, {
      store,
      song: SONG,
      artists: [{ text: "Own Artist", page: { site: "local", id: "Own Artist" } }],
      onArtist,
    });
    await fireEvent.click(await screen.findByRole("button", { name: "Own Artist" }));
    expect(onArtist).toHaveBeenCalledWith({ site: "local", id: "Own Artist" }, "Own Artist");
    expect(screen.queryByRole("button", { name: "Stranger" })).toBeNull();
    // Two sources, so each name is tagged with its own.
    expect(screen.getByTitle("Source: YouTube's description")).toBeTruthy();
    expect(screen.getByTitle("Source: the title")).toBeTruthy();
    expect(screen.getByText(/Couldn't reach Discogs/)).toBeTruthy();
  });

  it("is hidden in the panel when there's nothing, and says so in song info", async () => {
    const empty = { roles: [], unreachable: [] };
    render(SongCredits, { store: answering(empty), song: SONG, card: true });
    await Promise.resolve();
    await vi.waitFor(() => expect(screen.queryByText("Credits")).toBeNull());
    cleanup();
    render(SongCredits, { store: answering(empty), song: SONG });
    expect(await screen.findByText("No credits found for this song.")).toBeTruthy();
  });

  it("says a shared source once", async () => {
    const person = (name: string) => ({ name, detail: null, sources: ["MusicBrainz"], mbid: null });
    render(SongCredits, {
      store: answering({ roles: [{ role: "Writer", people: [person("A"), person("B")] }], unreachable: [] }),
      song: SONG,
    });
    expect(await screen.findAllByText("Source: MusicBrainz")).toHaveLength(1);
  });
});
