import { describe, expect, it } from "vitest";
import { contrast, fromHsv, hex, over, parseColor, toHsv, type Rgb } from "./color";
import { coverMain, look, SLIDERS, SURFACES, THEMES, tuned, type Choice, type Surface, type Tuning } from "./theme";

const choice = (c: Partial<Choice> = {}): Choice => ({ theme: "dark", surface: "solid", tuning: {}, main: "#12343b", accent: "#f08a5d", cover: null, ...c });

function read(v: string): { color: Rgb; alpha: number } {
  const m = /^rgba\((\d+), (\d+), (\d+), ([\d.]+)\)$/.exec(v);
  return m ? { color: [+m[1], +m[2], +m[3]], alpha: +m[4] } : { color: parseColor(v)!, alpha: 1 };
}

/** The colors text lands on, over the worst cover there could be on glass. */
function grounds(t: Record<string, string>, dark: boolean): Rgb[] {
  const bg = read(t["color-bg"]).color;
  if (!t["glass-cover"]) return ["color-bg", "color-surface", "color-surface-raised", "color-surface-hover", "color-surface-active"].map((n) => read(t[n]).color);
  const f = (name: string) => Number(new RegExp(`${name}\\(([\\d.]+)`).exec(t["glass-cover"])?.[1] ?? 1);
  const v = dark ? 255 * f("brightness") : (0.5 - 0.5 * f("contrast")) * f("brightness") * 255;
  const cover: Rgb = [v, v, v];
  const shades = [...t["glass-shade"].matchAll(/rgba\([^)]*\)/g)].map((m) => over(bg, read(m[0]).alpha, cover));
  const s = read(t["color-surface"]);
  const panel = over(s.color, s.alpha, shades[1]);
  const a = read(t["color-surface-active"]);
  return [...shades, panel, over(a.color, a.alpha, panel)];
}

const at = (s: Surface, end: "min" | "max"): Tuning => ({ [s]: Object.fromEntries(SLIDERS[s].map((x) => [x.id, x[end]])) });

describe("themes", () => {
  it("leave the dark theme on solid panels exactly as tokens.css has it", () => {
    const l = look(choice());
    expect(l.tokens).toEqual({});
    expect(l.accentFor("hsl(20 70% 65%)")).toBe("hsl(20 70% 65%)");
    expect(l.accentFor(null)).toBeNull();
  });

  it("keep every text readable, whatever the color, surface and sliders", () => {
    const steps = ["00", "44", "88", "bb", "ff"];
    const failed: string[] = [];
    for (const { value: surface } of SURFACES)
      for (const tuning of [{}, at(surface, "min"), at(surface, "max")])
        for (const r of steps)
          for (const g of steps)
            for (const b of steps) {
              const l = look(choice({ theme: "custom", surface, tuning, main: `#${r}${g}${b}`, accent: `#${b}${r}${g}` }));
              const on = grounds(l.tokens, l.dark);
              // Tokens are rounded to whole steps of 255, so a hair under is fine.
              const ok = (name: string, need: number) => on.every((x) => contrast(read(l.tokens[name]).color, x) >= need - 0.12);
              const button = contrast(read(l.tokens["color-primary-bg"]).color, read(l.tokens["color-primary-text"]).color);
              if (!ok("color-text", 7) || !ok("color-text-secondary", 4.5) || !ok("color-text-tertiary", 4.5) || !ok("color-accent-fallback", 4.5) || !ok("color-danger", 4.5) || button < 4.4)
                failed.push(`${surface} #${r}${g}${b} ${JSON.stringify(tuning)}`);
            }
    expect(failed).toEqual([]);
    // Thousands of looks: slow CI machines need more than the usual 5 seconds.
  }, 30_000);

  it("show a main color as picked when text can read on it, and say when it had to move", () => {
    expect(look(choice({ theme: "custom", main: "#12343b" })).moved).toBeNull();
    expect(look(choice({ theme: "custom", main: "#7a5cb8" })).moved).toBe("darker");
    expect(look(choice({ theme: "custom", main: "#8fa89a" })).moved).toBe("lighter");
  });

  it("take the accent from the cover unless one was picked, fitted to the page", () => {
    const cover = "hsl(50 75% 70%)";
    const light = look(choice({ theme: "custom", main: "#f8f6f2", accent: null }));
    expect(light.dark).toBe(false);
    const fitted = light.accentFor(cover)!;
    expect(fitted).not.toBe(cover);
    expect(contrast(parseColor(fitted)!, parseColor("#f8f6f2")!)).toBeGreaterThan(4.4);
// Cocoa has its own; Light works like Dark: plain buttons, the cover's color for the rest.
    const cocoa = look(choice({ theme: "cocoa" }));
    expect(cocoa.accentFor(cover)).toBe(cocoa.accentFor(null));
    const plain = look(choice({ theme: "light" }));
    expect(plain.tokens["color-primary-bg"]).toBe(plain.tokens["color-text"]);
    expect(plain.accentFor(cover)).toBe(fitted);
    expect(plain.accentFor(null)).toBeNull();
  });

  it("match the cover with a dark page in its hue, or grey when it has none", () => {
    const [h] = toHsv(parseColor(coverMain("hsl(220 70% 65%)"))!);
    expect(Math.abs(h - 220)).toBeLessThan(20);
    const [, s] = toHsv(parseColor(coverMain(null))!);
    expect(s).toBeLessThan(0.02);
    expect(look(choice({ theme: "cover", cover: "hsl(220 70% 65%)" })).moved).toBeNull();
  });

  it("have a slider value for each surface, held in range", () => {
    expect(tuned({}, "seamless", "gap")).toBe(12);
    expect(tuned({ seamless: { gap: 900 } }, "seamless", "gap")).toBe(28);
    expect(look(choice({ surface: "seamless", tuning: { seamless: { gap: 20 } } })).tokens["panel-gap"]).toBe("20px");
    expect(look(choice({ surface: "outline", tuning: { outline: { line: 3 } } })).tokens["panel-border-width"]).toBe("3px");
  });

  it("more see-through glass holds the cover back instead of the text", () => {
    const bright = (see: number) => Number(/brightness\(([\d.]+)/.exec(look(choice({ surface: "frosted", tuning: { frosted: { see } } })).tokens["glass-cover"])![1]);
    expect(bright(100)).toBeLessThan(bright(20));
  });

  it("each have one name", () => {
    expect(new Set(THEMES.map((t) => t.label)).size).toBe(THEMES.length);
  });
});

describe("colors", () => {
  it("read hex, short hex and hsl, and nothing else", () => {
    expect(parseColor("#ff8000")).toEqual([255, 128, 0]);
    expect(parseColor("f80")).toEqual([255, 136, 0]);
    expect(hex(parseColor("hsl(30 100% 50%)")!)).toBe("#ff8000");
    expect(parseColor("red; background: url(x)")).toBeNull();
  });
  it("go to hue, saturation and value and back", () => {
    for (const c of ["#ff8000", "#12343b", "#ffffff", "#000000", "#c93b80"]) expect(hex(fromHsv(...toHsv(parseColor(c)!)))).toBe(c);
  });
});
