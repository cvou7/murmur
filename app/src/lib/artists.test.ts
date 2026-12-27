import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Artists, type Identity } from "./artists.svelte";
import type { Library } from "./library.svelte";

const link = (label: string, own: number | null = null) => ({ label, url: `https://${label.toLowerCase()}.example/`, own });
const who = (more: Partial<Identity>): Identity => ({
  name: "Someone", state: "found", mbid: null, disambiguation: null,
  sources: { local: "Someone", youtube: null, soundcloud: null },
  local_names: ["Someone"], formerly: [], credited_as: [], aka: [], genres: [], links: [], ...more,
});

let answers: Identity[] = [];
beforeEach(() => {
  answers = [];
  vi.stubGlobal("fetch", async (_: string, i?: RequestInit) =>
    i?.method === "DELETE" ? new Response(null, { status: 204 }) : new Response(JSON.stringify(answers.shift()), { status: 200 }));
});
afterEach(() => vi.unstubAllGlobals());

describe("what's known about an artist", () => {
  const artists = () => new Artists({ onAdded() {}, say() {} } as unknown as Library);
  const labels = (a: Artists, site: "local" | "youtube", id: string) => a.who(site, id)?.links.map((l) => l.label);

  it("is the same on every page of the artist", async () => {
    const a = artists();
    answers = [who({ sources: { local: "Someone", youtube: "UCx", soundcloud: null }, links: [link("Tidal")] })];
    await a.identity("local", "Someone");
    expect(labels(a, "youtube", "UCx")).toEqual(["Tidal"]);
    expect(a.who("youtube", "UCx")).toBe(a.who("local", "someone"));
  });

  it("only grows with a quick look or without MusicBrainz, and a whole answer replaces it", async () => {
    const a = artists();
    answers = [
      who({ links: [link("Tidal"), link("Spotify")], genres: ["rage"] }),
      who({ partial: true, state: "none", links: [link("SoundCloud", 3)], sources: { local: "Someone", youtube: null, soundcloud: "someone" } }),
      who({ state: "unreachable", links: [link("SoundCloud", 3)] }),
      who({ links: [link("Tidal"), link("SoundCloud", 3)] }),
    ];
    await a.identity("local", "Someone");
    a.forget();
    await a.identity("local", "Someone", null, false, true);
    expect(labels(a, "local", "Someone")).toEqual(["Tidal", "Spotify", "SoundCloud"]);
    expect(a.who("local", "Someone")).toMatchObject({ state: "found", genres: ["rage"], sources: { soundcloud: "someone" } });
    await a.identity("local", "Someone");
    expect(labels(a, "local", "Someone")).toEqual(["Tidal", "Spotify", "SoundCloud"]);
    await a.identity("local", "Someone");
    expect(labels(a, "local", "Someone")).toEqual(["Tidal", "SoundCloud"]);
    // The user's own link goes as soon as they remove it.
    await a.removeLink(3);
    expect(labels(a, "local", "Someone")).toEqual(["Tidal"]);
  });
});

describe("a playing song the credits don't have", () => {
  it("reads them again, once", async () => {
    let asked = 0;
    vi.stubGlobal("fetch", async () => {
      asked++;
      return new Response(JSON.stringify({ credits: { "7": ["Someone"] } }), { status: 200 });
    });
    const a = new Artists({ onAdded() {}, say() {} } as unknown as Library);
    a.want(7);
    await vi.waitFor(() => expect(a.creditsOf({ id: 7, artist: "Someone" })).toHaveLength(1));
    a.want(7);
    a.want(8);
    a.want(8);
    expect(asked).toBe(2);
  });
});
