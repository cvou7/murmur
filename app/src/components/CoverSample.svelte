<script lang="ts">
  // One way a cover can turn into the next: a moment of it, and the whole
  // change over and over while the pointer is on its card.
  import { accentOf } from "../lib/accent";
  import { coverPainter, hueTurn, type CoverLook } from "../lib/coverlooks";

  let {
    look,
    from,
    to,
    playing,
  }: {
    look: CoverLook;
    from: string;
    to: string;
    playing: boolean;
  } = $props();

  const SIZE = 256;
  /** One change, then a rest on the new cover, in milliseconds. */
  const CHANGE = 1800;
  const REST = 500;
  /** The moment shown at rest: the middle, where the ways differ most. */
  const STILL = 0.5;

  let paint = $state.raw<((t: number) => void) | null>(null);
  let turn = 0;

  const load = (src: string) =>
    new Promise<HTMLImageElement>((done, fail) => {
      const img = new Image();
      img.referrerPolicy = "no-referrer";
      img.onload = () => done(img);
      img.onerror = fail;
      img.src = src;
    });

  function ready(canvas: HTMLCanvasElement) {
    let gone = false;
    const [a, b, way] = [from, to, look];
    void Promise.all([load(a), load(b)]).then(
      ([x, y]) => {
        if (gone) return;
        canvas.width = canvas.height = SIZE;
        if (way !== "fade") {
          paint = coverPainter(way, canvas, x, y, () => turn);
          if (way === "onion")
            void Promise.all([accentOf(a), accentOf(b)]).then(([m, n]) => {
              turn = hueTurn(m, n);
              if (!gone && !playing) paint?.(STILL);
            });
          return;
        }
        const c = canvas.getContext("2d");
        if (!c) return;
        const square = (img: HTMLImageElement) => {
          const s = Math.min(img.naturalWidth, img.naturalHeight);
          c.drawImage(img, (img.naturalWidth - s) / 2, (img.naturalHeight - s) / 2, s, s, 0, 0, SIZE, SIZE);
        };
        paint = (t) => {
          c.globalAlpha = 1;
          square(x);
          c.globalAlpha = t;
          square(y);
        };
      },
      () => {},
    );
    return () => {
      gone = true;
      paint = null;
    };
  }

  $effect(() => {
    const draw = paint;
    if (!draw) return;
    if (!playing || window.matchMedia?.("(prefers-reduced-motion: reduce)").matches) return draw(STILL);
    let frame = 0;
    const began = performance.now();
    const step = (now: number) => {
      draw(Math.min(1, Math.max(0, (now - began) % (CHANGE + REST)) / CHANGE));
      frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  });
</script>

<canvas aria-hidden="true" {@attach ready}></canvas>

<style>
  canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
</style>
