<script lang="ts">
  // The waveform seek bar: the song's peaks as thin bars, the played part in
  // the cover's accent. Click or drag to seek. While a waveform is still being
  // measured the loading dots stand in for it; for a stream that's a few
  // seconds after it starts, since its audio is fetched a second time. A
  // stream whose waveform can't be had offers a retry, never a plain bar; a
  // library song with none gets a plain bar. Until a song has started, the
  // player bar's seek bar shows a sliding bar instead of a position.
  // `wide` is the tall, full-width strip above the player bar; `plain` is the
  // player bar's own seek bar, a normal progress bar.
  import { useAppearance } from "../lib/appearance.svelte";
  import { onMount, untrack } from "svelte";
  import { ApiError, get, post } from "../lib/api";
  import { useHighlights } from "../lib/highlights.svelte";
  import { edgeAt, partAt, SHORTEST, withEdge, withoutPart, withPart, type Part } from "../lib/parts";
  import { formatTime, type Player } from "../lib/player.svelte";
  import type { QueueItem, Waveform } from "../lib/types";
  import { barHeights, waveformPath } from "../lib/waveform";
  import Icon from "./Icon.svelte";
  import Loading from "./Loading.svelte";
  import HighlightsButton from "./HighlightsButton.svelte";
  import RowMenu, { type MenuEntry } from "./RowMenu.svelte";
  import WaveComments from "./WaveComments.svelte";

  let {
    player,
    variant = "bar",
    comments = false,
  }: {
    player: Player;
    variant?: "bar" | "wide" | "plain";
    /** Show a SoundCloud song's timed comments along the waveform. */
    comments?: boolean;
  } = $props();
  const appearance = useAppearance();

  let canvas: HTMLCanvasElement | undefined = $state();
  let width = $state(0);
  let peaks = $state<number[] | null>(null);
  /** The waveform is being fetched or measured. */
  let pending = $state(false);
  /** Measuring the stream failed after every try; a retry is offered. */
  let failed = $state(false);
  /** The site protects this stream (DRM): no waveform, and nothing to retry. */
  let locked = $state(false);
  let dragging = $state(false);
  let hover = $state<number | null>(null);
  let preview = $state<number | null>(null);
  let now = $state(0);

  // Highlights (null when that module is off). While they're being edited a
  // drag marks one and the ends can be pulled; otherwise every click seeks
  // (Shift+drag still marks), and a right click offers to remove one. The
  // player bar's seek bar carries the button.
  const highlights = useHighlights();
  // The wide waveform is given a little room below its bars for the line, so
  // the line takes nothing from them.
  const room = $derived(!!highlights && variant !== "plain");
  /** Being marked or resized: how it will look, and whose it is. */
  let draft = $state<{ anchor: number; to: number; edge: { index: number; edge: 0 | 1 } | null } | null>(null);
  let overEdge = $state(false);
  let menu = $state<{ x: number; y: number; items: MenuEntry[] } | null>(null);
  // A video in the song's place: its time, length and shape are shown instead.
  const screen = $derived(player.screen);
  let videoPeaks = $state<number[] | null>(null);
  $effect(() => {
    const on = screen;
    videoPeaks = null;
    if (!on || variant === "plain") return;
    let cancelled = false;
    on.measured().then(
      (m) => !cancelled && (videoPeaks = m.peaks),
      () => !cancelled && (videoPeaks = []),
    );
    return () => (cancelled = true);
  });

  // What to load: a library track's waveform, or a stream's by its link.
  // Plain strings, so queue updates that keep the same song don't refetch.
  // During a crossfade, the song going out: see `player.leaving`.
  const song = $derived(player.seekSong);
  const path = $derived.by(() => {
    const c = song;
    if (variant === "plain" || !c || screen) return null;
    return waveformPath(c, player.waveMeasure());
  });
  const readyKey = $derived.by(() => {
    const c = song;
    if (!c) return "";
    return c.kind === "track" ? String(c.track_id) : c.url;
  });
  const duration = $derived(screen ? screen.duration || null : player.seekDuration);
  const starting = $derived(!screen && !!player.current && !player.leaving && (player.view?.starting ?? false));
  const isStream = $derived(song?.kind === "stream");
  // The waveform strip never shows a plain bar for a stream: it waits (the
  // dots) until the shape is ready, or offers a retry.
  const waiting = $derived(
    screen
      ? variant !== "plain" && videoPeaks == null
      : variant !== "plain" && !peaks && !failed && !locked && (pending || (isStream && starting)),
  );
  /** The shape drawn: the video's while it's on, or the song's. */
  const shape = $derived(screen ? (videoPeaks?.length ? videoPeaks : null) : peaks);
  /** Nothing drawn: still waiting, or the retry is offered instead. */
  const blank = $derived(waiting || (!screen && variant !== "plain" && (failed || locked) && !peaks));
  /** The loading dots are showing: there's nothing to click on yet. */
  const unready = $derived(waiting || (!screen && variant !== "plain" && starting && !peaks && !failed && !locked));
  const shown = $derived(
    preview != null && duration != null ? preview * duration : screen ? screen.time : player.seekPosition(now),
  );
  const fraction = $derived(duration ? Math.min(1, shown / duration) : 0);

  const key = $derived(song ? (song.kind === "track" ? `t${song.track_id}` : song.url) : "");
  $effect(() => {
    void key;
    draft = null;
    menu = null;
    untrack(() => {
      if (song && highlights) void highlights.load(song);
    });
  });
  // While a video stands in for the song, the bar is the video's: no marks.
  const saved = $derived(screen ? [] : (highlights?.of(song) ?? []));
  const marking = $derived(!screen && !!highlights?.isMarking(song));
  /** The parts as drawn: with the one being dragged. */
  const marks = $derived.by<Part[]>(() => {
    if (!draft) return saved;
    if (draft.edge) return withEdge(saved, draft.edge.index, draft.edge.edge, draft.to);
    return withPart(saved, draft.anchor, draft.to);
  });

  const pathOf = (c: QueueItem) => waveformPath(c, player.waveMeasure());

  // While one song fades into the next, the next one's shape, to blend into.
  // The bar is still the ending song's: clicks and times are its own.
  let coming: { path: string; peaks: number[] } | null = $state(null);
  const comingPath = $derived(variant !== "plain" && player.leaving && player.current ? pathOf(player.current) : null);
  $effect(() => {
    const p = comingPath;
    if (p == null) return;
    // Not measured yet: the bar changes when the fade is over, as before.
    get<Waveform | { status: string }>(p)
      .then((w) => "peaks" in w && (coming = { path: p, peaks: w.peaks }))
      .catch(() => {});
  });

  // A new song: forget the last one's shape, unless it was just faded into.
  $effect.pre(() => {
    const p = path;
    const had = untrack(() => coming);
    peaks = had?.path === p ? had.peaks : null;
    failed = false;
    locked = false;
  });

  /** Asks again for a stream's waveform that the backend hadn't started yet. */
  let poll = $state(0);
  // A stream asked for just as it starts can come before the backend has begun
  // measuring it (a 404 then). It's asked again a few times, then a retry is
  // offered; it never falls back to a plain bar.
  const POLL_WAITS = [1000, 2000, 3000, 5000, 8000];
  $effect.pre(() => {
    void path;
    poll = 0;
  });

  // Load the peaks for the current song; reload when the backend says they're ready.
  $effect(() => {
    const p = path;
    if (p == null) {
      peaks = null;
      pending = false;
      return;
    }
    void player.waveformReady[readyKey];
    const attempt = poll;
    const stream = untrack(() => song?.kind === "stream");
    let cancelled = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    pending = true;
    failed = false;
    get<Waveform | { status: string }>(p)
      .then((w) => {
        if (cancelled) return;
        peaks = "peaks" in w ? w.peaks : null;
        // A 202 answer means it's still being made; a "ready" event follows.
        pending = !("peaks" in w);
      })
      .catch((e) => {
        if (cancelled) return;
        if (e instanceof ApiError && e.status === 202) return;
        peaks = null;
        if (stream && e instanceof ApiError && e.status === 404 && attempt < POLL_WAITS.length) {
          timer = setTimeout(() => (poll = attempt + 1), POLL_WAITS[attempt]);
          return;
        }
        pending = false;
        // A stream the sites kept turning away (409), or that never started:
        // offer to ask again rather than quietly showing a plain bar. A
        // protected song (410) can't be asked again; the player says why.
        failed = stream && !(e instanceof ApiError && e.status === 410);
        locked = stream && e instanceof ApiError && e.status === 410;
      });
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  });

  async function retry() {
    const c = song;
    if (!c || c.kind !== "stream") return;
    failed = false;
    pending = true;
    try {
      await post(`/api/playback/waveform/stream/retry?url=${encodeURIComponent(c.url)}`);
    } catch {
      pending = false;
      failed = true;
    }
  }

  // While playing, keep the clock moving so the played part follows along.
  onMount(() => {
    let raf = 0;
    let last = 0;
    const tick = (t: number) => {
      // About 10 redraws a second is smooth for a bar this size.
      if (t - last > (player.leaving ? 50 : 100)) {
        last = t;
        if (player.playing) now = t;
      }
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  });

  function cssVar(name: string): string {
    return getComputedStyle(canvas!).getPropertyValue(name).trim();
  }

  function cssPx(name: string): number {
    return parseFloat(cssVar(name)) || 0;
  }

  $effect(() => {
    if (!canvas || width <= 0) return;
    void player.accent;
    void appearance?.painted;
    const dpr = window.devicePixelRatio || 1;
    const height = canvas.clientHeight;
    canvas.width = Math.round(width * dpr);
    canvas.height = Math.round(height * dpr);
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, height);
    const played = cssVar("--accent") || cssVar("--color-accent-fallback");
    const unplayed = cssVar("--color-wave-unplayed");
    const hovered = cssVar("--color-wave-hover");
    // A fade from one song to the next: the shape moves across, the old played
    // part fades out where it is and the new one starts from the beginning.
    // Under the pointer a crossfade's bar stays the ending song's own, so a
    // click lands on what's shown.
    const pointed = hover != null || dragging;
    let bars = shape;
    let into: number[] | null = null;
    let t = 0;
    let oldX = 0;
    let playedX = starting ? 0 : fraction * width;
    const since = (at: number) => Math.min(1, Math.max(0, (now - at) / (player.fade * 1000)));
    if (!screen && variant !== "plain" && player.leaving && player.fade && !pointed) {
      t = since(player.leaving.since);
      into = coming?.path === comingPath ? coming.peaks : null;
      const length = player.view?.duration;
      oldX = playedX;
      playedX = length ? Math.min(1, player.positionNow(now) / length) * width : 0;
    }
    const hoverX = hover != null ? hover * width : -1;

    if (blank) return;
    // Highlights: a thin line under the bars (`floor` is its lower edge), with
    // its ends marked only while they're being edited.
    const marked = duration ? marks : [];
    const below = room ? cssPx("--highlight-room") : 0;
    const mark = cssPx("--highlight-mark");
    const line = cssPx("--highlight-line");
    // While editing, a handle on each end.
    const grips = (from: number, to: number) => {
      const grip = cssPx("--highlight-grip");
      const tall = bars ? height - below : grip * 4;
      const top = (height - below - tall) / 2;
      for (const x of [from + line / 2, to - line / 2]) {
        ctx.fillRect(x - line / 2, top, line, tall);
        ctx.beginPath();
        ctx.arc(x, top + grip, grip, 0, Math.PI * 2);
        ctx.fill();
      }
    };
    const drawMarks = (floor: number) => {
      ctx.fillStyle = cssVar("--color-text");
      for (const [a, b] of marked) {
        const from = (a / duration!) * width;
        const to = (b / duration!) * width;
        ctx.fillRect(from, floor - line, to - from, line);
        if (!marking) continue;
        ctx.fillRect(from, floor - mark, line, mark);
        ctx.fillRect(to - line, floor - mark, line, mark);
        grips(from, to);
      }
    };
    if (!bars) {
      // Plain bar.
      const h = cssPx("--progress-height");
      const y = (height - below - h) / 2;
      ctx.fillStyle = unplayed;
      ctx.fillRect(0, y, width, h);
      ctx.fillStyle = played;
      ctx.fillRect(0, y, playedX, h);
      drawMarks(Math.min(height, y + h + mark));
      return;
    }
    const bar = cssPx("--waveform-bar");
    const gap = cssPx("--waveform-gap");
    const n = Math.max(1, Math.floor((width + gap) / (bar + gap)));
    const heights = barHeights(bars, n);
    if (into && t > 0) barHeights(into, n).forEach((h, i) => (heights[i] += (h - heights[i]) * t));
    const step = width / n;
    const tall = height - below;
    for (let i = 0; i < n; i++) {
      const x = i * step;
      const h = Math.max(bar, heights[i] * tall);
      ctx.fillStyle = x < playedX ? played : x < hoverX ? hovered : unplayed;
      ctx.fillRect(x, (tall - h) / 2, bar, h);
      if (x >= playedX && x < oldX && t < 1) {
        ctx.globalAlpha = 1 - t;
        ctx.fillStyle = played;
        ctx.fillRect(x, (tall - h) / 2, bar, h);
        ctx.globalAlpha = 1;
      }
    }
    drawMarks(height - below + line * 2);
  });

  function at(e: PointerEvent): number {
    const r = canvas!.getBoundingClientRect();
    return Math.min(1, Math.max(0, (e.clientX - r.left) / r.width));
  }

  /** The part end under the pointer, within a few pixels. */
  function edgeUnder(e: PointerEvent) {
    if (!marking || !duration || !saved.length) return null;
    const r = canvas!.getBoundingClientRect();
    return edgeAt(saved, at(e) * duration, (5 / r.width) * duration);
  }

  function down(e: PointerEvent) {
    if (!duration || unready || e.button > 0) return;
    const edge = edgeUnder(e);
    if (highlights && !screen && (marking || e.shiftKey || edge)) {
      e.preventDefault();
      canvas!.setPointerCapture(e.pointerId);
      const t = at(e) * duration;
      draft = { anchor: t, to: t, edge };
      return;
    }
    dragging = true;
    canvas!.setPointerCapture(e.pointerId);
    preview = at(e);
  }

  function move(e: PointerEvent) {
    hover = at(e);
    if (draft && duration) draft = { ...draft, to: hover * duration };
    else if (dragging) preview = hover;
    else overEdge = edgeUnder(e) != null;
  }

  function mark(e: PointerEvent) {
    const d = draft;
    draft = null;
    if (!d || !highlights || !song || !duration) return;
    const to = at(e) * duration;
    if (d.edge) {
      if (to !== d.anchor) void highlights.save(song, withEdge(saved, d.edge.index, d.edge.edge, to), "Changed a highlight");
    } else if (Math.abs(to - d.anchor) >= SHORTEST) {
      void highlights.save(song, withPart(saved, d.anchor, to), "Marked a highlight");
    }
  }

  function context(e: MouseEvent) {
    if (!highlights || screen || unready || !duration || !song) return;
    e.preventDefault();
    e.stopPropagation();
    const r = canvas!.getBoundingClientRect();
    const index = partAt(saved, ((e.clientX - r.left) / r.width) * duration);
    // The items keep their own song and part: the menu is gone by the time one runs.
    const [h, s, parts] = [highlights, song, saved];
    const items: MenuEntry[] = [{ label: parts.length ? "Edit highlights" : "Mark a highlight", run: () => h.mark(s) }];
    if (index >= 0)
      items.unshift({ label: "Remove highlight", run: () => void h.save(s, withoutPart(parts, index), "Removed a highlight") });
    menu = { x: e.clientX, y: e.clientY, items };
  }

  function up(e: PointerEvent) {
    if (draft) return mark(e);
    if (!dragging) return;
    dragging = false;
    const f = at(e);
    preview = null;
    if (!duration) return;
    if (screen) screen.seek(f * duration);
    else player.seekShown(f * duration);
  }
