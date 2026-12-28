import { beforeEach, describe, expect, it } from "vitest";
import { View } from "./view.svelte";

describe("view state", () => {
  beforeEach(() => localStorage.clear());

  it("goes back and forward", () => {
    const v = new View();
    v.settle(["songs", "downloads"]);
    expect(v.screen).toBe("songs");
    v.go("downloads");
    expect(v.canBack).toBe(true);
    v.back();
    expect(v.screen).toBe("songs");
    expect(v.canForward).toBe(true);
    v.forward();
    expect(v.screen).toBe("downloads");
  });

  it("reopens on the last screen used", () => {
    const a = new View();
    a.settle(["songs", "downloads"]);
    a.go("downloads");
    const b = new View();
    b.settle(["songs", "downloads"]);
    expect(b.screen).toBe("downloads");
  });

  it("falls back when the last screen's module was turned off", () => {
    const a = new View();
    a.settle(["songs", "downloads"]);
    a.go("downloads");
    const b = new View();
    b.settle(["songs"]);
    expect(b.screen).toBe("songs");
    expect(b.canBack).toBe(false);
  });
});

describe("search in the history", () => {
  beforeEach(() => localStorage.clear());

  it("goes back to the same search and source", () => {
    const v = new View();
    v.settle(["songs", "search"]);
    v.search("radiohead");
    v.setSource("soundcloud");
    // Typing on the Search screen refines the same entry.
    v.search("radiohead weird", { replace: true });
    v.go("songs");
    v.search("bladee");
    expect(v.query).toBe("bladee");
    v.back();
    expect(v.screen).toBe("songs");
    v.back();
    expect(v.screen).toBe("search");
    expect(v.query).toBe("radiohead weird");
    expect(v.source).toBe("soundcloud");
    expect(v.canBack).toBe(true);
    v.back();
    expect(v.screen).toBe("songs");
    expect(v.canBack).toBe(false);
    v.forward();
    expect(v.query).toBe("radiohead weird");
  });

  it("drops Search when the module is turned off", () => {
    const a = new View();
    a.settle(["songs", "search"]);
    a.search("x");
    const b = new View();
    b.settle(["songs"]);
    expect(b.screen).toBe("songs");
  });
});

describe("artist and release pages in the history", () => {
  beforeEach(() => localStorage.clear());
  const all = ["songs", "search", "artist", "release"] as const;

  it("are places Back and Forward return to", () => {
    const v = new View();
    v.settle(all);
    v.search("kenny mason");
    v.openArtist({ site: "youtube", id: "UCWHyQ2-tYWMrWCZH_fpRjDA", name: "Kenny Mason" });
    v.openRelease({ site: "youtube", id: "MPREb_KoDnqehgld3" });
    expect(v.screen).toBe("release");
    v.back();
    expect(v.screen).toBe("artist");
    expect(v.page?.name).toBe("Kenny Mason");
    v.back();
    expect(v.screen).toBe("search");
    expect(v.query).toBe("kenny mason");
    v.forward();
    v.forward();
    expect(v.screen).toBe("release");
    expect(v.page?.id).toBe("MPREb_KoDnqehgld3");
  });

  it("opening the same page twice is one step", () => {
    const v = new View();
    v.settle(all);
    v.openArtist({ site: "soundcloud", id: "kennymason" });
    v.openArtist({ site: "soundcloud", id: "kennymason" });
    v.back();
    expect(v.screen).toBe("songs");
  });

  it("reopens on the last page, and not when search is off", () => {
    const a = new View();
    a.settle(all);
    a.openArtist({ site: "soundcloud", id: "kennymason", name: "KENNY MASON" });
    const b = new View();
    b.settle(all);
    expect(b.screen).toBe("artist");
    expect(b.page?.id).toBe("kennymason");
    const c = new View();
    c.settle(["songs"]);
    expect(c.screen).toBe("songs");
  });
});

describe("how the library panel draws its lists", () => {
  beforeEach(() => localStorage.clear());

  it("is a list until the grid is picked, and stays picked", () => {
    const a = new View();
    expect(a.libraryStyle).toBe("list");
    a.setLibraryList({ libraryStyle: "grid" });
    expect(new View().libraryStyle).toBe("grid");
  });
});

