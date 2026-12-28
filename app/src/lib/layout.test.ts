import { describe, expect, it } from "vitest";
import { atHome, DEFAULT_SNAPSHOT, dock, isOut, nudgePanel, popOut, putBack, READY_LAYOUTS, stacks, DEFAULT_LAYOUT, DEFAULT_LOOK, fitBox, movePiece, nudge, PIECE_NAMES, piecesIn, readLayout, readLook, sameSnapshot, setFloat, setHidden, ZONES, type Layout, type ZoneId, setTopPages, topPages } from "./layout";

const all = () => true;

describe("layout", () => {
  it("is in the default order with nothing stored", () => {
    for (const z of Object.keys(ZONES) as ZoneId[]) expect(piecesIn(DEFAULT_LAYOUT, z)).toEqual(ZONES[z]);
  });

  it("names every piece", () => {
    for (const p of Object.values(ZONES).flat()) expect(PIECE_NAMES[p]).toBeTruthy();
  });

  it("moves a piece within its list, and stores nothing once it's back", () => {
    const l = movePiece(DEFAULT_LAYOUT, "card.next", "cards", "card.cover");
    expect(piecesIn(l, "cards")[0]).toBe("card.next");
    const back = movePiece(l, "card.next", "cards", null);
    expect(back).toEqual(DEFAULT_LAYOUT);
  });

  it("moves a player bar button to another group, and only there", () => {
    const l = movePiece(DEFAULT_LAYOUT, "bar.queue", "barCenter", "bar.play");
    expect(piecesIn(l, "barCenter")).toEqual(["bar.shuffle", "bar.previous", "bar.queue", "bar.play", "bar.next", "bar.repeat"]);
    expect(piecesIn(l, "barRight")).not.toContain("bar.queue");
    // A card has no place in the player bar.
    expect(movePiece(l, "card.cover", "barRight", null)).toBe(l);
  });

  it("puts a piece it has never seen in its default place", () => {
    // Saved before Discover existed, with History moved out of the menu.
    const old = readLayout({ zones: { pages: ["page.history", "page.songs", "page.later"], morePages: ["page.stats", "page.downloads", "page.resolve"] } });
    expect(piecesIn(old, "pages")).toEqual(["page.history", "page.songs", "page.later", "page.discover"]);
    expect(piecesIn(old, "morePages")).toEqual(["page.stats", "page.downloads", "page.resolve"]);
  });

  it("gives every page an icon, or only the main ones, and leaves the rest alone", () => {
    expect(topPages(DEFAULT_LAYOUT)).toBe("all");
    const moved = movePiece(movePiece(DEFAULT_LAYOUT, "page.discover", "pages", "page.songs"), "bar.queue", "barCenter", null);
    const main = setTopPages(moved, "main");
    expect(piecesIn(main, "pages")).toEqual(["page.discover", "page.songs", "page.later"]);
    expect([topPages(main), piecesIn(main, "barCenter").at(-1)]).toEqual(["main", "bar.queue"]);
    expect(topPages(movePiece(main, "page.stats", "pages", null))).toBeNull();
    expect(setTopPages(setTopPages(DEFAULT_LAYOUT, "main"), "all")).toEqual(DEFAULT_LAYOUT);
  });

  it("keeps Play and Settings on screen", () => {
    expect(setHidden(DEFAULT_LAYOUT, "top.settings", true)).toBe(DEFAULT_LAYOUT);
    expect(setHidden(DEFAULT_LAYOUT, "bar.play", true)).toBe(DEFAULT_LAYOUT);
    expect(readLayout({ hidden: ["bar.play", "bar.repeat"] }).hidden).toEqual(["bar.repeat"]);
  });

  it("steps a piece past hidden ones and into the next group", () => {
    const shown = (p: string) => p !== "bar.bass" && p !== "bar.discord";
    // Discord and the bass button aren't on screen: one step passes both.
    let l = nudge(DEFAULT_LAYOUT, "bar.waveform", "barExtras", -1, shown);
    expect(piecesIn(l, "barExtras")[0]).toBe("bar.waveform");
    l = nudge(l, "bar.waveform", "barExtras", -1, shown);
    expect(piecesIn(l, "barCenter").at(-1)).toBe("bar.waveform");
    // Nothing is left of the first piece of the first group.
    expect(nudge(DEFAULT_LAYOUT, "bar.rating", "barLeft", -1, all)).toBe(DEFAULT_LAYOUT);
  });

  it("drops what it can't read", () => {
    expect(readLayout(null)).toEqual(DEFAULT_LAYOUT);
    expect(readLayout("x")).toEqual(DEFAULT_LAYOUT);
    const l = readLayout({
      zones: { cards: ["card.next", "card.gone", "card.next", 4], nowhere: ["page.songs"] },
      hidden: ["what", "card.lyrics", "card.lyrics"],
      floats: { "panel.playing": { x: 1, y: 2, w: "wide", h: 3 }, "panel.page": { x: 0, y: 0, w: 1, h: 1 } },
    });
    expect(piecesIn(l, "cards")).toHaveLength(ZONES.cards.length);
    expect(l.hidden).toEqual(["card.lyrics"]);
    expect(l.floats).toEqual({});
    expect(readLook({ panelHidden: "yes", rightWidth: 400, nowPlaying: false })).toEqual({ ...DEFAULT_LOOK, rightWidth: 400, nowPlaying: false });
  });

  it("keeps a floating panel inside the window", () => {
    const win = { w: 1000, h: 700 };
    const min = { w: 220, h: 180 };
    expect(fitBox({ x: 900, y: -20, w: 320, h: 520 }, win, min)).toEqual({ x: 680, y: 0, w: 320, h: 520 });
    expect(fitBox({ x: 10, y: 10, w: 50, h: 5000 }, win, min)).toEqual({ x: 10, y: 0, w: 220, h: 700 });
  });

  it("tells layouts apart by what they show", () => {
    const at = (layout: Layout) => ({ layout, look: DEFAULT_LOOK });
    const spelledOut = readLayout({ zones: { tabs: [...ZONES.tabs] } });
    expect(sameSnapshot(at(DEFAULT_LAYOUT), at(spelledOut))).toBe(true);
    expect(sameSnapshot(at(DEFAULT_LAYOUT), at(setFloat(DEFAULT_LAYOUT, "panel.playing", { x: 1, y: 1, w: 300, h: 300 })))).toBe(false);
    expect(sameSnapshot(at(DEFAULT_LAYOUT), { layout: DEFAULT_LAYOUT, look: { ...DEFAULT_LOOK, bassStrip: true } })).toBe(false);
  });
});

