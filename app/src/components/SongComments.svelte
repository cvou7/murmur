<script lang="ts">
  // A SoundCloud song's comments, read only, as its page shows them: the
  // writer's picture and name, where in the song they commented, and what
  // they wrote. Fifty at a time; more on request.
  import { formatDate } from "../lib/dates";
  import { get } from "../lib/api";
  import { formatTime } from "../lib/player.svelte";
  import type { Player } from "../lib/player.svelte";
  import type { ArtistKey } from "../lib/types";
  import Loading from "./Loading.svelte";
  import BackToCurrent from "./BackToCurrent.svelte";
  import Fold from "./Fold.svelte";

  interface Comment {
    id: string;
    text: string;
    at: number | null;
    created: string | null;
    author: string;
    author_page: ArtistKey | null;
    avatar: string | null;
  }
  interface CommentPage {
    comments: Comment[];
    total: number | null;
    next: string | null;
  }

  let {
    id,
    onArtist,
    onSeek,
    hidden = false,
    onHide,
    card = false,
    player = null,
    waveform = false,
    onWaveform,
  }: {
    id: string;
    onArtist?: (k: ArtistKey, name: string | null) => void;
    /** A comment's time was clicked: play the song from there. */
    onSeek?: (seconds: number) => void;
    /** The user hid the comments (kept across songs). */
    hidden?: boolean;
    onHide?: (hidden: boolean) => void;
    card?: boolean;
    /** The playing song's player: in a card the list follows its position. */
    player?: Player | null;
    /** The comments also show along the full-width waveform (the same choice as in Settings). */
    waveform?: boolean;
    /** Absent while there's no full-width waveform to show them on. */
    onWaveform?: (on: boolean) => void;
  } = $props();

  let comments = $state<Comment[]>([]);
  let total = $state<number | null>(null);
  let next = $state<string | null>(null);
  let loading = $state(true);
  let failed = $state(false);

  let leave = new AbortController();

  async function load(offset: string | null) {
    const asked = id;
    loading = true;
    failed = false;
    try {
      const q = new URLSearchParams({ id: asked });
      if (offset) q.set("offset", offset);
      const page = await get<CommentPage>(`/api/search/song/comments?${q}`, leave.signal);
      // The song changed while this was on its way: its comments aren't wanted.
      if (asked !== id) return;
      const seen = new Set(comments.map((c) => c.id));
      comments = [...comments, ...page.comments.filter((c) => !seen.has(c.id))];
      total = page.total;
      next = page.next;
    } catch {
      if (asked === id) failed = true;
    } finally {
      if (asked === id) loading = false;
    }
  }

  // The card shows about seven comments, or fourteen once opened up; more
  // are read as the end of the list comes near.
  let opened = $state(false);
  function nearEnd() {
    if (card && box && next && !loading && !failed && box.scrollTop + box.clientHeight > box.scrollHeight - box.clientHeight / 2) void load(next);
  }

  // A new song page starts its comments over.
  $effect(() => {
    id;
    hidden;
    comments = [];
    total = null;
    next = null;
    leave = new AbortController();
    const mine = leave;
    if (!hidden) void load(null);
    return () => mine.abort();
  });

  // In the Now Playing card the comments sit in a short scroll, in song order,
  // and follow the song like lyrics do: the latest comment at or before the
  // playing moment is kept in view, unless the user scrolled a moment ago.
  const ordered = $derived(card ? [...comments].sort((a, b) => (a.at ?? Infinity) - (b.at ?? Infinity)) : comments);
  const current = $derived.by(() => {
    if (!card || !player) return -1;
    const p = player.position;
    let i = -1;
    ordered.forEach((c, j) => {
      if (c.at != null && c.at <= p) i = j;
    });
    return i;
  });
  let box = $state<HTMLUListElement | null>(null);
  const GLIDE_MS = 900;
  let glide = 0;
  // A hand scroll parts the list from the song for good: it stays where it was
  // left until "Back to current". A new song starts a fresh list.
  let detached = $state(false);
  const userScrolled = () => {
    // Folded, the box doesn't scroll by hand: the wheel is moving the panel.
    if (!opened) return;
    detached = true;
    cancelAnimationFrame(glide);
  };
  /** Which way the current comment lies from the middle of the box. */
  let away = $state<"up" | "down" | null>(null);
  function checkAway() {
    const el = box?.querySelector<HTMLElement>(`[data-i="${current}"]`);
    if (!box || !el || current < 0) {
      away = null;
      return;
    }
    const top = el.offsetTop - box.scrollTop;
    // Which way the current comment lies from the middle of the box, even when it is in view.
    away = top + el.offsetHeight / 2 < box.clientHeight / 2 ? "up" : "down";
  }
  $effect(() => {
    current;
    detached;
    ordered;
    requestAnimationFrame(checkAway);
  });
  /** The same soft ease as the lyrics' scroll. */
  function glideTo(el: HTMLElement, top: number) {
    cancelAnimationFrame(glide);
    const from = el.scrollTop;
    const by = top - from;
    if (Math.abs(by) < 1) return;
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) {
      el.scrollTop = top;
      return;
    }
    const start = performance.now();
    const step = (t: number) => {
      const k = Math.min(1, (t - start) / GLIDE_MS);
      el.scrollTop = from + by * (k < 0.5 ? 4 * k * k * k : 1 - Math.pow(-2 * k + 2, 3) / 2);
      if (k < 1) glide = requestAnimationFrame(step);
    };
    glide = requestAnimationFrame(step);
  }
  $effect(() => () => cancelAnimationFrame(glide));
  // Fade an edge only when more of the list lies beyond it, so a short list
  // isn't blurred at its first and last comments.
  let moreAbove = $state(false);
  let moreBelow = $state(false);
  function edges() {
    if (!box) return;
    moreAbove = box.scrollTop > 1;
    moreBelow = box.scrollTop + box.clientHeight < box.scrollHeight - 1;
  }
  $effect(() => {
    ordered;
    hidden;
    // After the list has been laid out.
    requestAnimationFrame(edges);
  });
  // The list moves only when the current comment has left the middle of the
  // box, and then once, softly: comments are often close together, and
  // following each one was jarring.
  $effect(() => {
    const i = current;
    if (!box || i < 0 || detached) return;
    const el = box.querySelector<HTMLElement>(`[data-i="${i}"]`);
    if (!el) return;
    const rel = el.offsetTop - box.scrollTop;
    if (rel > box.clientHeight * 0.1 && rel + el.offsetHeight < box.clientHeight * 0.7) return;
    glideTo(box, Math.max(0, el.offsetTop - box.clientHeight * 0.2));
  });

  const day = (iso: string | null) => (iso ? formatDate(iso) : "");
