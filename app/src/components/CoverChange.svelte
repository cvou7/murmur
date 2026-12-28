<script lang="ts">
  // Draws the old cover turning into the new one, over both, in the look
  // picked in Settings. It goes away with the old cover when the fade ends.
  import { onMount } from "svelte";
  import { accentOf } from "../lib/accent";
  import { coverPainter, hueTurn, type DrawnLook } from "../lib/coverlooks";

  let {
    from,
    to,
    look,
    seconds,
    onFail,
  }: {
    from: HTMLImageElement;
    to: HTMLImageElement;
    look: DrawnLook;
    /** How long the whole change takes. */
    seconds: number;
    /** It can't be drawn here (or a picture won't load): use the plain fade. */
    onFail: () => void;
  } = $props();

  /** Sharp enough on a big cover, and cheap to draw for the length of a crossfade. */
  const LARGEST = 640;
  /** About 30 frames a second. */
  const FRAME = 30;
  let canvas: HTMLCanvasElement;

  onMount(() => {
    const ends = performance.now() + seconds * 1000;
    let frame = 0;
    let gone = false;
    let turn = 0;
    if (look === "onion")
      void Promise.all([accentOf(from.getAttribute("src")!), accentOf(to.getAttribute("src")!)]).then(([a, b]) => (turn = hueTurn(a, b)));

    // Both pictures first: a stream's cover may still be on its way. The change
    // then takes the time that's left.
    void Promise.all([from.decode(), to.decode()]).then(
      () => {
        if (gone) return;
        canvas.width = canvas.height = Math.min(LARGEST, Math.round(canvas.clientWidth * devicePixelRatio)) || 1;
        const paint = coverPainter(look, canvas, from, to, () => turn);
        if (!paint) return onFail();
        const starts = performance.now();
        const length = Math.max(1, ends - starts);
        let last = -Infinity;
        const draw = (now: number) => {
          if (now - last >= FRAME) {
            last = now;
            paint(Math.min(1, Math.max(0, (now - starts) / length)));
          }
          frame = requestAnimationFrame(draw);
        };
        draw(starts);
      },
      () => !gone && onFail(),
    );
    return () => {
      gone = true;
      cancelAnimationFrame(frame);
    };
  });
</script>

<canvas bind:this={canvas} aria-hidden="true"></canvas>

<style>
  canvas {
    grid-area: 1 / 1;
    width: 100%;
    height: 100%;
    pointer-events: none;
  }
</style>