describe("parts of Now Playing in panels of their own", () => {
  const lyrics = popOut(DEFAULT_LAYOUT, "card.lyrics");

  it("pops one out beside Now Playing, and leaves nothing stored once it's back", () => {
    expect(stacks(lyrics)).toEqual([["panel.library"], ["panel.page"], ["card.lyrics"], ["panel.playing"]]);
    expect(isOut(lyrics, "card.lyrics")).toBe(true);
    expect(piecesIn(lyrics, "cards")).not.toContain("card.lyrics");
    const sized = { ...lyrics, widths: { "card.lyrics": 420 } };
    expect(movePiece(sized, "card.lyrics", "cards", "card.soundcloud")).toEqual(DEFAULT_LAYOUT);
    expect(putBack(setFloat(sized, "card.lyrics", { x: 1, y: 2, w: 300, h: 300 }), "card.lyrics")).toEqual(DEFAULT_LAYOUT);
  });

  it("docks a panel on each side of another, and undocks it from its stack", () => {
    const below = dock(DEFAULT_LAYOUT, "card.next", "panel.library", "below");
    expect(stacks(below)[0]).toEqual(["panel.library", "card.next"]);
    expect(stacks(dock(below, "card.lyrics", "panel.library", "above"))[0]).toEqual(["card.lyrics", "panel.library", "card.next"]);
    expect(stacks(dock(below, "card.next", "panel.library", "left")).slice(0, 2)).toEqual([["card.next"], ["panel.library"]]);
    // The first of a stack leaves: the one under it takes the column.
    expect(stacks(dock(below, "panel.library", "panel.playing", "right"))).toEqual([["card.next"], ["panel.page"], ["panel.playing"], ["panel.library"]]);
    expect(dock(below, "card.next", "card.next", "left")).toBe(below);
  });

  it("docking a floating panel stops it floating", () => {
    const l = setFloat(lyrics, "card.lyrics", { x: 1, y: 2, w: 300, h: 300 });
    expect(dock(l, "card.lyrics", "panel.page", "below").floats).toEqual({});
  });

  it("the arrow keys move one into the stack beside it, and out again", () => {
    const down = nudgePanel(lyrics, "card.lyrics", "below", all);
    expect(stacks(down)[1]).toEqual(["panel.page", "card.lyrics"]);
    expect(stacks(nudgePanel(down, "card.lyrics", "above", all))[1]).toEqual(["card.lyrics", "panel.page"]);
    expect(stacks(nudgePanel(down, "card.lyrics", "right", all))).toEqual(stacks(lyrics));
    expect(nudgePanel(lyrics, "panel.library", "left", all)).toBe(lyrics);
  });

  it("goes back to its usual place in Now Playing while its panel has no room", () => {
    expect(piecesIn(atHome(lyrics, ["card.lyrics"]), "cards")).toEqual(ZONES.cards);
    expect(atHome(lyrics, [])).toBe(lyrics);
  });

  it("reads back stacks and sizes, and drops what can't be", () => {
    const l = { ...dock(lyrics, "card.next", "card.lyrics", "below"), widths: { "card.lyrics": 380 }, heights: { "card.next": 0.5 }, density: "roomy", bar: "slim" } as Layout;
    expect(readLayout(JSON.parse(JSON.stringify(l)))).toEqual(l);
    const odd = readLayout({ under: ["nope"], widths: { "card.lyrics": -4, nope: 3 }, heights: { "card.next": "x" }, density: "huge", bar: 3 });
    expect(odd).toEqual(DEFAULT_LAYOUT);
  });

  it("ready-made layouts differ from the default and each other, and are read back whole", () => {
    const every = [DEFAULT_SNAPSHOT, ...READY_LAYOUTS];
    every.forEach((a, i) => every.forEach((b, j) => expect(sameSnapshot(a, b)).toBe(i === j)));
    for (const r of READY_LAYOUTS) expect(sameSnapshot({ layout: readLayout(r.layout), look: readLook(r.look) }, r)).toBe(true);
  });
});