</script>

{#snippet onWave()}
  {#if onWaveform && comments.length}
    <!-- Small text, like "Open queue" on the Up next card. -->
    <button class="on-wave" onclick={() => onWaveform(!waveform)}>{waveform ? "Hide from waveform" : "Show on waveform"}</button>
  {/if}
{/snippet}

{#if comments.length || loading || failed || hidden}
  <Fold {card} title="Comments" count={total} open={!hidden} onToggle={(open) => onHide?.(!open)} aside={onWave}>
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div class="wrap">
    <div class="holder" class:fade={card} class:edge-fade={card} class:above={moreAbove} class:below={moreBelow}>
    <ul class:scroll={card} class:opened bind:this={box} onscroll={() => {
        edges();
        checkAway();
        nearEnd();
      }} onwheel={userScrolled} ontouchmove={userScrolled} onpointerdown={(e) => e.target === box && userScrolled()}>
      {#each ordered as c, i (c.id)}
        <li data-i={i} class:now={i === current}>
          {#if c.avatar}<img class="avatar" src={c.avatar} alt="" loading="lazy" />{:else}<span class="avatar"></span>{/if}
          <div class="body">
            <p class="who">
              {#if onArtist && c.author_page}
                {@const k = c.author_page}
                <button class="name" onclick={() => onArtist(k, c.author)}>{c.author}</button>
              {:else}
                <span class="name plain">{c.author}</span>
              {/if}
              {#if c.at != null}
                {@const at = c.at}
                {#if onSeek}
                  <span class="when">at</span><button class="when time tabular" title="Play from here" onclick={() => {
                      detached = false;
                      onSeek(at);
                    }}>{formatTime(at)}</button>
                {:else}
                  <span class="when tabular">at {formatTime(at)}</span>
                {/if}
              {/if}
              {#if day(c.created)}<span class="when">· {day(c.created)}</span>{/if}
            </p>
            <p class="text">{c.text}</p>
          </div>
        </li>
      {/each}
    </ul>
    </div>
    {#if card && detached && away}
      <BackToCurrent direction={away} onclick={() => (detached = false)} />
    {/if}
    </div>
    {#if loading}
      <Loading label="Loading comments" />
    {:else if failed}
      <p class="error" role="alert">
        Couldn't load the comments.
        <button class="more" onclick={() => load(next)}>Try again</button>
      </p>
    {:else if card}
      {#if comments.length > 7}
        <button class="more" onclick={() => (opened = !opened)}>{opened ? "Show less" : "Show more comments"}</button>
      {/if}
    {:else if next}
      <button class="more" onclick={() => load(next)}>Show more comments</button>
    {/if}
  </Fold>
{/if}

<style>
  .on-wave {
    flex: none;
    border: none;
    background: transparent;
    padding: 0;
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    color: var(--color-text-secondary);
  }
  /* Hidden until the mouse is over the card or the keyboard reaches it
     . It keeps its place; always there without a mouse. */
  @media (hover: hover) {
    .on-wave {
      opacity: 0;
      transition: opacity var(--duration-fast) var(--ease);
    }
    :global(.fold:hover) .on-wave,
    :global(.fold:has(:focus-visible)) .on-wave {
      opacity: 1;
    }
  }
  .on-wave:hover {
    color: var(--color-text);
    text-decoration: underline;
  }
  ul {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    margin: 0 0 var(--space-3);
    padding: 0;
    list-style: none;
  }
  /* In a card: about seven comments tall, scrolling inside itself. */
  ul.scroll {
    position: relative;
    /* About seven comments tall; fourteen once opened up. */
    max-height: calc(var(--control-size) * 15);
    /* Folded, the box doesn't catch the mouse wheel (the panel scrolls past
       it) but still follows the song; opened up, it scrolls by hand. */
    overflow-y: hidden;
    transition: max-height var(--duration-normal) var(--ease);
  }
  ul.scroll.opened {
    overflow-y: auto;
    max-height: calc(var(--control-size) * 30);
  }
  /* The list eases in rather than appearing all at once. */
  .holder {
    animation: appear var(--duration-normal) var(--ease);
  }
  @keyframes appear {
    from {
      opacity: 0;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .holder,
    ul.scroll {
      animation: none;
      transition: none;
    }
  }
  /* Fades at the edges like the lyrics; the mask sits on a holder that
     doesn't scroll. */
  /* The scroll box reaches out into the card's padding, as the lyrics' does,
     so its scrollbar sits in the same place. */
  .wrap {
    position: relative;
  }
  .fade {
    --glow-room: var(--space-4);
    margin-inline: calc(-1 * var(--glow-room));
  }
  .fade ul.scroll {
    padding-inline: var(--glow-room);
  }
  /* The comments' words are set like the lyrics' lines: large and bold, the
     one being played bright and the rest sitting back. */
  .scroll .text {
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
    line-height: var(--line-height-normal);
    color: var(--color-text-tertiary);
    transition: color var(--duration-lyric) var(--ease);
  }
  .scroll li.now .text {
    color: var(--color-text);
  }
  li {
    display: flex;
    gap: var(--space-3);
  }
  .avatar {
    flex: none;
    width: var(--control-size);
    height: var(--control-size);
    border-radius: 50%;
    background: var(--color-surface-raised);
    object-fit: cover;
  }
  .body {
    min-width: 0;
  }
  p {
    margin: 0;
  }
  .who {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    align-items: baseline;
    font-size: var(--font-size-sm);
  }
  .name {
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text);
    font: inherit;
    font-weight: var(--font-weight-medium);
  }
  button.name:hover {
    text-decoration: underline;
  }
  .when {
    color: var(--color-text-secondary);
  }
  .time {
    padding: 0;
    border: none;
    background: none;
    font: inherit;
  }
  .time:hover {
    color: var(--color-text);
    text-decoration: underline;
  }
  .text {
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
  .error {
    color: var(--color-danger);
    font-size: var(--font-size-sm);
  }
  .more {
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-secondary);
    font: inherit;
    font-size: var(--font-size-sm);
  }
  .more:hover {
    color: var(--color-text);
    text-decoration: underline;
  }
</style>
