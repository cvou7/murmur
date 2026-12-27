<script lang="ts">
  // The soft side of the video behind the lyrics: two small
  // copies of the frame on screen, one a little blurred and one a lot, each
  // fading in further toward the words. Small copies keep it cheap: the blur
  // hides their size.
  let { source, all, shown }: { source: HTMLVideoElement; all: boolean; shown: boolean } = $props();

  /** How far past the view the copies reach: a blur thins out at its edges. */
  const BLEED = 72;
  /** Each copy's pixels per screen pixel. */
  const LIGHT = 1 / 3;
  const FAR = 1 / 10;

  let light: HTMLCanvasElement | undefined = $state();
  let far: HTMLCanvasElement | undefined = $state();

  function copy(from: HTMLVideoElement, to: HTMLCanvasElement, scale: number) {
    const pen = to.getContext("2d");
    const width = to.clientWidth - 2 * BLEED;
    const height = to.clientHeight - 2 * BLEED;
    if (!pen || width <= 0 || height <= 0 || !from.videoWidth) return;
    const w = Math.round(to.clientWidth * scale);
    const h = Math.round(to.clientHeight * scale);
    if (to.width !== w || to.height !== h) {
      to.width = w;
      to.height = h;
    }
    // Stretched over everything first, to fill the bleed; then exactly where
    // the sharp picture has it (object-fit: cover), so the two line up.
    pen.drawImage(from, 0, 0, w, h);
    const fit = Math.max(width / from.videoWidth, height / from.videoHeight);
    const across = from.videoWidth * fit;
    const down = from.videoHeight * fit;
    pen.drawImage(from, (BLEED + (width - across) / 2) * scale, (BLEED + (height - down) / 2) * scale, across * scale, down * scale);
  }

  $effect(() => {
    const from = source;
    const draw = () => {
      if (from.readyState < 2) return;
      if (light) copy(from, light, LIGHT);
      if (far) copy(from, far, FAR);
    };
    // With each new frame where the web view can say so; the timer covers a
    // paused video in a resized window, and web views that can't.
    const framed = typeof from.requestVideoFrameCallback === "function";
    let next = 0;
    const onFrame = () => {
      draw();
      next = from.requestVideoFrameCallback(onFrame);
    };
    if (framed) next = from.requestVideoFrameCallback(onFrame);
    const timer = setInterval(draw, framed ? 250 : 40);
    draw();
    return () => {
      clearInterval(timer);
      if (framed) from.cancelVideoFrameCallback(next);
    };
  });
</script>

<div class="fade" class:shown class:all>
  <div class="light"><canvas bind:this={light} style:--bleed={`${BLEED}px`}></canvas></div>
  <div class="far"><canvas bind:this={far} style:--bleed={`${BLEED}px`}></canvas></div>
</div>

<style>
  .fade,
  .fade div {
    position: absolute;
    inset: 0;
    overflow: hidden;
  }
  .fade {
    opacity: 0;
    transition: opacity var(--duration-slow) var(--ease);
  }
  .fade.shown {
    opacity: 1;
  }
  /* The masks sit on holders the size of the view, so their stops are the view's. */
  .light {
    -webkit-mask-image: var(--immersive-fade-mask);
    mask-image: var(--immersive-fade-mask);
  }
  .far {
    -webkit-mask-image: var(--immersive-fade-mask-far);
    mask-image: var(--immersive-fade-mask-far);
  }
  .all .light {
    display: none;
  }
  .all .far {
    -webkit-mask-image: none;
    mask-image: none;
  }
  canvas {
    position: absolute;
    left: calc(-1 * var(--bleed));
    top: calc(-1 * var(--bleed));
    width: calc(100% + 2 * var(--bleed));
    height: calc(100% + 2 * var(--bleed));
  }
  .light canvas {
    filter: blur(var(--immersive-fade-blur));
  }
  .far canvas {
    filter: blur(var(--immersive-fade-blur-far)) saturate(1.15);
  }
</style>
