import { describe, expect, it } from "vitest";
import { availableScreens, panelScreens } from "./modules";
import { visibleRange } from "./virtual";

describe("modules decide which screens exist", () => {
  it("has no Downloads screen when the module is off", () => {
    expect(availableScreens([]).map((s) => s.id)).toEqual(["songs"]);
  });

  it("adds Downloads when the module is on", () => {
    expect(panelScreens(["downloads"]).map((s) => s.id)).toEqual(["songs", "downloads"]);
  });

  it("has Search only with the search module, and Settings only when a module has settings", () => {
    expect(availableScreens(["search"]).map((s) => s.id)).toEqual(["songs", "search", "artist", "release", "webplaylist"]);
    expect(availableScreens(["downloads"]).map((s) => s.id)).toEqual(["songs", "downloads", "settings"]);
    expect(panelScreens(["search", "downloads"]).map((s) => s.id)).toEqual(["songs", "downloads"]);
  });

  it("has the playlist screen only with the playlists module, outside the screen list", () => {
    // Import takes Murmur playlist files.
    expect(availableScreens(["playlists"]).map((s) => s.id)).toEqual(["songs", "playlist", "folder", "import"]);
    expect(panelScreens(["playlists"]).map((s) => s.id)).toEqual(["songs"]);
  });

  it("has Listen later in the panel only with the later module", () => {
    expect(panelScreens(["later"]).map((s) => s.id)).toEqual(["songs", "later"]);
    expect(panelScreens(["downloads", "later"]).map((s) => s.id)).toEqual(["songs", "downloads", "later"]);
  });

  it("ignores modules it has no screens for", () => {
    expect(availableScreens(["not-a-module"]).map((s) => s.id)).toEqual(["songs"]);
  });

  it("has Import and Settings with Last.fm alone, and nothing else of it", () => {
    expect(availableScreens(["lastfm"]).map((s) => s.id)).toEqual(["songs", "import", "settings"]);
    expect(panelScreens(["lastfm"]).map((s) => s.id)).toEqual(["songs"]);
    expect(availableScreens(["listenbrainz"]).map((s) => s.id)).toEqual(["songs", "import", "settings"]);
  });
});

describe("virtual list", () => {
  it("renders only rows near the viewport", () => {
    expect(visibleRange(0, 520, 52, 3000)).toEqual({ start: 0, end: 19 });
    const mid = visibleRange(52 * 1000, 520, 52, 3000);
    expect(mid.start).toBe(992);
    expect(mid.end).toBe(1019);
    expect(visibleRange(52 * 2995, 520, 52, 3000).end).toBe(3000);
    expect(visibleRange(0, 520, 52, 0)).toEqual({ start: 0, end: 0 });
  });
});
