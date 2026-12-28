// Painting for the glass surfaces: the playing cover blurred over the whole
// window, and for liquid glass, bent along the panels' edges as a thick pane
// bends what's behind it. All of it is one still picture, painted again only
// when the song, the window or a panel's size changes: filters the browser
// keeps running behind every panel would cost something on every frame.

/** The blurred cover is painted this small and stretched: it has no detail to lose. */
export const WIDTH = 320;
export const HEIGHT = 180;

/** A panel, in window pixels. */
export interface Sheet {
  x: number;
  y: number;
  w: number;
  h: number;
  radius: number;
}

/** How far in from its edge a pane bends, in window pixels. */
const BAND = 44;
/** What one step of the "Edge bend" slider moves the picture by, at the very edge. */
const PER_STEP = 1;
/** Bent pictures are painted at half the window's size: sharp enough for a blurred cover. */
const SCALE = 0.5;

/** Paints the cover over a WIDTH by HEIGHT canvas, through a CSS filter. */
export function paintCover(canvas: HTMLCanvasElement, img: HTMLImageElement, filter: string) {
  const c = canvas.getContext("2d");
  if (!c) return;
  c.clearRect(0, 0, WIDTH, HEIGHT);
  if ("filter" in c) c.filter = filter;
  // The middle square of a picture that isn't one.
  const s = Math.min(img.naturalWidth, img.naturalHeight);
  const copy = (x: number, y: number, side: number, turn: number, alpha: number) => {
    c.save();
    c.globalAlpha = alpha;
    c.translate(x, y);
    c.rotate(turn);
    c.drawImage(img, (img.naturalWidth - s) / 2, (img.naturalHeight - s) / 2, s, s, -side / 2, -side / 2, side, side);
    c.restore();
  };
  // One copy over everything, then two turned ones bigger than the view's
  // height, as in the full view: no part of the cover is recognisable, and
  // its colors spread over the window.
  copy(WIDTH / 2, HEIGHT / 2, WIDTH * 1.4, 0, 1);
  copy(WIDTH * 0.2, HEIGHT * 0.18, WIDTH * 1.1, 0.35, 0.8);
  copy(WIDTH * 0.85, HEIGHT, WIDTH * 1.1, Math.PI - 0.35, 0.8);
}

/**
 * Where a line `at` pixels in from one end of a pane `size` across is taken
 * from: from further in the closer it is to an edge, and in its own place
 * past the band.
 */
export function bentFrom(at: number, size: number, band: number, most: number): number {
  const edge = Math.min(at, size - 1 - at);
  if (edge >= band) return at;
  const by = most * (1 - edge / band) ** 2;
  const from = at < size / 2 ? at + by : at - by;
  return Math.min(size - 1, Math.max(0, from));
}

/** Copies a pane line by line, first across and then down, so its corners bend both ways. */
function bendPane(to: CanvasRenderingContext2D, from: HTMLCanvasElement, s: Sheet, amount: number) {
  const [x, y, w, h] = [s.x, s.y, s.w, s.h].map((v) => Math.round(v * SCALE));
  if (w < 8 || h < 8) return;
  const across = document.createElement("canvas");
  across.width = w;
  across.height = h;
  const mid = across.getContext("2d");
  if (!mid) return;
  const band = BAND * SCALE;
  const most = amount * PER_STEP * SCALE;
  mid.drawImage(from, x, y, w, h, 0, 0, w, h);
  for (let i = 0; i < w; i++) {
    const at = bentFrom(i, w, band, most);
    if (at !== i) mid.drawImage(from, x + at, y, 1, h, i, 0, 1, h);
  }
  to.save();
  to.beginPath();
  to.roundRect(x, y, w, h, s.radius * SCALE);
  to.clip();
  to.drawImage(across, x, y);
  for (let i = 0; i < h; i++) {
    const at = bentFrom(i, h, band, most);
    if (at !== i) to.drawImage(across, 0, at, w, 1, x, y + i, w, 1);
  }
  to.restore();
}

/** Paints the cover at the window's shape, bent along each panel's edge. */
export function paintBent(canvas: HTMLCanvasElement, img: HTMLImageElement, filter: string, sheets: readonly Sheet[], amount: number) {
  const small = document.createElement("canvas");
  small.width = WIDTH;
  small.height = HEIGHT;
  paintCover(small, img, filter);
  const w = Math.max(1, Math.round(window.innerWidth * SCALE));
  const h = Math.max(1, Math.round(window.innerHeight * SCALE));
  const flat = document.createElement("canvas");
  flat.width = canvas.width = w;
  flat.height = canvas.height = h;
  const under = flat.getContext("2d");
  const c = canvas.getContext("2d");
  if (!under || !c) return;
  // Filling the window like `object-fit: cover`.
  const k = Math.max(w / WIDTH, h / HEIGHT);
  under.imageSmoothingQuality = "high";
  under.drawImage(small, (w - WIDTH * k) / 2, (h - HEIGHT * k) / 2, WIDTH * k, HEIGHT * k);
  c.drawImage(flat, 0, 0);
  if (amount > 0) for (const s of sheets) bendPane(c, flat, s, amount);
}

/** The window's big panels as they lie now. */
export function sheetsOf(root: ParentNode): Sheet[] {
  return [...root.querySelectorAll<HTMLElement>(".sheet")].map((el) => {
    const r = el.getBoundingClientRect();
    return { x: r.x, y: r.y, w: r.width, h: r.height, radius: parseFloat(getComputedStyle(el).borderTopLeftRadius) || 0 };
  });
}

/** Tells where the panels lie, now and whenever one is moved, resized, added or taken away. */
export function watchSheets(root: ParentNode, told: (sheets: Sheet[]) => void): () => void {
  if (typeof ResizeObserver === "undefined") return () => {};
  let frame = 0;
  let was = "";
  const seen = new Set<Element>();
  const soon = () => {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(look);
  };
  // A panel that goes changes size too (to nothing), so new ones are found then.
  const watcher = new ResizeObserver(soon);
  // One dragged somewhere else keeps its size.
  window.addEventListener("pointerup", soon);
  function look() {
    const now = new Set(root.querySelectorAll(".sheet"));
    for (const el of seen) if (!now.has(el)) (watcher.unobserve(el), seen.delete(el));
    for (const el of now) if (!seen.has(el)) (watcher.observe(el), seen.add(el));
    const sheets = sheetsOf(root);
    const is = JSON.stringify(sheets);
    if (is !== was) told(sheets);
    was = is;
  }
  look();
  return () => {
    cancelAnimationFrame(frame);
    window.removeEventListener("pointerup", soon);
    watcher.disconnect();
  };
}
