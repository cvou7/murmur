<script lang="ts">
  // The playing SoundCloud song's timed comments on the full-width waveform,
  // as on its site: a small picture where each was left.
  // Hovering one shows it; clicking plays from there. Off until turned on in
  // Settings.
  import { get } from "../lib/api";
  import { formatTime, type Player } from "../lib/player.svelte";
  import { soundcloudNow } from "../lib/soundcloudnow.svelte";
  import { spread, type TimedComment } from "../lib/wavecomments";

  let { player }: { player: Player } = $props();

  /** The most pages read for one song (fifty comments each). */
  const PAGES = 4;
  const playing = soundcloudNow(() => player.current);
  const songId = $derived(playing.id);
  let read = $state<{ id: string; comments: TimedComment[] } | null>(null);
  $effect(() => {
    const id = songId;
    if (!id) return;
    let cancelled = false;
    const leave = new AbortController();
    void (async () => {
      let all: TimedComment[] = [];
      let offset: string | null = null;
      for (let page = 0; page < PAGES && !cancelled; page++) {
        const q: URLSearchParams = new URLSearchParams({ id });
        if (offset) q.set("offset", offset);
        const r: { comments: TimedComment[]; next: string | null } = await get(`/api/search/song/comments?${q}`, leave.signal);
        if (cancelled) return;
        all = [...all, ...r.comments];
        read = { id, comments: all };
        offset = r.next;
        if (!offset) break;
      }
    })().catch(() => {});
    return () => {
      cancelled = true;
      leave.abort();
    };
  });

  let width = $state(0);
  let size = $state(0);
  const duration = $derived(player.view?.duration ?? null);
  const marks = $derived(
    read && read.id === songId && duration ? spread(read.comments, duration, width, size) : [],
  );
  let open = $state<TimedComment | null>(null);
  const place = (at: number) => (duration ? Math.min(1, at / duration) * 100 : 0);
</script>

<div class="marks" bind:clientWidth={width}>
  <span class="measure" bind:clientWidth={size}></span>
  {#each marks as c (c.id)}
    <button
      class="mark"
      style:left="{place(c.at ?? 0)}%"
      aria-label={`${c.author} at ${formatTime(c.at)}: ${c.text}`}
      tabindex="-1"
      onpointerenter={() => (open = c)}
      onpointerleave={() => (open = null)}
      onclick={() => void player.seek(c.at ?? 0)}
    >
      {#if c.avatar}<img src={c.avatar} alt="" loading="lazy" />{/if}
    </button>
  {/each}
  {#if open && marks.includes(open)}
    {@const at = place(open.at ?? 0)}
    <p class="bubble" style:left="{at}%" style:transform="translateX(-{at}%)">
      <span class="who">{open.author}</span>
      <span class="when tabular">{formatTime(open.at)}</span>
      <span class="text">{open.text}</span>
    </p>
  {/if}
</div>

<style>
  /* Along the foot of the waveform; only the pictures take the pointer. */
  .marks {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: var(--wave-comment);
    pointer-events: none;
  }
  .measure {
    position: absolute;
    width: var(--wave-comment);
    visibility: hidden;
  }
  .mark {
    position: absolute;
    bottom: 0;
    width: var(--wave-comment);
    height: var(--wave-comment);
    padding: 0;
    transform: translateX(-50%);
    border: none;
    border-radius: var(--radius-pill);
    overflow: hidden;
    background: var(--color-text-secondary);
    opacity: 0.85;
    pointer-events: auto;
  }
  .mark:hover {
    opacity: 1;
  }
  img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .bubble {
    position: absolute;
    bottom: calc(var(--waveform-wide-height) + var(--space-1));
    z-index: 5;
    width: max-content;
    max-width: min(var(--description-width), 100%);
    margin: 0;
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    background: var(--color-float);
    backdrop-filter: var(--float-filter);
    box-shadow: var(--shadow-float);
    font-size: var(--font-size-sm);
    overflow-wrap: anywhere;
  }
  .who {
    font-weight: var(--font-weight-medium);
  }
  .when {
    margin: 0 var(--space-2);
    color: var(--color-text-tertiary);
  }
  .text {
    display: block;
    color: var(--color-text-secondary);
  }
</style>
