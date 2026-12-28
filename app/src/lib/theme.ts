// The app's look, in two halves the user sets apart: the theme is
// its colors, the surface is what its panels are made of. Together they come
// down to a set of design tokens laid over the ones in tokens.css.
//
// A theme is worked out from one main color and, if wanted, an accent. Text
// keeps its contrast on every color and every cover: the colors give way, the
// text never does.
import { contrast, fromLch, hex, over, parseColor, rgba, toLch, type Lch, type Rgb } from "./color";

export type Theme = "dark" | "light" | "cocoa" | "slate" | "cover" | "custom";
export type Surface = "solid" | "frosted" | "liquid" | "seamless" | "outline";

export const THEMES: { value: Theme; label: string }[] = [
  { value: "dark", label: "Dark" },
  { value: "light", label: "Light" },
  { value: "cocoa", label: "Cocoa" },
  { value: "slate", label: "Slate" },
  { value: "cover", label: "Match the cover" },
  { value: "custom", label: "Custom" },
];

export const SURFACES: { value: Surface; label: string }[] = [
  { value: "solid", label: "Solid" },
  { value: "frosted", label: "Frosted glass" },
  { value: "liquid", label: "Liquid glass" },
  { value: "seamless", label: "Seamless" },
  { value: "outline", label: "Outline" },
];

/** What the ready-made themes are worked out from. With no accent, buttons are
 *  plain and the bright color is the playing cover's, as in Dark. */
const PRESETS: Partial<Record<Theme, { main: string; accent: string | null }>> = {
  light: { main: "#f8f6f2", accent: null },
  cocoa: { main: "#1f1812", accent: "#e3b873" },
  slate: { main: "#292e37", accent: "#dfe5ee" },
};

export const CUSTOM_MAIN = "#12343b";
export const CUSTOM_ACCENT = "#f08a5d";

/** One slider under a surface. */
export interface Slider {
  /** Shown after the value. */
  unit: string;
  id: string;
  label: string;
  min: number;
  max: number;
  step: number;
  /** Where it starts. */
  at: number;
}

const glassSliders = (blur: number, most: number, see: number, color: number): Slider[] => [
  { id: "blur", unit: " px", label: "Blur", min: 1, max: most, step: 0.5, at: blur },
  { id: "see", unit: "%", label: "Transparency", min: 0, max: 100, step: 1, at: see },
  { id: "color", unit: "%", label: "Cover color", min: 0, max: 100, step: 1, at: color },
];

export const SLIDERS: Record<Surface, Slider[]> = {
  solid: [],
  frosted: glassSliders(24, 48, 58, 53),
  liquid: [...glassSliders(3.5, 20, 54, 57), { id: "bend", unit: "%", label: "Edge bend", min: 0, max: 100, step: 1, at: 60 }],
  seamless: [{ id: "gap", unit: " px", label: "Spacing", min: 4, max: 28, step: 1, at: 12 }],
  outline: [
    { id: "line", unit: " px", label: "Thickness", min: 1, max: 4, step: 0.5, at: 1 },
    { id: "bright", unit: "%", label: "Brightness", min: 0, max: 100, step: 1, at: 45 },
  ],
};

export type Tuning = Partial<Record<Surface, Record<string, number>>>;

/** A slider's value: the user's, kept in range, or where it starts. */
export function tuned(tuning: Tuning, surface: Surface, id: string): number {
  const s = SLIDERS[surface].find((x) => x.id === id)!;
  const v = tuning[surface]?.[id];
  return typeof v === "number" && Number.isFinite(v) ? Math.min(s.max, Math.max(s.min, v)) : s.at;
}

export const isGlass = (s: Surface) => s === "frosted" || s === "liquid";

export interface Choice {
  theme: Theme;
  surface: Surface;
  tuning: Tuning;
  /** The Custom theme's colors. No accent means the playing cover's. */
  main: string;
  accent: string | null;
  /** The playing cover's color, or null. */
  cover: string | null;
}

export interface Look {
  /** Design tokens to lay over tokens.css, without the leading dashes. */
  tokens: Record<string, string>;
  /** The main color as it's shown, and whether that isn't quite the one picked. */
  shown: string;
  moved: "darker" | "lighter" | null;
  dark: boolean;
  /** What stands in for the playing cover's color on this look. */
  accentFor(cover: string | null): string | null;
}

