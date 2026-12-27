import { describe, expect, it } from "vitest";
import { locateTarget, placeFrom, revealPlaying } from "./locate";
import type { QueueItem } from "./types";
import type { ScreenId } from "./modules";

const ALL: ScreenId[] = ["songs", "downloads", "search", "artist", "release", "playlist", "folder", "autoplaylist", "later", "battle", "settings"];
const track: QueueItem = { uid: 1, kind: "track", track_id: 7, title: "A", artist: null, duration: 1, cover_url: null };
const stream: QueueItem = {
  uid: 2,
  kind: "stream",
  url: "https://soundcloud.com/a/b",
  title: "B",
  artist: null,
  duration: 1,
  cover_url: null,
  pages: { release: { site: "soundcloud", id: "a/sets/c" } },
};

describe("locate playing song", () => {
  it("goes back to the list a queue was played from", () => {
    expect(placeFrom({ screen: "playlist", playlist: { id: 3, name: "Gym" } }, ALL)).toEqual({ screen: "playlist", playlist: { id: 3, name: "Gym" } });
    expect(placeFrom({ screen: "autoplaylist", auto: { id: 7 } }, ALL)).toEqual({ screen: "autoplaylist", auto: { id: 7, name: null } });
    expect(placeFrom({ screen: "autoplaylist", auto: { id: 7 } }, ALL, { auto: () => false })).toBeNull();
    expect(placeFrom({ screen: "folder", folder: { id: 2 } }, ALL)).toEqual({ screen: "folder", folder: { id: 2, name: null } });
    expect(placeFrom({ screen: "search", query: "jid", source: "songs" }, ALL)).toEqual({ screen: "search", query: "jid", source: "songs" });
    expect(placeFrom({ screen: "release", page: { site: "youtube", id: "MPRE" } }, ALL)).toEqual({ screen: "release", page: { site: "youtube", id: "MPRE" } });
    expect(placeFrom({ screen: "songs" }, ALL)).toEqual({ screen: "songs" });
  });

  it("never goes to a place that's gone, malformed, off or not a list", () => {
    const exists = { playlist: (id: number) => id === 3 };
    expect(placeFrom({ screen: "playlist", playlist: { id: 9 } }, ALL, exists)).toBeNull();
    expect(placeFrom({ screen: "playlist" }, ALL)).toBeNull();
    expect(placeFrom({ screen: "search", query: " " }, ALL)).toBeNull();
    expect(placeFrom({ screen: "battle", battle: { id: 1 } }, ALL)).toBeNull();
    expect(placeFrom({ screen: "settings" }, ALL)).toBeNull();
    expect(placeFrom({ screen: "later" }, ["songs"])).toBeNull();
    expect(placeFrom("songs", ALL)).toBeNull();
    expect(placeFrom(null, ALL)).toBeNull();
  });

  it("falls back to the song's album, then Songs", () => {
    expect(locateTarget(null, stream, ALL)).toEqual({ screen: "release", page: { site: "soundcloud", id: "a/sets/c" } });
    expect(locateTarget(null, track, ALL)).toEqual({ screen: "songs" });
    expect(locateTarget({ screen: "playlist", playlist: { id: 9 } }, track, ALL, { playlist: () => false })).toEqual({ screen: "songs" });
    expect(locateTarget(null, { ...stream, pages: undefined }, ALL)).toBeNull();
    expect(locateTarget({ screen: "songs" }, null, ALL)).toBeNull();
  });

  it("scrolls to the playing row once it shows up, and gives up after a while", async () => {
    const root = document.createElement("div");
    const row = document.createElement("div");
    let scrolled = 0;
    row.scrollIntoView = () => void scrolled++;
    setTimeout(() => {
      row.setAttribute("aria-current", "true");
      root.appendChild(row);
    }, 150);
    expect(await revealPlaying(root, 2000)).toBe(true);
    expect(scrolled).toBe(1);
    expect(await revealPlaying(document.createElement("div"), 150)).toBe(false);
  });
});