describe("leaving the expanded library", () => {
  beforeEach(() => localStorage.clear());

  it("shrinks for the new screen, and Back expands it again", () => {
    const v = new View();
    v.go("songs");
    v.setLibraryExpanded(true);
    v.openRelease({ site: "local", id: "a", name: "A" });
    expect([v.screen, v.libraryExpanded]).toEqual(["release", false]);
    v.back();
    expect([v.screen, v.libraryExpanded]).toEqual(["songs", true]);
    v.forward();
    expect([v.screen, v.libraryExpanded]).toEqual(["release", false]);
  });

  it("shrinks even for the screen already under it", () => {
    const v = new View();
    v.go("songs");
    v.setLibraryExpanded(true);
    v.go("songs");
    expect(v.libraryExpanded).toBe(false);
    v.back();
    expect(v.libraryExpanded).toBe(true);
    expect(v.here()).toEqual({ screen: "songs" });
  });
});

describe("cover change and waveform", () => {
  beforeEach(() => localStorage.clear());

  it("start plain, and are remembered", () => {
    const v = new View();
    expect([v.coverLook, v.waveMeasure]).toEqual(["fade", "level"]);
    v.setCoverLook("onion");
    v.setWaveMeasure("heard");
    const again = new View();
    expect([again.coverLook, again.waveMeasure]).toEqual(["onion", "heard"]);
  });
});

describe("theme", () => {
  beforeEach(() => localStorage.clear());

  it("is dark until another is picked, and is remembered", () => {
    expect(new View().theme).toBe("dark");
    new View().setTheme("cocoa");
    expect(new View().theme).toBe("cocoa");
  });

  it("frosted glass, once a theme, is a surface under the dark theme now", () => {
    localStorage.setItem("strata.view", JSON.stringify({ theme: "glass" }));
    const v = new View();
    expect([v.theme, v.surface]).toEqual(["dark", "frosted"]);
  });

  it("a theme or surface it doesn't know leaves the app as it starts", () => {
    localStorage.setItem("strata.view", JSON.stringify({ theme: "neon", surface: "grain" }));
    const v = new View();
    expect([v.theme, v.surface]).toEqual(["dark", "solid"]);
  });

  it("keeps the custom colors and each surface's sliders", () => {
    const v = new View();
    v.setCustomMain("#204060");
    v.setCustomAccent(null);
    v.tune("frosted", "blur", 30);
    v.tune("frosted", "see", 40);
    v.tune("outline", "line", 2);
    v.tune("outline", null);
    const again = new View();
    expect([again.customMain, again.customAccent, again.tuning]).toEqual(["#204060", null, { frosted: { blur: 30, see: 40 } }]);
  });
});

describe("a playlist picked inside the expanded library", () => {
  beforeEach(() => localStorage.clear());

  it("opens with the library still expanded, and Back steps through them", () => {
    const v = new View();
    v.go("songs");
    v.setLibraryExpanded(true);
    v.stayExpanded(() => v.openPlaylist({ id: 1, name: "One" }));
    v.stayExpanded(() => v.openPlaylist({ id: 2, name: "Two" }));
    v.stayExpanded(() => v.openPlaylist({ id: 2, name: "Two" }));
    expect([v.screen, v.playlist?.id, v.libraryExpanded]).toEqual(["playlist", 2, true]);
    v.back();
    expect([v.playlist?.id, v.libraryExpanded]).toEqual([1, true]);
    v.back();
    expect([v.screen, v.libraryExpanded]).toEqual(["songs", true]);
  });
});

describe("coming back to a page", () => {
  it("asks for the scroll position each page was left at, and the top for a new visit", () => {
    let at = 0;
    const view = new View();
    view.measure = () => at;
    view.go("songs");
    at = 900;
    view.go("settings");
    expect(view.arrived).toEqual({ top: 0 });
    at = 40;
    view.back();
    expect(view.arrived).toEqual({ top: 900 });
    at = 500;
    view.forward();
    expect(view.arrived).toEqual({ top: 40 });
    view.back();
    expect(view.arrived).toEqual({ top: 500 });
  });

  it("returns to the page under the mini full view where it was", () => {
    let at = 700;
    const view = new View();
    view.measure = () => at;
    view.go("songs");
    view.setMiniFull(true);
    at = 0;
    view.setMiniFull(false);
    expect(view.arrived).toEqual({ top: 700 });
  });
});
