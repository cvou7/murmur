// How the old cover turns into the new one during a crossfade.
// The plain fade is CSS; the other looks are drawn here, one frame at a time,
// onto a square canvas over the two covers.

export type CoverLook = "fade" | "onion" | "pixels" | "mosaic";
export type DrawnLook = Exclude<CoverLook, "fade">;

export const COVER_LOOKS: readonly { value: CoverLook; label: string }[] = [
  { value: "fade", label: "Fade" },
  { value: "onion", label: "Onion skin" },
  { value: "pixels", label: "Pixels" },
  { value: "mosaic", label: "Mosaic" },
];

const clamp = (x: number) => Math.min(1, Math.max(0, x));
/** Slow at both ends. */
export const ease = (t: number) => clamp(t) ** 2 * (3 - 2 * clamp(t));

/** Onion skin: copies of the old cover trailing behind it, farthest last. */
const GHOSTS = [0, 0.4, 0.7, 1];
/** How far the old cover drifts, as a share of the cover's size. */
const DRIFT = 0.3;
/** Pixels: squares along each side. */
export const CELLS = 28;
/** How much of the change one square takes to turn over. */
const CELL_FADE = 0.15;
/** Mosaic: squares along each side as it gets coarser. Steps, because a grid that
 *  resizes on every frame shimmers. */
const BLOCKS = [64, 44, 32, 24, 18, 13, 9];

/** The squares along each side of the mosaic at `t`, or null when it's sharp. */
export function blocksAt(t: number): number | null {
  // Coarsest half-way, where one cover becomes the other.
  const coarse = 1 - Math.abs(clamp(t) * 2 - 1);
  if (coarse < 0.08) return null;
  return BLOCKS[Math.min(BLOCKS.length - 1, Math.floor(((coarse - 0.08) / 0.8) * BLOCKS.length))];
}

/** How far each square of the pixel look has turned over at `t`: 0 the old cover, 1 the new. */
export function cellAt(order: number, t: number): number {
  return clamp((t - order * (1 - CELL_FADE)) / CELL_FADE);
}

/** The shorter way round the color wheel from one accent to another, in degrees. */
export function hueTurn(from: string | null, to: string | null): number {
  const hue = (c: string | null) => Number(c?.match(/[\d.]+/)?.[0] ?? NaN);
  const turn = ((hue(to) - hue(from) + 540) % 360) - 180;
  return Number.isFinite(turn) ? turn : 0;
}

function square(size: number): [HTMLCanvasElement, CanvasRenderingContext2D] | null {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const ctx = canvas.getContext("2d");
  return ctx && [canvas, ctx];
}

/** Draws the middle of a picture, as `object-fit: cover` shows it. */
function drawCover(ctx: CanvasRenderingContext2D, img: HTMLImageElement, size: number) {
  const { naturalWidth: w, naturalHeight: h } = img;
  const side = Math.min(w, h);
  ctx.drawImage(img, (w - side) / 2, (h - side) / 2, side, side, 0, 0, size, size);
}

/**
 * Gets one change ready: the returned function draws it at `t` (0 to 1). `turn`
 * is asked on every frame, since the covers' colors may be read a little later.
 * Null when the browser can't draw.
 */
export function coverPainter(
  look: DrawnLook,
  target: HTMLCanvasElement,
  from: HTMLImageElement,
  to: HTMLImageElement,
  turn: () => number,
): ((t: number) => void) | null {
  const size = target.width;
  const ctx = target.getContext("2d");
  const a = square(size);
  const b = square(size);
  const work = square(look === "pixels" ? CELLS : look === "mosaic" ? BLOCKS[0] : 1);
  const layer = square(look === "mosaic" ? 1 : size);
  if (!ctx || !a || !b || !work || !layer) return null;
  const [old, oldCtx] = a;
  const [next, nextCtx] = b;
  drawCover(oldCtx, from, size);
  drawCover(nextCtx, to, size);
  // `grow` moves the picture up and to the right by growing it from its other
  // corner, so no edge of it comes into view.
  const show = (img: HTMLCanvasElement, alpha: number, grow = 0) => {
    ctx.globalAlpha = alpha;
    ctx.drawImage(img, 0, -grow, size + grow, size + grow);
    ctx.globalAlpha = 1;
  };

  if (look === "onion") {
    const [tinted, tintedCtx] = layer;
    tintedCtx.globalCompositeOperation = "copy";
    return (at) => {
      const t = ease(at);
      show(next, 1);
      // Nearly there, the old cover is only a hint; before that it covers the new one.
      const cover = 1 - ease(at * 1.1 - 0.1);
      // Its colors turn towards the new cover's on the way.
      tintedCtx.filter = `hue-rotate(${(turn() * t).toFixed(1)}deg)`;
      tintedCtx.drawImage(old, 0, 0);
      const reach = t * DRIFT * size;
      GHOSTS.forEach((g, i) => {
        // The first copy stays solid at the start; the ones drifting ahead lie over it.
        const alpha = i === 0 ? cover : cover * (0.6 - i * 0.12);
        show(tinted, alpha, reach * (0.4 + 0.6 * g));
      });
    };
  }

  if (look === "pixels") {
    const [mask, maskCtx] = work;
    const [turned, turnedCtx] = layer;
    const cells = maskCtx.createImageData(CELLS, CELLS);
    const order = Array.from({ length: CELLS * CELLS }, () => Math.random());
    turnedCtx.imageSmoothingEnabled = false;
    return (t) => {
      order.forEach((o, i) => (cells.data[i * 4 + 3] = Math.round(cellAt(o, t) * 255)));
      maskCtx.putImageData(cells, 0, 0);
      // The new cover, cut to the squares that have turned over.
      turnedCtx.globalCompositeOperation = "copy";
      turnedCtx.drawImage(mask, 0, 0, size, size);
      turnedCtx.globalCompositeOperation = "source-in";
      turnedCtx.drawImage(next, 0, 0);
      show(old, 1);
      show(turned, 1);
    };
  }

  const [small, smallCtx] = work;
  smallCtx.imageSmoothingQuality = "high";
  return (t) => {
    const mix = ease((t - 0.35) / 0.3);
    const n = blocksAt(t);
    if (!n) return show(t < 0.5 ? old : next, 1);
    smallCtx.globalAlpha = 1;
    smallCtx.drawImage(old, 0, 0, n, n);
    smallCtx.globalAlpha = mix;
    smallCtx.drawImage(next, 0, 0, n, n);
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(small, 0, 0, n, n, 0, 0, size, size);
  };
}
