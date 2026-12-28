<script lang="ts">
  // The bass visualizer: a line in the cover's colour, in a strip of
  // its own, that vibrates with the low end of the song playing. It draws only
  // while bass can be heard: paused, muted, hidden, in a quiet stretch or with
  // reduced motion there is no work to speak of. It reads the bass the backend
  // already measured with the waveform; a song without it gets a still line and
  // says why, never made-up movement.
  import { useAppearance } from "../lib/appearance.svelte";
  import { onMount, untrack } from "svelte";
  import { ApiError, get } from "../lib/api";
  import { bassLine, colourNext, VIBRATE_HZ } from "../lib/basswave";
  import { bassShape } from "../lib/beats";
  import type { Player } from "../lib/player.svelte";

  let {
    player,
    offsetMs = 0,
  }: {
    player: Player;
    /** The React module's Sync, so both answer the music at the same moment. */
    offsetMs?: number;
  } = $props();
  const appearance = useAppearance();

  /** A point of the line every so many px. */
  const STEP = 4;
  /** How long the line takes to come in, and to settle once the sound stops, in seconds. */
  const FADE_IN = 0.1;
  const FADE_OUT = 0.25;

  let canvas: HTMLCanvasElement | undefined = $state();
  let width = $state(0);
  /** Why the line is still, when there's a reason worth saying. */
  let note = $state("");
  // Read before the first effect runs, so nothing is fetched or drawn moving.
  const motion = window.matchMedia?.("(prefers-reduced-motion: reduce)");
  let reduced = $state(motion?.matches ?? false);
  let hidden = $state(false);
  /** Bumped when a song's bass arrives (or is dropped). */
  let loaded = $state(0);

  // Not state: the drawing loop reads these many times a second.
  let curve: Float32Array | null = null;
  let step = 0.02;
  let points = new Float32Array(0);
  let colour = "";
  let raf = 0;
  let frameAt = 0;
  let fade = 0;
  let phase = 0;
  let flat = false;
  /** How coloured the line is, 0-1, and how long since there was bass to hear. */
  let lit = 0;
  let sinceBass = 0;

  // Plain strings, so queue updates that keep the same song don't refetch.
  const path = $derived.by(() => {
    const c = player.current;
    if (!c) return null;
    return c.kind === "track"
      ? `/api/playback/waveform/${c.track_id}`
      : `/api/playback/waveform/stream?url=${encodeURIComponent(c.url)}`;
  });
  // A music video in the song's place has its own clock and sound,
  // so the line moves to those instead.
  const screen = $derived(player.screen);

  const readyKey = $derived.by(() => {
    const c = player.current;
    return !c ? "" : c.kind === "track" ? String(c.track_id) : c.url;
  });

  // A new song, or a video on or off: forget the last bass.
  $effect.pre(() => {
    void path;
    void screen;
    curve = null;
    note = "";
    untrack(() => loaded++);
  });

  $effect(() => {
    const p = path;
    const video = screen;
    if (reduced) return;
    if (video) {
      let off = false;
      video.measured().then(
        (m) => {
          if (off) return;
          const duration = m.duration ?? video.duration;
          if (!m.bass?.length || !(duration > 0)) return void (note = "No bass data for this video");
          const shape = bassShape(m.bass, m.peaks, duration, m.loudness);
          step = shape.dt;
          curve = shape.curve;
          loaded++;
        },
        () => !off && (note = "No bass data for this video"),
      );
      return () => {
        off = true;
      };
    }
    if (p == null) return;
    void player.waveformReady[readyKey];
    const stream = player.current?.kind === "stream";
    let cancelled = false;
    const waiting = () => (note = stream ? "Waiting for this stream to be analysed" : "Waiting for this song to be analysed");
    get<{ peaks?: number[]; bass?: number[]; duration?: number; loudness?: number | null }>(p)
      .then((w) => {
        if (cancelled) return;
        // A 202 answer means it's still being made; a "ready" event follows.
        if (!w.peaks) return void waiting();
        const duration = w.duration ?? player.view?.duration ?? 0;
        if (!w.bass?.length || !(duration > 0)) return void (note = "No bass data for this song");
        const shape = bassShape(w.bass, w.peaks, duration, w.loudness);
        step = shape.dt;
        curve = shape.curve;
        note = "";
        loaded++;
      })
      .catch((e) => {
        if (cancelled) return;
        const status = e instanceof ApiError ? e.status : 0;
        // 404: a stream that has only just started; the "ready" event comes later.
        if (status === 202 || (stream && status === 404)) waiting();
        else if (status === 410) note = "Protected song: its bass can't be read";
        else note = stream ? "This stream couldn't be analysed" : "No bass data for this song";
      });
    return () => {
      cancelled = true;
    };
  });

  /** Sound is really coming out, not just "playing". */
  function sounding(): boolean {
    const v = player.view;
    if (screen) return screen.playing && !v?.muted && v?.volume !== 0;
    return !!v && v.playing && v.sounding !== false && !v.loading && !v.starting && !v.error && !v.muted && v.volume !== 0;
  }

  function draw() {
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    const dpr = window.devicePixelRatio || 1;
    const height = canvas.clientHeight;
    const w = Math.round(width * dpr);
    const h = Math.round(height * dpr);
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, height);
    const mid = height / 2;
    const reach = mid - 2;
    const n = points.length;
    ctx.strokeStyle = colour;
    ctx.lineJoin = "round";
    ctx.lineCap = "round";
    // The line, and under it a fainter one swinging the other way, like a plucked string.
    for (const [scale, alpha, weight] of [
      [-0.55, 0.3, 1],
      [1, 0.45 + 0.55 * lit, 2],
    ]) {
      ctx.globalAlpha = alpha;
      ctx.lineWidth = weight;
      ctx.beginPath();
      for (let i = 0; i < n; i++) {
        const x = (i / Math.max(1, n - 1)) * width;
        const y = mid - points[i] * reach * scale;
        if (i) ctx.lineTo(x, y);
        else ctx.moveTo(x, y);
      }
      ctx.stroke();
    }
    ctx.globalAlpha = 1;
  }

  function frame(t: number) {
    raf = 0;
    // 30 a second: smooth for this swing, and half the work of 60.
    if (t - frameAt < 32) return run();
    const dt = Math.min(0.1, Math.max(0, (t - frameAt) / 1000));
    frameAt = t;
    const on = sounding() && curve != null;
    fade = on ? Math.min(1, fade + dt / FADE_IN) : Math.max(0, fade - dt / FADE_OUT);
    phase = (phase + dt * VIBRATE_HZ * 2 * Math.PI) % (2 * Math.PI);
    const tallest = curve ? bassLine(points, curve, step, (screen ? screen.heard() : player.positionNow()) - offsetMs / 1000, width, phase, fade) : 0;
    if (!curve) points.fill(0);
    sinceBass = tallest > 0 ? 0 : sinceBass + dt;
    const was = lit;
    lit = colourNext(lit, on, sinceBass, dt);
    // A line that is flat, was flat and keeps its colour is left alone.
    if (tallest > 0 || !flat || lit !== was) draw();
    flat = tallest === 0;
    if (on || fade > 0 || lit > 0) run();
  }

  function run() {
    if (!raf && !hidden && !reduced && width > 0) raf = requestAnimationFrame(frame);
  }

  // Start the loop when there is something to do; it stops itself.
  $effect(() => {
    void [player.view?.playing, player.view?.sounding, player.view?.loading, player.view?.starting, player.view?.error, player.view?.muted, player.view?.volume, screen?.playing, loaded];
    if (hidden || reduced || width <= 0) return;
    frameAt = performance.now() - 33;
    run();
  });

  // A new size or colour: draw the still line again.
  $effect(() => {
    if (!canvas || width <= 0) return;
    void player.accent;
    void appearance?.painted;
    void loaded;
    void reduced;
    const style = getComputedStyle(canvas);
    colour = style.getPropertyValue("--accent").trim() || style.getPropertyValue("--color-accent-fallback").trim();
    const n = Math.max(2, Math.round(width / STEP) + 1);
    if (points.length !== n || !curve || reduced) points = new Float32Array(n);
    flat = false;
    if (!raf) draw();
  });

  onMount(() => {
    const onMotion = (e: MediaQueryListEvent) => (reduced = e.matches);
    motion?.addEventListener?.("change", onMotion);
    const onVisibility = () => {
      hidden = document.hidden;
      if (hidden) stop();
    };
    const stop = () => {
      cancelAnimationFrame(raf);
      raf = 0;
      fade = 0;
      lit = 0;
    };
    document.addEventListener("visibilitychange", onVisibility);
    onVisibility();
    return () => {
      motion?.removeEventListener?.("change", onMotion);
      document.removeEventListener("visibilitychange", onVisibility);
      stop();
    };
  });
</script>

<div class="bass">
  <canvas bind:this={canvas} bind:clientWidth={width} aria-hidden="true"></canvas>
  {#if note && !reduced}<span class="note">{note}</span>{/if}
</div>

<style>
  .bass {
    position: relative;
    width: 100%;
    height: var(--bass-strip-height);
    contain: strict;
  }
  canvas {
    display: block;
    width: 100%;
    height: 100%;
  }
  .note {
    position: absolute;
    left: 50%;
    top: 50%;
    transform: translate(-50%, -50%);
    padding: 0 var(--space-2);
    background: var(--color-strip-note);
    font-size: var(--font-size-xs);
    color: var(--color-text-tertiary);
    white-space: nowrap;
  }
</style>
