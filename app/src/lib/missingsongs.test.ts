import { describe, expect, it } from "vitest";
import * as pi from "./playlistimport";

const left = (index: number, skipped = false): pi.LeftOut => ({
  index,
  title: `Song ${index}`,
  artist: "A",
  artists: [],
  album: null,
  duration: 100,
  cover: null,
  stream: null,
  protected: false,
  unavailable: false,
  skipped,
  options: [],
});

const record = (placed: pi.Record["placed"], left_out: pi.LeftOut[] = []): pi.Record => ({
  link: "l",
  site: "Spotify",
  name: "Rap",
  playlist_id: 1,
  added_track_ids: [],
  songs: placed.length,
  left_out,
  placed,
});

describe("songs an import didn't find", () => {
  it("leaves out the ones the user chose to leave out", () => {
    expect(pi.notFound(record([], [left(0), left(1, true)])).map((s) => s.index)).toEqual([0]);
  });

  it("puts a song found later after the nearest one before it", () => {
    const r = record([
      { index: 0, track_id: 10 },
      { index: 2, track_id: 12 },
      { index: 4, track_id: 14 },
    ]);
    expect(pi.placeFor(r, 3, [10, 12, 14])).toBe(2);
    // The one right before was removed since: the one before that.
    expect(pi.placeFor(r, 3, [10, 14])).toBe(1);
    // Nothing before it: the top.
    expect(pi.placeFor(record([{ index: 2, track_id: 12 }]), 0, [12])).toBe(0);
    // Not known (a copied site playlist): the end.
    expect(pi.placeFor(record([]), 1, [1, 2, 3])).toBe(3);
  });

  it("can be searched for again, by the first artist", () => {
    const row = pi.rowOf(left(3));
    expect(pi.status(row)).toBe("missing");
    expect(pi.query(row.item)).toBe("A Song 3");
  });
});
