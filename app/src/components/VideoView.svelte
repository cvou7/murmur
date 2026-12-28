<script lang="ts">
  // A music video in the full view, where the cover was. It plays
  // with its own sound, at the player's volume. The picture and the sound may
  // come apart (that's how YouTube serves the better qualities), so the sound
  // is kept in step with the picture here.
  import { urgent } from "../lib/asking";
  import { onMount, untrack } from "svelte";
  import { formatTime, type Measured, type OnScreen, type Player } from "../lib/player.svelte";
  import { keyAction, SEEK_STEP } from "../lib/keys";
  import { songTime, videoTime, type Segment, type VideoClock, type VideoStore, type VideoStreams } from "../lib/videos.svelte";
  import type { QueueItem } from "../lib/types";
  import Icon from "./Icon.svelte";
  import Loading from "./Loading.svelte";
  import Slider from "./Slider.svelte";

  let {
    videos,
    videoId,
    player,
    onClose,
    onPlaying,
    fill = false,
    onShown,
    onFailed,
    item,
    onClock,
    onFollow,
    onElement,
    onShape,
  }: {
    videos: VideoStore;
    videoId: string;
    player: Player;
    /** Back to the song: Esc, or the video's end. */
    onClose: () => void;
    onPlaying: (playing: boolean) => void;
    /** Over the whole window rather than in the cover's place. */
    fill?: boolean;
    /** The picture is playing: until then the cover stays and the song plays
     *  on, so this is where the song hands over to it. */
    onShown: () => void;
    /** It won't play, and never took over from the song. */
    onFailed: () => void;
    item: QueueItem;
    onClock: (clock: VideoClock | null) => void;
    /** Whether the two could be lined up, for the lyrics beside it. */
    onFollow: (state: "ready" | "never") => void;
    /** The picture itself, for the glow around it. */
    onElement: (el: HTMLVideoElement | null) => void;
    /** The picture's width over its height, for what's lined up under it. */
    onShape: (ratio: number) => void;
  } = $props();

  let streams = $state<VideoStreams | null>(null);
  let failed = $state(false);
  let video: HTMLVideoElement | undefined = $state();
  let audio: HTMLAudioElement | undefined = $state();
  let slider: HTMLInputElement | undefined = $state();
  let paused = $state(true);
  let shown = $state(false);
  let ratio = $state<number | null>(null);
  $effect(() => {
    if (failed && !shown) untrack(() => onFailed());
  });

  function show() {
    if (shown) return;
    shown = true;
    onShown();
  }
  let time = $state(0);
  let length = $state(0);

  // Where the two soundtracks match says where in the video the song is, so
  // it can take over at the same moment, give the song back where it got to,
  // and keep the lyrics in step.
  let segments: Segment[] = [];
  let known = $state(false);
  let asked = false;
  $effect(() => {
    if (!streams || asked) return;
    asked = true;
    const token = streams.token;
    const settle = (found: Segment[]) => {
      if (gone) return;
      segments = found;
      known = true;
      onFollow(found.length ? "ready" : "never");
    };
    videos.timing(token, untrack(() => item)).then(settle, () => settle([]));
  });

  // The handover: the video is loaded and set a moment ahead of the song, and
  // starts when the song gets there, so there's no gap between the two.
  let started = false;
  /** The song time it starts at. */
  let aimed: number | null = null;
  let lead = 1;
  /** The video's time for the song's, past a stretch it hasn't by the last
   *  shift that was known; null before the first. */
  function at(song: number): number | null {
    const s = [...segments].reverse().find((s) => song >= s.from);
    return s ? Math.max(0, song + s.shift) : null;
  }
  const loaded = (el: HTMLMediaElement | undefined) => !el || (el.readyState >= 3 && !el.seeking);
  function handOver() {
    if (started || failed || !known || !video || !loaded(video) || !loaded(audio)) return;
    const song = player.positionNow();
    const moving = player.playing;
    if (aimed == null && at(song) != null) {
      aimed = moving ? song + lead : song;
      video.currentTime = at(aimed)!;
      together();
      return;
    }
    if (aimed != null && moving) {
      if (song < aimed - 0.05) return;
      // It took longer to load than the song took to get there: aim again.
      if (song > aimed + 0.3 && lead < 8) {
        lead *= 2;
        aimed = null;
        return;
      }
    }
    started = true;
    void Promise.resolve(video.play()).catch(show);
    // Never stuck unseen if the web view says nothing.
    setTimeout(() => !gone && !failed && show(), 4000);
  }

  const clock: VideoClock = {
    positionNow: () => (video ? songTime(segments, video.currentTime) : -1),
    seek(t) {
      const to = videoTime(segments, t);
      if (to != null) seek(to);
    },
  };

  let gone = false;

  // While it's on screen the video is what's playing, so the player bar's
  // seek bar, waveform and play button show and move it, not the paused song.
  let heard: Promise<Measured> | null = null;
  const onScreen: OnScreen = {
    get time() {
      return time;
    },
    get duration() {
      return length;
    },
    get playing() {
      return !paused;
    },
    get whole() {
      return fill;
    },
    heard: () => (audio ?? video)?.currentTime ?? 0,
    sounding: () => {
      const el = audio ?? video;
      return !!el && !el.paused && !el.seeking && el.readyState >= 3;
    },
    measured: () => {
      if (!streams) return Promise.resolve({ peaks: [] });
      return (heard ??= videos.measured(streams.token));
    },
    seek: (t) => seek(t),
    toggle: () => toggle(),
  };
  $effect(() => {
    if (!shown || failed) return;
    player.screen = onScreen;
    return () => (player.screen = null);
  });

  $effect(() => {
    onElement(video ?? null);
    return () => onElement(null);
  });

  /** How far the sound may drift from the picture before it's moved. */
  const DRIFT = 0.25;

  onMount(() => {
    onClock(clock);
    const waiting = setInterval(() => (shown ? clearInterval(waiting) : handOver()), 50);
    open();
    return () => {
      gone = true;
      leave.abort();
      clearInterval(waiting);
      onClock(null);
      onPlaying(false);
    };
  });

  // The player's volume, on the same curve as mpv's, so the video is as loud
  // as the song was.
  $effect(() => {
    const el = audio ?? video;
    if (!el) return;
    el.volume = Math.min(1, Math.max(0, (player.view?.volume ?? 100) / 100)) ** 3;
    el.muted = player.view?.muted ?? false;
  });

  // An address can stop working partway: it's opened once more, with new
  // ones, and goes on from where it was.
  let retried = false;
  let resume: { at: number; playing: boolean } | null = null;
  function broke() {
    videos.forget(videoId);
    // The picture and the sound can both say so.
    if (!streams) return;
    if (retried) {
      failed = true;
      return;
    }
    retried = true;
    if (started) resume = { at: video?.currentTime ?? time, playing: !(video?.paused ?? false) };
    else aimed = null;
    streams = null;
    open();
  }

  // The video on show is being waited for, so it doesn't queue.
  let leave = urgent();

  function open() {
    leave.abort();
    leave = urgent();
    videos.open(videoId, untrack(() => item), leave.signal).then(
      (s) => {
        if (!gone) streams = s;
      },
      () => {
        if (!gone) failed = true;
      },
    );
  }

  function loadedData() {
    if (!resume || !video) return;
    video.currentTime = resume.at;
    together();
    if (resume.playing) void Promise.resolve(video.play()).catch(() => {});
    resume = null;
  }

  function together() {
    if (audio && video) audio.currentTime = video.currentTime;
  }

  function playing() {
    paused = false;
    onPlaying(true);
    if (!audio || !video) return show();
    if (Math.abs(audio.currentTime - video.currentTime) > 0.05) together();
    // The song hands over once the video is heard, not just seen. A web view
    // may refuse sound until a click: hold the picture for it.
    void Promise.resolve(audio.play()).then(show, () => {
      video?.pause();
      show();
    });
  }

  function stopped() {
    paused = video?.paused ?? true;
    if (paused) onPlaying(false);
    audio?.pause();
  }

  function tick() {
    if (!video) return;
    time = video.currentTime;
    if (audio && !video.paused && !audio.seeking && audio.readyState >= 3 && Math.abs(audio.currentTime - time) > DRIFT)
      together();
  }

  function toggle() {
    if (!video) return;
    if (video.paused) void Promise.resolve(video.play()).catch(() => {});
    else video.pause();
  }

  function seek(to: number) {
    if (!video) return;
    video.currentTime = Math.min(Math.max(0, to), length || to);
    time = video.currentTime;
  }

  // Before the app's own shortcuts: while a video is up, Space and the arrows
  // are its, and Esc goes back to the song.
  function onKey(e: KeyboardEvent) {
    // An open menu's keys are its own, Esc included.
    if ((e.target as Element | null)?.closest?.('[role="menu"]')) return;
    // The video's own position slider doesn't keep Space to itself.
    const onSlider = (e.target as Element | null)?.matches?.("input[type='range']") && e.target === slider;
    const { key, ctrlKey, metaKey, altKey, shiftKey, repeat } = e;
    // Until it takes over, the keys are still the song's (Esc calls it off).
    if (!shown && e.key !== "Escape") return;
    const action = keyAction({ key, ctrlKey, metaKey, altKey, shiftKey, repeat, target: onSlider ? null : e.target });
    if (e.key === "Escape") onClose();
    else if (action === "toggle") toggle();
    else if (action === "seek-back") seek(time - SEEK_STEP);
    else if (action === "seek-forward") seek(time + SEEK_STEP);
    else return;
    e.preventDefault();
    e.stopPropagation();
  }
