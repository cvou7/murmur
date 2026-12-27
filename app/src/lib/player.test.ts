import { describe, expect, it } from "vitest";
import { formatTime, linkKey, nextRepeat, Player } from "./player.svelte";
import { keyAction } from "./keys";
import { accentFromPixels } from "./accent";
import { barHeights } from "./waveform";

describe("player helpers", () => {
  it("formats times", () => {
    expect(formatTime(0)).toBe("0:00");
    expect(formatTime(65.9)).toBe("1:05");
    expect(formatTime(3725)).toBe("1:02:05");
    expect(formatTime(null)).toBe("0:00");
  });

  it("cycles repeat off, all, one", () => {
    expect(nextRepeat("off")).toBe("all");
    expect(nextRepeat("all")).toBe("one");
    expect(nextRepeat("one")).toBe("off");
  });

  it("moves the position on between updates only while playing", () => {
    const p = new Player();
    p.view = {
      current: null,
      index: null,
      position: 10,
      duration: 12,
      playing: true,
      loading: false,
      starting: false,
      volume: 80,
      muted: false,
      shuffle: false,
      repeat: "off",
      has_next: false,
      queue_length: 0,
      queue_version: 1,
      error: null,
    };
    p.position = 10;
    p.positionAt = 1000;
    expect(p.positionNow(2500)).toBe(11.5);
    expect(p.positionNow(9000)).toBe(12);
    p.view.playing = false;
    expect(p.positionNow(2500)).toBe(10);
  });

  it("knows a song by its link in any form", () => {
    const id = linkKey("https://www.youtube.com/watch?v=dQw4w9WgXcQ");
    expect(linkKey("https://music.youtube.com/watch?v=dQw4w9WgXcQ&list=OLAK5uy_abc")).toBe(id);
    expect(linkKey("https://youtu.be/dQw4w9WgXcQ?si=x")).toBe(id);
    expect(linkKey("https://m.youtube.com/watch?v=dQw4w9WgXcQ")).toBe(id);
    expect(linkKey("https://www.youtube.com/watch?v=other")).not.toBe(id);
    expect(linkKey("https://soundcloud.com/Artist/Song?in=x/sets/y")).toBe(linkKey("https://soundcloud.com/artist/song/"));
  });

  it("finds the playing stream on an album page", () => {
    const p = new Player();
    p.view = {
      current: { uid: 1, kind: "stream", url: "https://music.youtube.com/watch?v=abc", title: "t", artist: null, duration: null, cover_url: null },
      index: 0,
      position: 0,
      duration: null,
      playing: true,
      loading: false,
      starting: false,
      volume: 80,
      muted: false,
      shuffle: false,
      repeat: "off",
      has_next: false,
      queue_length: 1,
      queue_version: 1,
      error: null,
    };
    expect(p.isCurrentSong({ source_url: "https://music.youtube.com/watch?v=abc&list=OLAK5uy_x" })).toBe(true);
    expect(p.isCurrentSong({ source_url: "https://music.youtube.com/watch?v=abd&list=OLAK5uy_x" })).toBe(false);
  });
});

describe("keyboard", () => {
  const key = (k: string, extra: Partial<KeyboardEvent> = {}) =>
    keyAction({ key: k, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, repeat: false, target: document.body, ...extra });

  it("maps the player keys", () => {
    expect(key(" ")).toBe("toggle");
    expect(key("ArrowLeft")).toBe("seek-back");
    expect(key("ArrowRight")).toBe("seek-forward");
    expect(key("ArrowLeft", { ctrlKey: true })).toBe("previous");
    expect(key("ArrowRight", { ctrlKey: true })).toBe("next");
    expect(key("a")).toBeNull();
  });

  it("leaves text fields alone", () => {
    const input = document.createElement("input");
    const area = document.createElement("textarea");
    expect(key(" ", { target: input })).toBeNull();
    expect(key("ArrowLeft", { target: area })).toBeNull();
  });
});

describe("cover accent", () => {
  it("picks the vivid color and brightens it", () => {
    const px: number[] = [];
    for (let i = 0; i < 100; i++) px.push(10, 10, 10, 255); // dark background
    for (let i = 0; i < 30; i++) px.push(200, 40, 40, 255); // red
    const a = accentFromPixels(px);
    expect(a).toMatch(/^hsl\((35\d|[0-9]|1\d) /);
  });

  it("has none for a grey image", () => {
    const px: number[] = [];
    for (let i = 0; i < 100; i++) px.push(128, 128, 128, 255);
    expect(accentFromPixels(px)).toBeNull();
  });
});

describe("waveform bars", () => {
  it("groups peaks to fit, as levels scaled to the loudest", () => {
    const peaks = [0, 50, 100, 200, 100, 50];
    expect(barHeights(peaks, 3)).toEqual([Math.sqrt(1 / 6), 1, Math.sqrt(1 / 2)]);
    // Half the power of the loudest bar stands at 71%, and one hit doesn't set a bar.
    expect(barHeights([200, 200, 200, 0], 2)).toEqual([1, Math.sqrt(1 / 2)]);
    expect(barHeights([], 4)).toEqual([]);
  });

  it("Ctrl+L locates the playing song", () => {
    const k = (key: string, ctrlKey = false) => keyAction({ key, ctrlKey, metaKey: false, altKey: false, shiftKey: false, target: null, repeat: false });
    expect(k("l", true)).toBe("locate");
    expect(k("L", true)).toBe("locate");
    expect(k("l")).toBeNull();
  });
});
