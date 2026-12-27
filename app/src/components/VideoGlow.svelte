<script lang="ts">
  // The full view's background while a video is up: a soft, dim
  // glow of the video's own picture, so the colours can't clash with it. A
  // tiny copy of the frame, blown up and blurred; each new frame is mixed in
  // a little at a time, so a cut in the video doesn't flash the whole window.
  let { source }: { source: HTMLVideoElement } = $props();

  /** The copy's size: far below what the blur can tell apart. */
  const WIDTH = 48;
  const HEIGHT = 27;
  const EVERY_MS = 100;
  const MIX = 0.2;

  let canvas: HTMLCanvasElement | undefined = $state();

  $effect(() => {
    const pen = canvas?.getContext("2d");
    const from = source;
    if (!pen) return;
    let first = true;
    const draw = () => {
      if (from.readyState < 2) return;
      pen.globalAlpha = first ? 1 : MIX;
      first = false;
      pen.drawImage(from, 0, 0, WIDTH, HEIGHT);
    };
    draw();
    const timer = setInterval(draw, EVERY_MS);
    return () => clearInterval(timer);
  });
</script>

<canvas class="video-glow" bind:this={canvas} width={WIDTH} height={HEIGHT}></canvas>

<style>
  canvas {
    position: absolute;
    /* Past the edges, which the blur would leave pale. */
    inset: -10%;
    width: 120%;
    height: 120%;
    filter: blur(var(--full-blur)) saturate(1.3) brightness(var(--video-glow-dim));
  }
</style>
