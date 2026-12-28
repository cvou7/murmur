// Color sums for the themes: OKLCH, where a step in lightness looks the same
// size in every hue, and the contrast ratio that decides if text reads.

export type Rgb = [number, number, number];
/** Lightness 0 to 1, chroma from 0, hue in degrees. */
export type Lch = [number, number, number];

const toGamma = (x: number) => (x <= 0.0031308 ? 12.92 * x : 1.055 * x ** (1 / 2.4) - 0.055);
const toLinear = (x: number) => (x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4);

function linear(l: number, c: number, h: number): Rgb {
  const a = c * Math.cos((h * Math.PI) / 180);
  const b = c * Math.sin((h * Math.PI) / 180);
  const x = (l + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const y = (l - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const z = (l - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [
    4.0767416621 * x - 3.3077115913 * y + 0.2309699292 * z,
    -1.2684380046 * x + 2.6097574011 * y - 0.3413193965 * z,
    -0.0041960863 * x - 0.7034186147 * y + 1.707614701 * z,
  ];
}

/** The screen color (0 to 255), less vivid where the screen can't show it. */
export function fromLch(l: number, c: number, h: number): Rgb {
  l = Math.min(1, Math.max(0, l));
  let v = linear(l, c, h);
  while (c > 0 && v.some((x) => x < -0.0005 || x > 1.0005)) {
    c -= 0.004;
    v = linear(l, Math.max(0, c), h);
  }
  return v.map((x) => toGamma(Math.min(1, Math.max(0, x))) * 255) as Rgb;
}

export function toLch(color: Rgb): Lch {
  const [r, g, b] = color.map((x) => toLinear(x / 255));
  const x = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const y = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const z = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  const l = 0.2104542553 * x + 0.793617785 * y - 0.0040720468 * z;
  const a = 1.9779984951 * x - 2.428592205 * y + 0.4505937099 * z;
  const bb = 0.0259040371 * x + 0.7827717662 * y - 0.808675766 * z;
  return [l, Math.hypot(a, bb), ((Math.atan2(bb, a) * 180) / Math.PI + 360) % 360];
}

/** Reads `#rrggbb`, `#rgb` (with or without the #) and `hsl(h s% l%)`; null for anything else. */
export function parseColor(text: string): Rgb | null {
  const t = text.trim();
  const short = /^#?([0-9a-f])([0-9a-f])([0-9a-f])$/i.exec(t);
  if (short) return short.slice(1).map((x) => parseInt(x + x, 16)) as Rgb;
  const long = /^#?([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(t);
  if (long) return long.slice(1).map((x) => parseInt(x, 16)) as Rgb;
  const hsl = /^hsl\(\s*([\d.]+)[\s,]+([\d.]+)%[\s,]+([\d.]+)%\s*\)$/i.exec(t);
  if (!hsl) return null;
  const [h, s, l] = [Number(hsl[1]), Number(hsl[2]) / 100, Number(hsl[3]) / 100];
  const k = (n: number) => (n + h / 30) % 12;
  const f = (n: number) => l - s * Math.min(l, 1 - l) * Math.max(-1, Math.min(k(n) - 3, 9 - k(n), 1));
  return [f(0) * 255, f(8) * 255, f(4) * 255];
}

export const hex = (c: Rgb) => "#" + c.map((x) => Math.round(x).toString(16).padStart(2, "0")).join("");

export const rgba = (c: Rgb, a: number) => `rgba(${c.map(Math.round).join(", ")}, ${Math.round(a * 1000) / 1000})`;

const luminance = (c: Rgb) => {
  const [r, g, b] = c.map((x) => toLinear(x / 255));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};

/** 1 (the same) to 21 (black on white). Small text needs 4.5. */
export function contrast(a: Rgb, b: Rgb): number {
  const x = luminance(a);
  const y = luminance(b);
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}

/** `top` at `alpha` over `under`. */
export const over = (top: Rgb, alpha: number, under: Rgb) => top.map((x, i) => x * alpha + under[i] * (1 - alpha)) as Rgb;

/** Hue in degrees, saturation and value 0 to 1: what the color picker's square and strip show. */
export function toHsv([r, g, b]: Rgb): [number, number, number] {
  const max = Math.max(r, g, b);
  const d = max - Math.min(r, g, b);
  let h = 0;
  if (d) h = max === r ? ((g - b) / d + 6) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return [h * 60, max ? d / max : 0, max / 255];
}

export function fromHsv(h: number, s: number, v: number): Rgb {
  const f = (n: number) => {
    const k = (n + h / 60) % 6;
    return (v - v * s * Math.max(0, Math.min(k, 4 - k, 1))) * 255;
  };
  return [f(5), f(3), f(1)];
}
