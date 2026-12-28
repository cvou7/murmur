import { describe, expect, it } from "vitest";
import { fitting, grid } from "./panelgrid";

describe("panel grid", () => {
  it("cuts rows only where a panel ends, and shares lines that meet", () => {
    const g = grid([["a", "b"], ["page"], ["c", "d"]], (c) => `${c.length}fr`, () => 1);
    expect(g.columns).toBe("2fr var(--panel-gap) 1fr var(--panel-gap) 2fr");
    expect(g.rows).toBe("minmax(0, 500fr) minmax(0, 500fr)");
    expect(g.at.page).toEqual({ column: 3, rows: "1 / 3", under: false });
    expect(g.at.d).toEqual({ column: 5, rows: "2 / 3", under: true });
    expect(g.splits.map((s) => [s.above, s.below])).toEqual([["a", "b"], ["c", "d"]]);
  });

  it("drops the parts farthest from the page first, and never the main panels", () => {
    const columns = [["card.next"], ["panel.library"], ["page"], ["card.lyrics"], ["panel.playing"]];
    const fit = (room: number) => fitting(columns, room, () => 100, (c) => c.includes("page")).flat();
    expect(fit(500)).toHaveLength(5);
    expect(fit(400)).toEqual(["panel.library", "page", "card.lyrics", "panel.playing"]);
    expect(fit(100)).toEqual(["panel.library", "page", "panel.playing"]);
  });
});
