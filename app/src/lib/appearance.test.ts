import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { Appearance, layTokens } from "./appearance.svelte";
import { View } from "./view.svelte";

beforeEach(() => localStorage.clear());
afterEach(() => layTokens({}));

describe("the look on the page", () => {
  it("lays a look's tokens and takes off the last one's", () => {
    const style = document.documentElement.style;
    layTokens({ "color-bg": "#123456", "panel-gap": "12px" });
    layTokens({ "color-bg": "#654321" });
    expect(style.getPropertyValue("--color-bg")).toBe("#654321");
    expect(style.getPropertyValue("--panel-gap")).toBe("");
  });

  it("follows the playing cover, and is dark with its own color in the full view", () => {
    const view = new View();
    const a = new Appearance(view);
    a.cover = "hsl(50 75% 70%)";
    expect(a.accent).toBe("hsl(50 75% 70%)");
    view.setTheme("cover");
    const yellow = a.look.tokens["color-bg"];
    a.cover = "hsl(220 75% 70%)";
    expect(a.look.tokens["color-bg"]).not.toBe(yellow);
    view.setTheme("light");
    expect(a.accent).not.toBe("hsl(220 75% 70%)");
    view.fullScreen = true;
    expect([a.night, a.accent]).toEqual([true, "hsl(220 75% 70%)"]);
  });
});