const WHITE: Rgb = [255, 255, 255];
const BLACK: Rgb = [0, 0, 0];
// Past these a main color leaves too little room for three steps of readable text.
const DARK_MOST = 0.3;
const LIGHT_LEAST = 0.84;

/** The main color a cover gives: its hue, as a dark and quiet page. */
export function coverMain(cover: string | null): string {
  const c = cover && parseColor(cover);
  if (!c) return hex(fromLch(0.24, 0, 0));
  const [, chroma, hue] = toLch(c);
  return hex(fromLch(0.255, Math.min(chroma * 0.5, 0.065), hue));
}

export function look(c: Choice): Look {
  if (c.theme === "dark") return darkLook(c);
  const preset = PRESETS[c.theme];
  const main = preset?.main ?? (c.theme === "cover" ? coverMain(c.cover) : c.main);
  const accent = preset ? preset.accent : c.theme === "cover" ? null : c.accent;
  return colored(parseColor(main) ?? parseColor(CUSTOM_MAIN)!, accent ? parseColor(accent) : null, c);
}

// How strongly the cover shows, as the glass backdrop's filter. `k` (1 to 0)
// holds back the part that would stop text from reading.
function coverFilter(c: Choice, dark: boolean, k: number): string {
  const blur = tuned(c.tuning, c.surface, "blur");
  const color = Math.round(tuned(c.tuning, c.surface, "color") * 3) / 100;
  return dark
    ? `blur(${blur}px) saturate(${color}) brightness(${round(coverBright(c) * k)})`
    : `blur(${blur}px) saturate(${color}) contrast(${round(0.75 * k)}) brightness(1.25)`;
}
const round = (x: number) => Math.round(x * 1000) / 1000;
const coverBright = (c: Choice) => (c.surface === "liquid" ? 0.62 : 0.52);
/** The backdrop's worst pixel for text: a white cover on dark, a black one on light. */
const worstCover = (c: Choice, dark: boolean, k: number): Rgb => {
  const v = dark ? 255 * coverBright(c) * k : Math.min(1, (0.5 - 0.375 * k) * 1.25) * 255;
  return [v, v, v];
};

/** The first `k` whose worst backdrop lets every text read, trying the strongest cover first. */
function holdBack(reads: (k: number) => boolean): number {
  for (let k = 1; k > 0; k -= 0.02) if (reads(k)) return k;
  return 0;
}

const outlineLightness = (c: Choice) => 0.22 + tuned(c.tuning, "outline", "bright") * 0.0045;

/** Shape rather than color: the same on every theme. */
function shape(c: Choice): Record<string, string> {
  if (c.surface === "seamless") return { "panel-gap": `${tuned(c.tuning, "seamless", "gap")}px` };
  if (c.surface === "outline") return { "panel-border-width": `${tuned(c.tuning, "outline", "line")}px`, "card-ring": "inset 0 0 0 1px var(--color-border)" };
  return {};
}

// The dark theme is tokens.css as it stands, so only what the surface changes is here.
function darkLook(c: Choice): Look {
  const t = shape(c);
  const flat = () =>
    Object.assign(t, {
      "color-surface": "#000000",
      "color-sticky": "#000000",
      "color-cover-shade": rgba(BLACK, 0.35),
      "color-banner-shade": rgba(BLACK, 0.72),
    });
  if (c.surface === "seamless") Object.assign(flat(), { "color-border": "transparent" });
  if (c.surface === "outline") {
    const l = outlineLightness(c);
    Object.assign(flat(), {
      "color-surface-raised": "#0b0b0c",
      "color-border": hex(fromLch(l, 0.008, 286)),
      "color-border-strong": hex(fromLch(l + 0.06, 0.008, 286)),
    });
  }
  if (isGlass(c.surface)) {
    const tint: Rgb = [10, 10, 12];
    const alpha = 1 - tuned(c.tuning, c.surface, "see") / 100;
    const tertiary = parseColor("#bebcb9")!;
    const k = holdBack((x) => {
      const cover = worstCover(c, true, x);
      const panel = over(tint, alpha, over(BLACK, 0.25, cover));
      return [over(BLACK, 0.5, cover), panel, over(WHITE, 0.08, panel)].every((b) => contrast(tertiary, b) >= 4.5);
    });
    t["color-surface"] = rgba(tint, alpha);
    t["glass-cover"] = coverFilter(c, true, k);
  }
  return { tokens: t, shown: "#000000", moved: null, dark: true, accentFor: (cover) => cover };
}

