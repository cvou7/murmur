import { describe, expect, it } from "vitest";
import { View } from "./view.svelte";
import { columnMin, clampColumn, columnChoices, DEFAULT_HIDDEN, fitColumns, gridColumns, MAX_COLUMN, MIN_COLUMN, showing } from "./columns";

const both = { plays: true, ratings: true };
const neither = { plays: false, ratings: false };

describe("columns", () => {
  it("offers only what a list can show, and Plays and Rating only with their modules", () => {
    expect(columnChoices("songs", both)).toEqual(["artist", "album", "year", "plays", "rating", "status", "source", "added", "length"]);
    expect(columnChoices("songs", neither)).toEqual(["artist", "album", "year", "status", "source", "added", "length"]);
    expect(columnChoices("playlist", both)).toContain("added");
    expect(columnChoices("folder", both)).not.toContain("added");
  });

  it("hides what's turned off, and Plays and Added when the list is narrow", () => {
    expect(showing("album", "playlist", [], both, false)).toBe(true);
    expect(showing("album", "playlist", ["album"], both, false)).toBe(false);
    expect(showing("plays", "playlist", [], both, true)).toBe(false);
    expect(showing("added", "playlist", [], both, true)).toBe(false);
    expect(showing("album", "playlist", [], both, true)).toBe(true);
    expect(showing("plays", "playlist", [], neither, false)).toBe(false);
    expect(showing("added", "folder", [], both, false)).toBe(false);
  });

  it("builds the grid in column order, only for what shows", () => {
    const grid = gridColumns("lead", { album: "A", plays: "P", length: "L" }, ["album", "plays", "length"], (c) => c !== "plays", "tail");
    expect(grid).toBe("lead A L tail");
  });

  it("Songs starts without lengths; choices are remembered per kind of list", () => {
    localStorage.clear();
    const v = new View();
    expect(v.hiddenOf("songs")).toEqual(DEFAULT_HIDDEN.songs);
    expect(v.hiddenOf("playlist")).toEqual([]);
    v.setColumn("songs", "length", true);
    v.setColumn("songs", "album", false);
    v.setColumn("playlist", "plays", false);
    const again = new View();
    expect(again.hiddenOf("songs")).toEqual(["album"]);
    expect(again.hiddenOf("playlist")).toEqual(["plays"]);
    expect(again.hiddenOf("folder")).toEqual([]);
  });

  it("uses dragged widths, kept per kind of list, and forgets them on reset", () => {
    localStorage.clear();
    const v = new View();
    v.setColumnWidth("playlist", "album", clampColumn(5000));
    v.setColumnWidth("playlist", "length", clampColumn(3));
    const again = new View();
    expect(again.widthsOf("playlist")).toEqual({ album: MAX_COLUMN, length: MIN_COLUMN });
    expect(clampColumn(3, "year")).toBe(columnMin("year"));
    expect(clampColumn(3)).toBe(MIN_COLUMN);
    expect(again.widthsOf("songs")).toEqual({});
    const grid = gridColumns("lead", { album: "A", length: "L" }, ["album", "length"], () => true, "", again.widthsOf("playlist"));
    expect(grid).toBe(`lead ${MAX_COLUMN}px ${MIN_COLUMN}px`);
    again.setColumnWidth("playlist", "album", null);
    expect(new View().widthsOf("playlist")).toEqual({ length: MIN_COLUMN });
  });

  it("keeps Title, Artist and Album readable by giving way, least needed first", () => {
    const on = ["artist", "album", "year", "rating", "status", "source"] as const;
    expect(fitColumns(1200, on)).toEqual({ dropped: new Set(), artistUnder: false });
    // Both side panels open at the default window size.
    expect(fitColumns(650, on)).toEqual({ dropped: new Set(["year", "source"]), artistUnder: true });
    // Unknown width: nothing moves yet.
    expect(fitColumns(0, on)).toEqual({ dropped: new Set(), artistUnder: false });
  });

  it("keeps the sorted column longest, and counts dragged widths", () => {
    const on = ["album", "year", "rating", "status", "source"] as const;
    expect(fitColumns(760, on).dropped).toEqual(new Set(["year"]));
    expect(fitColumns(760, on, {}, "year").dropped).toEqual(new Set(["source"]));
    expect(fitColumns(900, on).dropped.size).toBe(0);
    expect(fitColumns(900, on, { album: 500 }).dropped.size).toBeGreaterThan(0);
  });
});