</script>

<svelte:window onkeydowncapture={onKey} />

<!-- "steady" gets React's shake, to stay still while the window jolts. -->
<div class="screen steady" class:paused class:fill={fill && shown} class:waiting={!shown} style:--ratio={ratio}>
  {#if failed}
    <p class="note" role="alert">Couldn't play this video. Close it and try again in a moment.</p>
  {:else if streams}
    <!-- svelte-ignore a11y_media_has_caption -->
    <video
      bind:this={video}
      src={streams.video}
      preload="auto"
      playsinline
      muted={streams.audio != null}
      onclick={toggle}
      onloadedmetadata={() => {
        ratio = video && video.videoHeight ? video.videoWidth / video.videoHeight : null;
        if (ratio) onShape(ratio);
      }}
      onloadeddata={loadedData}
      onplaying={playing}
      onpause={stopped}
      onwaiting={() => audio?.pause()}
      onseeking={together}
      ontimeupdate={tick}
      ondurationchange={() => (length = video && Number.isFinite(video.duration) ? video.duration : 0)}
      onended={onClose}
      onerror={broke}
    ></video>
    {#if streams.audio}
      <audio bind:this={audio} src={streams.audio} preload="auto" onerror={broke}></audio>
    {/if}
  {:else}
    <div class="note"><Loading label="Loading the video" /></div>
  {/if}
  <!-- In the cover's place the player bar is the video's; over the whole
       screen it's covered, so the video brings its own. -->
  {#if streams && !failed && fill}
    <div class="bar video-control">
      <button class="play" aria-label={paused ? "Play video" : "Pause video"} onclick={toggle}>
        <Icon name={paused ? "play" : "pause"} size="sm" filled />
      </button>
      <span class="time">{formatTime(time)}</span>
      <Slider
        bind:el={slider}
        class="position"
        aria-label="Video position"
        min={0}
        max={length || 0}
        step="any"
        value={time}
        oninput={(e) => seek(Number(e.currentTarget.value))}
      />
      <span class="time">{formatTime(length)}</span>
    </div>
  {/if}
</div>

<style>
  .screen {
    position: relative;
    /* The video's own shape, no black bars; a tall one is narrower, not taller. */
    width: min(100%, calc(var(--full-video) * 9 / 16 * var(--ratio, 16 / 9)));
    align-self: center;
    aspect-ratio: var(--ratio, 16 / 9);
    overflow: hidden;
    border-radius: var(--radius-lg);
    background: var(--color-bg);
    box-shadow: var(--shadow-full-art);
    transition: opacity var(--duration-slow) var(--ease);
  }
  /* Loading out of sight, behind the cover. */
  .screen.waiting {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }
  .screen.fill {
    position: fixed;
    inset: 0;
    z-index: 10;
    width: auto;
    align-self: stretch;
    aspect-ratio: auto;
    border-radius: 0;
  }
  /* The picture stays still: it undoes the jolt of the window it's in. */
  :global(.shell.full) .screen:not(.fill),
  :global(.shell.punchall) .screen:not(.fill) {
    transform: translate(calc(var(--react-shake-x, 0) * var(--space-1) * -1), calc(var(--react-shake-y, 0) * var(--space-1) * -1));
  }
  video {
    width: 100%;
    height: 100%;
    object-fit: contain;
    display: block;
  }
  .note {
    position: absolute;
    inset: 0;
    margin: 0;
    display: grid;
    place-items: center;
    color: var(--color-text-secondary);
  }
  button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    border: none;
    color: var(--color-text);
    font: inherit;
    cursor: pointer;
  }
  .video-control {
    position: absolute;
    opacity: 0;
    transition: opacity var(--duration-slow) var(--ease);
  }
  .screen:hover .video-control,
  .screen.paused .video-control,
  .video-control:focus-within {
    opacity: 1;
  }
  .bar {
    left: var(--space-4);
    right: var(--space-4);
    bottom: var(--space-4);
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-4) var(--space-2) var(--space-2);
    border-radius: var(--radius-pill);
    background: var(--color-art-disc-active);
  }
  .play {
    width: var(--control-size);
    height: var(--control-size);
    border-radius: var(--radius-pill);
    background: transparent;
  }
  .time {
    font-size: var(--font-size-sm);
    font-variant-numeric: tabular-nums;
  }
  .bar :global(.position) {
    flex: 1;
  }
</style>
