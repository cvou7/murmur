import type { Track } from "./types";
import { statRow } from "./stats";
import { rowSpec } from "./pages";
import { describe, expect, it } from "vitest";
import { duration, newPeriod, range, step, summarize, timeline, type Report, type StatEvent, type StatSong } from "./stats";

const at = (y: number, m: number, d: number, h = 12) => Math.floor(new Date(y, m - 1, d, h).getTime() / 1000);

const song = (title: string, extra: Partial<StatSong> = {}): StatSong => ({
  track_id: null,
  source: "local",
  url: null,
  title,
  artist: "Otuka",
  album: null,
  duration: 200,
  rating: null,
  rated_at: null,
  earlier: false,
  ...extra,
});

const play = (when: number, s: number, extra: Partial<StatEvent> = {}): StatEvent => ({
  at: when,
  song: s,
  skip: false,
  heard: 100,
  from: "local",
  ...extra,
});

const report = (songs: StatSong[], events: StatEvent[], extra: Partial<Report> = {}): Report => ({
  songs,
  events,
  undated: [],
  earlier_artists: [],
  first_play: events[0]?.at ?? null,
  ...extra,
});

describe("periods", () => {
  it("covers a Sunday week, a month, a year, and custom days inclusive", () => {
    const day = new Date(2026, 11, 23); // a Wednesday
    expect(range(newPeriod("week", day))).toEqual({ from: at(2026, 12, 20, 0), to: at(2026, 12, 27, 0) });
    // A Sunday starts its own week.
    expect(range(newPeriod("week", new Date(2026, 11, 20)))).toEqual({ from: at(2026, 12, 20, 0), to: at(2026, 12, 27, 0) });
    expect(range(newPeriod("month", day))).toEqual({ from: at(2026, 12, 1, 0), to: at(2027, 1, 1, 0) });
    expect(range(step(newPeriod("month", day), -1))).toEqual({ from: at(2026, 11, 1, 0), to: at(2026, 12, 1, 0) });
    expect(range(newPeriod("year", day))).toEqual({ from: at(2026, 1, 1, 0), to: at(2027, 1, 1, 0) });
    expect(range(newPeriod("all", day))).toEqual({ from: null, to: null });
    expect(range({ ...newPeriod("custom", day), first: "2026-12-05", last: "2026-12-05" })).toEqual({ from: at(2026, 12, 5, 0), to: at(2026, 12, 6, 0) });
    expect(range({ ...newPeriod("custom", day), first: "2026-12-06", last: "2026-12-05" })).toBeNull();
    expect(range({ ...newPeriod("custom", day), first: "" })).toBeNull();
  });
});

describe("summary", () => {
  it("copes with nothing", () => {
    const s = summarize(report([], []), null, null);
    expect(s).toMatchObject({ plays: 0, heard: 0, songs: [], artists: [], albums: [], busiest: null, streak: 0, newArtists: null });
    expect(timeline([], { from: null, to: null })).toEqual([]);
  });

  it("counts plays, not skips, and splits artists", () => {
    const s = summarize(
      report(
        [song("A", { artist: "Lucy & m8i", album: "Night" }), song("B", { artist: "Lucy" })],
        [play(at(2026, 12, 1), 0), play(at(2026, 12, 2), 0, { heard: null }), play(at(2026, 12, 2), 1), play(at(2026, 12, 9), 1, { skip: true, heard: 7 })],
      ),
      null,
      null,
    );
    expect(s.plays).toBe(3);
    expect(s.skips).toBe(1);
    expect(s.heard).toBe(207);
    expect(s.unmeasured).toBe(1);
    expect(s.songs.map((x) => [x.song.title, x.plays])).toEqual([["A", 2], ["B", 1]]);
    expect(s.artists.map((a) => [a.name, a.plays, a.songs])).toEqual([["Lucy", 3, 2], ["m8i", 2, 1]]);
    expect(s.albums.map((a) => [a.name, a.by, a.plays])).toEqual([["Night", "Lucy", 2]]);
    expect(s.streak).toBe(2);
    expect(s.busiest?.plays).toBe(2);
  });

  it("adds MusicBee's undated totals to the counts", () => {
    const s = summarize(report([song("A")], [play(at(2026, 1, 1), 0)], { undated: [[0, 9]] }), null, null);
    expect(s.plays).toBe(10);
    expect(s.undated).toBe(9);
    expect(s.songs[0].plays).toBe(10);
  });

  it("only calls an artist new when history reaches back far enough", () => {
    const songs = [song("A"), song("B", { artist: "Someone New" })];
    const events = [play(at(2026, 12, 2), 0), play(at(2026, 12, 3), 1)];
    const earlier: Report["earlier_artists"] = [[null, "Otuka"]];
    const from = at(2026, 12, 1, 0);
    const young = report(songs, events, { earlier_artists: earlier, first_play: at(2026, 11, 20) });
    expect(summarize(young, from, null).newArtists).toBeNull();
    const old = report(songs, events, { earlier_artists: earlier, first_play: at(2026, 1, 1) });
    expect(summarize(old, from, null).newArtists?.map((a) => a.name)).toEqual(["Someone New"]);
  });

  it("draws days for a month and months for a year, gaps included", () => {
    const events = [play(at(2026, 2, 3), 0), play(at(2026, 2, 3), 0)];
    const month = timeline(events, { from: at(2026, 2, 1, 0), to: at(2026, 3, 1, 0) });
    expect(month).toHaveLength(28);
    expect(month[2].plays).toBe(2);
    const year = timeline(events, { from: at(2026, 1, 1, 0), to: at(2027, 1, 1, 0) });
    expect(year).toHaveLength(12);
    expect(year[1].plays).toBe(2);
  });

  it("writes lengths plainly", () => {
    expect(duration(30)).toBe("under a minute");
    expect(duration(60 * 45)).toBe("45 min");
    expect(duration(3600 * 3 + 720)).toBe("3 h 12 min");
  });
});

describe("playing a row", () => {
  const song = { index: 0, plays: 2, heard: 0, song: { track_id: 4, source: "local", url: null, title: "Disk only", artist: null, album: null, duration: 60, rating: null, rated_at: null, earlier: false } };

  it("plays a library file without a link by its ID", () => {
    const track = { id: 4, title: "Disk only", artist: null, album: null, duration: 60, source_url: null, source_id: null, file_path: "a.mp3" } as unknown as Track;
    expect(rowSpec(statRow(song, new Map([[4, track]]), null))).toEqual({ track_id: 4 });
  });

  it("never plays a song known only by name", () => {
    expect(statRow(song, new Map(), null).unavailable).toBe(true);
  });
});
