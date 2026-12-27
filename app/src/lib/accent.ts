// The accent color of a cover: its most vivid color, made bright enough to
// read on the dark theme. Used sparingly: the waveform's played part and the
// playing row.

/** Picks the accent from RGBA pixels. Null when the image has no color at all. */
export function accentFromPixels(data: ArrayLike<number>): string | null {
  // Hue buckets weighted by how vivid each pixel is.
  const buckets = new Array(36).fill(0).map(() => ({ w: 0, r: 0, g: 0, b: 0 }));
  for (let i = 0; i + 3 < data.length; i += 4) {
    const [r, g, b, a] = [data[i], data[i + 1], data[i + 2], data[i + 3]];
    if (a < 128) continue;
    const { h, s, l } = toHsl(r, g, b);
    if (s < 0.2 || l < 0.12 || l > 0.92) continue;
    const w = s * (1 - Math.abs(l - 0.5) * 1.6);
    if (w <= 0) continue;
    const bucket = buckets[Math.floor(h / 10) % 36];
    bucket.w += w;
    bucket.r += r * w;
    bucket.g += g * w;
    bucket.b += b * w;
  }
  const best = buckets.reduce((a, b) => (b.w > a.w ? b : a));
  if (best.w < 0.5) return null;
  const { h, s, l } = toHsl(best.r / best.w, best.g / best.w, best.b / best.w);
  // Readable on near-black, never neon.
  const ss = Math.min(s, 0.75);
  const ll = Math.min(Math.max(l, 0.6), 0.78);
  return `hsl(${Math.round(h)} ${Math.round(ss * 100)}% ${Math.round(ll * 100)}%)`;
}

export function toHsl(r: number, g: number, b: number): { h: number; s: number; l: number } {
  r /= 255;
  g /= 255;
  b /= 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const l = (max + min) / 2;
  if (max === min) return { h: 0, s: 0, l };
  const d = max - min;
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
  let h: number;
  if (max === r) h = (g - b) / d + (g < b ? 6 : 0);
  else if (max === g) h = (b - r) / d + 2;
  else h = (r - g) / d + 4;
  return { h: h * 60, s, l };
}

/** `t` of the way (0 to 1) from one accent to another, going the short way round the color wheel. */
export function blendHsl(from: string, to: string, t: number): string {
  const parts = (c: string) => c.match(/[\d.]+/g)?.map(Number);
  const a = parts(from);
  const b = parts(to);
  if (t >= 1 || a?.length !== 3 || b?.length !== 3) return to;
  const mix = (x: number, y: number) => x + (y - x) * Math.max(t, 0);
  const turn = ((b[0] - a[0] + 540) % 360) - 180;
  const hue = (mix(a[0], a[0] + turn) + 360) % 360;
  return `hsl(${Math.round(hue)} ${Math.round(mix(a[1], b[1]))}% ${Math.round(mix(a[2], b[2]))}%)`;
}

const cache = new Map<string, Promise<string | null>>();

/** Loads an image and reads its accent. Null when it can't be read. */
export function accentOf(src: string): Promise<string | null> {
  let p = cache.get(src);
  if (!p) {
    p = new Promise((resolve) => {
      const img = new Image();
      // The backend allows the app's origin, so the canvas can read the pixels.
      img.crossOrigin = "anonymous";
      img.onload = () => {
        try {
          const size = 32;
          const canvas = document.createElement("canvas");
          canvas.width = size;
          canvas.height = size;
          const ctx = canvas.getContext("2d");
          if (!ctx) return resolve(null);
          ctx.drawImage(img, 0, 0, size, size);
          resolve(accentFromPixels(ctx.getImageData(0, 0, size, size).data));
        } catch {
          resolve(null);
        }
      };
      img.onerror = () => resolve(null);
      // Its own address, so a copy cached by an <img> without CORS headers
      // isn't reused for this read.
      img.src = src + (src.includes("?") ? "&" : "?") + "accent";
    });
    cache.set(src, p);
    if (cache.size > 200) cache.delete(cache.keys().next().value as string);
  }
  return p;
}
