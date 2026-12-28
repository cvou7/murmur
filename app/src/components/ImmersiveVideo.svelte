<script lang="ts">
  // The music video behind the full view, muted, while the song
  // itself plays and its lyrics run on top. The picture follows
  // the song wherever the video's sound has it; anywhere else it drifts on,
  // softer, and says it isn't in step rather than pretend. A video that
  // matches nowhere plays as it is, with the same note.
  import { urgent } from "../lib/asking";
  import { onMount, untrack } from "svelte";
  import type { Player } from "../lib/player.svelte";
  import type { Segment, VideoStore, VideoStreams } from "../lib/videos.svelte";
  import type { QueueItem } from "../lib/types";
  import VideoFade from "./VideoFade.svelte";

  export type Step = "loading" | "lining" | "in" | "out" | "never" | "failed";

  let {
    videos,
    videoId,
    item,
    player,
    fade,
    onStep,
    onShown,
    onElement,
  }: {
    videos: VideoStore;
    videoId: string;
    item: QueueItem;
    player: Player;
    /** Where the lyrics lie over the picture: it blurs there. */
    fade: "side" | "all" | null;
    onStep: (step: Step) => void;
    /** The picture is up and in place: until then the cover stays. */
    onShown: (shown: boolean) => void;
    /** The picture itself, for the glow beside a narrow one. */
    onElement: (el: HTMLVideoElement | null) => void;
  } = $props();

  let streams = $state<VideoStreams | null>(null);
  let video: HTMLVideoElement | undefined = $state();
  let segments: Segment[] | null = null;
  let step = $state<Step>("loading");
  $effect(() => onStep(step));
  let shown = $state(false);
  $effect(() => onShown(shown && step !== "failed"));
  $effect(() => {
    onElement(video ?? null);
    return () => onElement(null);
  });
  /** A video narrower than a wide screen (4:3, square, upright) sits at the
   *  left at its own shape, its free edge fading into the background. */
  let narrow = $state<number | null>(null);

  function shape() {
    const ratio = video && video.videoHeight ? video.videoWidth / video.videoHeight : 0;
    narrow = ratio > 0 && ratio < 1.7 ? ratio : null;
  }

  /** Further off than this, the picture jumps; nearer, it hurries or waits. */
  const JUMP = 0.5;
  const CLOSE = 0.08;

  function follow() {
    if (step === "failed" || !video) return;
    const playing = player.playing && player.view?.sounding !== false;
    const at = player.positionNow();
    const seg = segments?.find((s) => at >= s.from && at < s.to);
    let rate = 1;
    if (seg) {
      const to = at + seg.shift;
      const off = video.currentTime - to;
      if (Math.abs(off) > JUMP) video.currentTime = Math.max(0, to);
      else if (Math.abs(off) > CLOSE) rate = off > 0 ? 0.95 : 1.05;
      step = "in";
    } else if (segments) step = segments.length ? "out" : "never";
    else step = "lining";
    // At the song's speed, which the picture has to keep up with.
    video.playbackRate = rate * (player.view?.speed ?? 1);
    // Shown once the sound has been matched and the right moment is loaded.
    if (segments && video.readyState >= 3 && !video.seeking) shown = true;
    if (playing && video.paused) void Promise.resolve(video.play()).catch(() => {});
    else if (!playing && !video.paused) video.pause();
  }

  let gone = false;
  // An address can stop working partway: it's opened once more, with new ones.
  let retried = false;
  function broke() {
    videos.forget(videoId);
    if (retried) {
      step = "failed";
      return;
    }
    retried = true;
    shown = false;
    streams = null;
    open();
  }

  // The video on show is being waited for, so it doesn't queue.
  let leave = urgent();

  function open() {
    leave.abort();
    leave = urgent();
    const song = untrack(() => item);
    videos.open(videoId, song, leave.signal).then(
      (s) => {
        if (gone) return;
        streams = s;
        // Lined up already, when this is the second time.
        if (segments) return;
        videos.timing(s.token, song).then(
          (found) => {
            if (!gone) segments = found;
          },
          () => {
            if (!gone) segments = [];
          },
        );
      },
      () => {
        if (!gone) step = "failed";
      },
    );
  }

  onMount(() => {
    open();
    const timer = setInterval(follow, 250);
    return () => {
      gone = true;
      leave.abort();
      clearInterval(timer);
      onShown(false);
    };
  });
</script>

{#if streams && step !== "failed"}
  <video
    class="immersive"
    class:in={step === "in" || step === "never"}
    class:shown
    class:narrow={narrow != null}
    style:aspect-ratio={narrow}
    bind:this={video}
    src={streams.video}
    muted
    loop
    playsinline
    preload="auto"
    aria-hidden="true"
    onloadedmetadata={shape}
    onloadeddata={follow}
    onerror={broke}
  ></video>
  <!-- A narrow video already ends in its own glow, clear of the words. -->
  {#if fade && video && narrow == null}
    <VideoFade source={video} all={fade === "all"} shown={shown && step === "in"} />
  {/if}
{/if}

<style>
  video {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    /* Grown a little while blurred, so there's no pale edge. */
    transform: scale(1.08);
    filter: blur(var(--immersive-blur-off)) brightness(var(--immersive-dim));
    opacity: 0;
    transition:
      filter var(--duration-slow) var(--ease),
      transform var(--duration-slow) var(--ease),
      opacity var(--duration-slow) var(--ease);
  }
  video.shown {
    opacity: 1;
  }
  video.narrow {
    /* Out past the window's edge, with the blur's pale rim. */
    left: calc(-1 * var(--immersive-blur-off));
    right: auto;
    width: auto;
    max-width: 100%;
    transform-origin: left center;
    -webkit-mask-image: var(--immersive-edge);
    mask-image: var(--immersive-edge);
  }
  video.in {
    transform: none;
    filter: none;
  }
</style>
