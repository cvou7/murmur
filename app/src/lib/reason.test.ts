import { describe, expect, it } from "vitest";
import { reasonParts } from "./discovery.svelte";

const artists = (r: string) => reasonParts(r).filter((p) => p.artist).map((p) => p.text);

describe("the artists a reason names", () => {
  it("finds them in every sentence the backend writes", () => {
    expect(artists("By Kenny Mason, your pick")).toEqual(["Kenny Mason"]);
    expect(artists("By Korn, from your library")).toEqual(["Korn"]);
    expect(artists("Plays alongside Deftones")).toEqual(["Deftones"]);
    expect(artists("More by JID")).toEqual(["JID"]);
    expect(artists("Team Sleep is close to Deftones")).toEqual(["Team Sleep", "Deftones"]);
    expect(artists("From your library. Plays alongside Deftones")).toEqual(["Deftones"]);
    // A song's name isn't an artist.
    expect(artists("Goes with “Change”")).toEqual([]);
  });
  it("keeps the sentence whole", () => {
    for (const r of ["By A, your pick", "A is close to B", "Goes with “C”"]) expect(reasonParts(r).map((p) => p.text).join("")).toBe(r);
  });
});
