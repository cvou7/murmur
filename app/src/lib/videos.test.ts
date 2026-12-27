import { describe, expect, it } from "vitest";
import { songTime, videoTime } from "./videos.svelte";

// A video with a 10 s intro, and a 5 s skit after the song's first minute.
const SEGMENTS = [
  { from: 0, to: 60, shift: 10 },
  { from: 60, to: 200, shift: 15 },
];

describe("lyrics beside a video", () => {
  it("tells the video's time in the song's", () => {
    expect(songTime(SEGMENTS, 4)).toBe(-1); // the intro: no line yet
    expect(songTime(SEGMENTS, 30)).toBe(20);
    expect(songTime(SEGMENTS, 72)).toBe(60); // the skit holds where the song was
    expect(songTime(SEGMENTS, 90)).toBe(75);
    expect(songTime([], 30)).toBe(-1);
  });

  it("finds a line's place in the video", () => {
    expect(videoTime(SEGMENTS, 20)).toBe(30);
    expect(videoTime(SEGMENTS, 75)).toBe(90);
    expect(videoTime(SEGMENTS, 250)).toBeNull();
  });
});