function colored(main: Rgb, accent: Rgb | null, c: Choice): Look {
  const [l, chroma, hue] = toLch(main);
  const dark = l < 0.62;
  const used = dark ? Math.min(l, DARK_MOST) : Math.max(l, LIGHT_LEAST);
  const up = dark ? 1 : -1;
  const shade = (n: number) => fromLch(used + n, chroma, hue);
  // On a light page a lift goes down in lightness, and needs less of it.
  const lift = (n: number) => shade(dark ? n : -n * 0.8);
  const ink = dark ? WHITE : BLACK;
  const glass = isGlass(c.surface);
  const flat = c.surface === "seamless" || c.surface === "outline";

  const bg = shade(-0.045);
  const surface = flat ? bg : shade(0);
  const raised = lift(flat ? 0.02 : 0.05);
  const hover = lift(0.08);
  const active = lift(0.12);
  const border = shade(up * 0.06);
  const strong = shade(up * 0.13);

  // Glass: how much of the panel's own color there is, and the page's color
  // over the cover at the top and under the player bar.
  const alpha = glass ? (1 - tuned(c.tuning, c.surface, "see") / 100) ** (dark ? 0.69 : 0.55) : 1;
  const mid = dark ? 0.5 : 0.66;
  const bar = dark ? 0.66 : 0.8;
  // The hardest places text can land.
  const under = (k: number): Rgb[] => {
    if (!glass) return [bg, surface, raised, hover, active];
    const cover = worstCover(c, dark, k);
    const panel = over(surface, alpha, over(bg, mid, cover));
    return [over(bg, bar, cover), over(bg, mid, cover), panel, over(ink, dark ? 0.13 : 0.1, panel)];
  };

  const solve = (from: Lch, need: number, on: Rgb[]): Rgb | null => {
    for (let at = from[0]; at >= 0 && at <= 1; at += up * 0.005) {
      const v = fromLch(at, from[1], from[2]);
      if (on.every((b) => contrast(v, b) >= need)) return v;
    }
    return on.every((b) => contrast(ink, b) >= need) ? ink : null;
  };
  const quiet = Math.min(chroma, 0.02);
  const texts = (k: number) => {
    const on = under(k);
    const text = solve([dark ? 0.93 : 0.26, quiet * 0.6, hue], 7, on);
    const secondary = solve([dark ? (glass ? 0.84 : 0.76) : 0.44, quiet, hue], 5.2, on);
    const tertiary = solve([dark ? (glass ? 0.8 : 0.66) : 0.52, quiet, hue], 4.5, on);
    return text && secondary && tertiary ? { text, secondary, tertiary } : null;
  };
  const k = glass ? holdBack((x) => texts(x) != null) : 1;
  const { text, secondary, tertiary } = texts(k) ?? { text: ink, secondary: ink, tertiary: ink };
  // Colored words, icons and lines: on the page, its panels and the rows in them.
  const read = (color: Rgb) => solve(toLch(color), 4.5, under(k)) ?? ink;

  const own = accent ? read(accent) : null;
  const button = own ?? text;
  const buttonHover = fromLch(...step(toLch(button), up * 0.05));
  const near: Rgb = [14, 14, 16];
  const onButton = contrast(WHITE, button) > contrast(near, button) ? WHITE : near;

  // Shade over a banner, deep enough for the words on it whatever the picture.
  const opposite = dark ? WHITE : BLACK;
  let banner = 0.72;
  while (banner < 1 && contrast(secondary, over(surface, banner, opposite)) < 4.5) banner += 0.01;
  // A blurred cover is already faint (PageHead shows it at .45).
  const faint = over(opposite, 0.45, surface);
  let coverShade = 0.35;
  while (coverShade < 1 && contrast(secondary, over(surface, coverShade, faint)) < 4.5) coverShade += 0.01;

  const danger = read(dark ? [239, 90, 79] : [179, 38, 30]);
  const warning = read(dark ? [224, 166, 59] : [125, 82, 0]);
  const wash = (color: Rgb) => hex(over(color, 0.12, fromLch(used, chroma, hue)));

  const t: Record<string, string> = {
    ...shape(c),
    "color-scheme": dark ? "dark" : "light",
    "color-bg": hex(bg),
    "color-text": hex(text),
    "color-text-secondary": hex(secondary),
    "color-text-tertiary": hex(tertiary),
    "color-text-on-art": hex(secondary),
    "color-text-on-light": hex(onButton),
    "color-primary-bg": hex(button),
    "color-primary-bg-hover": hex(buttonHover),
    "color-primary-text": hex(onButton),
    "color-progress-fill": hex(button),
    "color-focus": hex(button),
    "color-accent-fallback": hex(button),
    "color-wave-unplayed": rgba(text, 0.28),
    "color-wave-hover": rgba(text, 0.5),
    "color-text-selection": rgba(text, 0.2),
    "color-site-mark": hex(text),
    "color-danger": hex(danger),
    "color-danger-hover": hex(fromLch(...step(toLch(danger), up * 0.06))),
    "color-danger-bg": wash(danger),
    "color-warning": hex(warning),
    "color-warning-bg": wash(warning),
    "color-cover-shade": rgba(surface, coverShade),
    "color-banner-shade": rgba(surface, banner),
    "color-frost": rgba(surface, 0.88),
    "color-strip-note": glass ? rgba(surface, 0.88) : hex(bg),
  };
  if (!dark) {
    const soft: Rgb = [40, 36, 30];
    Object.assign(t, {
      "shadow-float": `0 8px 24px ${rgba(soft, 0.2)}`,
      "shadow-art": `0 4px 16px ${rgba(soft, 0.22)}`,
      "color-overlay": rgba(soft, 0.35),
      "text-shadow-on-art": "none",
      "color-art-disc": rgba(WHITE, 0.55),
      "color-art-disc-hover": rgba(WHITE, 0.7),
      "color-art-disc-active": rgba(WHITE, 0.88),
      "lyric-glow": "none",
      "color-lyric-rest-big": rgba(text, 0.4),
      "color-lyric-word-rest": rgba(text, 0.45),
      // Light added to a light page can't be seen, so there it's color.
      "glow-blend": "multiply",
    });
  }
  if (glass) {
    const veil = (a: number) => rgba(ink, dark ? a : a * 0.75);
    Object.assign(t, {
      "color-surface": rgba(surface, alpha),
      "color-surface-raised": veil(0.08),
      "color-surface-hover": veil(0.1),
      "color-surface-active": veil(0.13),
      "color-border": veil(0.09),
      "color-border-strong": veil(0.18),
      "color-locate": veil(0.24),
      "color-progress-track": rgba(ink, 0.18),
      "color-volume-track": rgba(ink, 0.24),
      "color-scrollbar": rgba(ink, 0.2),
      "color-placeholder-art": rgba(ink, 0.08),
      "color-float": rgba(dark ? raised : shade(0.02), 0.94),
      "glass-cover": coverFilter(c, dark, k),
      "glass-shade": `linear-gradient(to bottom, ${rgba(bg, mid + 0.06)} 0%, ${rgba(bg, mid)} 45%, ${rgba(bg, bar)} 100%)`,
      "glass-idle": hex(bg),
    });
  } else {
    // An outline's brightness runs from the page's own color toward its text.
    const out = tuned(c.tuning, "outline", "bright") / 100;
    const line = (n: number) => over(text, n, bg);
    Object.assign(t, {
      "color-surface": hex(surface),
      "color-surface-raised": hex(raised),
      "color-surface-hover": hex(hover),
      "color-surface-active": hex(active),
      "color-border": c.surface === "seamless" ? "transparent" : hex(c.surface === "outline" ? line(0.08 + out * 0.5) : border),
      "color-border-strong": hex(c.surface === "outline" ? line(0.14 + out * 0.5) : strong),
      "color-locate": hex(strong),
      "color-progress-track": hex(strong),
      "color-volume-track": hex(strong),
      "color-scrollbar": hex(strong),
      "color-placeholder-art": hex(active),
      "color-float": hex(dark ? lift(0.05) : shade(0.02)),
    });
  }

  const fitted = new Map<string, string>();
  return {
    tokens: t,
    shown: hex(shade(0)),
    moved: Math.abs(used - l) < 0.005 ? null : used < l ? "darker" : "lighter",
    dark,
    accentFor(cover) {
      if (own) return hex(own);
      const color = cover && parseColor(cover);
      if (!color) return null;
      let v = fitted.get(cover);
      if (!v) fitted.set(cover, (v = hex(read(color))));
      return v;
    },
  };
}

const step = ([l, c, h]: Lch, by: number): Lch => [Math.min(1, Math.max(0, l + by)), c, h];