</script>

<div class="seek" class:wide={variant === "wide"} class:room>
  <span class="time tabular">{formatTime(shown)}</span>
  <div class="track">
    <canvas
      bind:this={canvas}
      bind:clientWidth={width}
      class:disabled={!duration || unready}
      class:resize={(marking && overEdge) || !!draft?.edge}
      class:room
      class:marking
      data-shape={waiting ? "waiting" : blank ? "none" : shape ? "peaks" : "plain"}
      role="slider"
      tabindex="-1"
      aria-label={variant === "wide" ? "Seek (waveform)" : "Seek"}
      aria-valuemin="0"
      aria-valuemax={Math.round(duration ?? 0)}
      aria-valuenow={Math.round(shown)}
      aria-valuetext={`${formatTime(shown)} of ${formatTime(duration)}`}
      onpointerdown={down}
      onpointermove={move}
      onpointerup={up}
      onpointercancel={() => (draft = null)}
      onpointerleave={() => (hover = null)}
      oncontextmenu={context}
    ></canvas>
    {#if comments && !blank && !player.leaving && !screen}<WaveComments {player} />{/if}
    {#if draft && duration && !blank}
      <!-- While marking: where the part starts and ends. -->
      {@const shownPart = draft.edge ? [draft.to, draft.to] : [Math.min(draft.anchor, draft.to), Math.max(draft.anchor, draft.to)]}
      <span class="tip tabular" style:left="{Math.min(Math.max((draft.to / duration) * width, 40), Math.max(40, width - 40))}px" aria-hidden="true">
        {draft.edge ? formatTime(draft.to) : `${formatTime(shownPart[0])} – ${formatTime(shownPart[1])}`}
      </span>
    {:else if hover != null && duration && !dragging && !blank && !unready}
      <!-- The time under the pointer; while dragging, the time on the left already follows. -->
      <span class="tip tabular" style:left="{Math.min(Math.max(hover * width, 20), Math.max(20, width - 20))}px" aria-hidden="true">
        {formatTime(hover * duration)}
      </span>
    {/if}
    {#if waiting}
      <span class="over"><Loading label="Loading the waveform" /></span>
    {:else if !screen && variant !== "plain" && failed && !peaks}
      <button class="retry" title="The site turned the waveform request away. Try again." onclick={retry}>
        <Icon name="retry" size="sm" />Retry waveform
      </button>
    {:else if !screen && variant !== "plain" && locked && !peaks}
      <span class="over note">Protected song: no waveform</span>
    {:else if starting && !peaks && variant === "plain"}
      <!-- The player bar keeps its sliding bar while a song starts. -->
      <span class="sweep" role="status" aria-label="Loading the song"></span>
    {:else if starting && !peaks}
      <span class="over"><Loading label="Loading the song" /></span>
    {/if}
  </div>
  <span class="time tabular end">{formatTime(duration)}</span>
  {#if variant === "plain" && highlights && song && duration && !screen}
    <HighlightsButton {player} {song} parts={saved} />
  {/if}
</div>
{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
{/if}

<style>
  .seek {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    width: 100%;
  }
  .track {
    position: relative;
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  canvas {
    /* The React module's flash: a little brighter on a hit. */
    filter: brightness(min(2.6, calc(1 + var(--react-glow, 0) * 0.3)));
    flex: 1;
    width: 100%;
    min-width: 0;
    height: var(--waveform-height);
    cursor: pointer;
  }
  /* Real room for that line, so it can't sit against whatever is next. */
  .seek.room {
    padding-bottom: var(--highlight-room);
  }
  .wide canvas.room {
    height: calc(var(--waveform-wide-height) + var(--highlight-room));
    margin-bottom: calc(-1 * var(--highlight-room));
  }
  canvas.marking {
    cursor: crosshair;
  }
  .wide canvas {
    height: var(--waveform-wide-height);
  }
  /* A short piece of the bar sliding across, over the empty track. */
  .sweep {
    position: absolute;
    left: 0;
    top: 50%;
    width: 30%;
    height: var(--progress-height);
    transform: translateY(-50%);
    border-radius: var(--radius-pill);
    background: var(--accent, var(--color-accent-fallback));
    animation: sweep var(--duration-sweep) var(--ease) infinite alternate;
    pointer-events: none;
  }
  @keyframes sweep {
    to {
      left: 70%;
    }
  }
  .over {
    position: absolute;
    display: flex;
    pointer-events: none;
  }
  /* A small label above the pointer; it never takes the pointer itself. */
  .tip {
    position: absolute;
    bottom: calc(100% + var(--space-1));
    transform: translateX(-50%);
    padding: var(--border-width) var(--space-2);
    border-radius: var(--radius-sm);
    background: var(--color-float);
    backdrop-filter: var(--float-filter);
    box-shadow: var(--shadow-float);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
    white-space: nowrap;
    pointer-events: none;
    z-index: 5;
  }
  .note {
    font-size: var(--font-size-xs);
    color: var(--color-text-tertiary);
  }
  /* Just the words: no bar, no box. */
  .retry {
    position: absolute;
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-tertiary);
    font-size: var(--font-size-xs);
  }
  .retry:hover {
    color: var(--color-text);
  }
  canvas.resize {
    cursor: ew-resize;
  }
  canvas.disabled {
    cursor: default;
  }
  .time {
    flex: none;
    min-width: var(--space-7);
    font-size: var(--font-size-xs);
    color: var(--color-text-tertiary);
  }
  .end {
    text-align: right;
  }
</style>
