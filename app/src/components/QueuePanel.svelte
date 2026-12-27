<script lang="ts">
  import { useMenus } from "../lib/entitymenu.svelte";
  import ArtistLine from "./ArtistLine.svelte";
  import Loading from "./Loading.svelte";
  // The queue: the song playing, then everything up next. Drag a row to
  // reorder, × to remove, click a song to play it. Long queues (a whole
  // library) are drawn a screenful at a time.
  import { onMount } from "svelte";
  import { formatTime, itemCover, type Player } from "../lib/player.svelte";
  import type { QueueItem } from "../lib/types";
  import { visibleRange } from "../lib/virtual";
  import { RowReorder } from "../lib/reorder.svelte";
  import Cover from "./Cover.svelte";
  import Icon from "./Icon.svelte";

  let {
    player,
    onClose,
    onBack,
    compact = false,
  }: {
    player: Player;
    onClose: () => void;
    /** Back to the Now Playing panel, whose place the queue takes. */
    onBack?: () => void;
    /** The small one in full screen: only what's coming, since the song playing is already on show. */
    compact?: boolean;
  } = $props();

  const cur = $derived(player.current);
  const next = $derived(player.upNext);
  /** Queue index of the first "up next" item. */
  const base = $derived((player.view?.index ?? -1) + 1);
  /** How many are the user's; Autoplay's follow, under their own heading. */
  const own = $derived.by(() => {
    const i = next.findIndex((x) => x.autoplay);
    return i < 0 ? next.length : i;
  });
  /** The heading is a line of the list like any other, after the user's songs. */
  const lines = $derived<(QueueItem | null)[]>(own < next.length ? [...next.slice(0, own), null, ...next.slice(own)] : next);

  let scroller: HTMLDivElement | undefined = $state();
  let scrollTop = $state(0);
  let viewport = $state(0);
  let rowHeight = $state(0);
  const range = $derived(visibleRange(scrollTop, viewport, rowHeight, lines.length));
  const rows = $derived(lines.slice(range.start, range.end));

  // Rows drag whole, like a playlist's (lib/reorder). The queue draws only the
  // rows in view, so the list's top is where the scroller's scroll has put it.
  const reorder = new RowReorder<number>(() =>
    scroller ? { scroller, top: scroller.getBoundingClientRect().top - scroller.scrollTop, count: lines.length } : null,
  );

  onMount(() => {
    rowHeight = parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--row-height")) || 52;
  });

  function rowDragStart(e: DragEvent, uid: number, label: string) {
    if (!e.dataTransfer) return;
    reorder.start([uid]);
    e.dataTransfer.effectAllowed = "move";
    e.dataTransfer.setData("text/plain", label);
  }

  function drop(e: DragEvent) {
    const got = reorder.drop(e);
    if (!got) return;
    const uid = got.ids[0];
    const slot = got.slot;
    const from = next.findIndex((i) => i.uid === uid);
    if (from < 0) return;
    // Past the heading is Autoplay's part; the heading itself holds no song.
    const headed = own < next.length;
    const below = headed && slot > own;
    const at = below ? slot - 1 : slot;
    const to = at > from ? at - 1 : at;
    const was = next[from].autoplay ?? false;
    if (to !== from || (headed && below !== was)) player.move(uid, base + to, headed ? below : undefined);
  }

  // Null outside the shell; the right-click then does nothing.
  const menus = useMenus();
</script>

<aside class="panel" aria-label="Queue">
  <header>
    {#if onBack}
      <button class="icon back" title="Back to Now playing" aria-label="Back to Now playing" onclick={onBack}>
        <Icon name="chevron" size="sm" />
      </button>
    {/if}
    <h2>{compact ? "Up next" : "Queue"}</h2>
    <div class="actions">
      {#if own}
        <button class="link" onclick={() => player.clear()}>Clear</button>
      {/if}
      <button class="icon" title="Close" aria-label="Close queue" onclick={onClose}>
        <Icon name="close" size="sm" />
      </button>
    </div>
  </header>

  {#if cur && !compact}
    <h3>Now playing</h3>
    <div class="row current" role="group" oncontextmenu={(e) => cur && void menus?.song(e, cur)}>
      <Cover src={itemCover(cur)} size="xs" />
      <span class="text">
        <span class="t">{#if cur.title}{cur.title}{:else}<Loading label="Loading the song" />{/if}</span>
        <span class="a"><ArtistLine artist={cur.artist} /></span>
      </span>
      <span class="d tabular">{cur.duration ? formatTime(cur.duration) : ""}</span>
      <span></span>
    </div>
  {/if}

  {#if next.length}
    {#if !compact && own}<h3>Up next</h3>{/if}
    <div
      class="scroller"
      role="list"
      aria-label="Up next"
      bind:this={scroller}
      bind:clientHeight={viewport}
      onscroll={() => (scrollTop = scroller?.scrollTop ?? 0)}
      ondragover={(e) => reorder.over(e)}
      ondrop={drop}
    >
      <div class="spacer" style:height={`${lines.length * rowHeight}px`}>
        {#if reorder.slot != null}
          <div class="drop" style:transform={`translateY(${reorder.slot * rowHeight}px)`}></div>
        {/if}
        <div class="window" style:transform={`translateY(${range.start * rowHeight}px)`}>
          {#each rows as item (item?.uid ?? "autoplay")}
            {#if !item}
              <div class="auto-head" role="listitem">
                <h3>Autoplay</h3>
                <span>Similar songs, after yours</span>
              </div>
            {:else}
            <div
              class="row"
              class:dragging={reorder.has(item.uid)}
              role="listitem"
              draggable="true"
              oncontextmenu={(e) => void menus?.song(e, item, [{ label: "Remove from queue", run: () => void player.remove(item.uid) }])}
              ondragstart={(e) => rowDragStart(e, item.uid, item.title ?? "song")}
              ondragend={() => reorder.end()}
            >
              <Cover src={itemCover(item)} size="xs" />
              <button class="text play" title={`Play ${item.title ?? ""}`} onclick={() => player.jump(item.uid)}>
                <span class="t">{#if item.title}{item.title}{:else}<Loading label="Loading the song" />{/if}</span>
                <span class="a">{#if item.suggested}<span class="similar" title="Not in the playlist">Similar</span>{/if}<ArtistLine artist={item.artist} /></span>
              </button>
              <span class="d tabular">{item.duration ? formatTime(item.duration) : ""}</span>
              <button class="icon" title="Remove from queue" aria-label={`Remove ${item.title ?? "song"}`} onclick={() => player.remove(item.uid)}>
                <Icon name="close" size="sm" />
              </button>
            </div>
            {/if}
          {/each}
        </div>
      </div>
    </div>
  {:else if cur}
    <p class="empty">Nothing up next. Use "Add to queue" on a song.</p>
  {:else}
    <p class="empty">The queue is empty.</p>
  {/if}
</aside>

<style>
  /* As in Now Playing: the X shows with the pointer or the keyboard here. */
  @media (hover: hover) {
    .panel header button[aria-label="Close queue"] {
      opacity: 0;
    }
    .panel:hover header button[aria-label="Close queue"],
    .panel:has(:focus-visible) header button[aria-label="Close queue"] {
      opacity: 1;
    }
  }
  .panel {
    height: 100%;
    display: flex;
    flex-direction: column;
    padding: var(--space-5) var(--space-3) 0;
    background: var(--color-surface);
    border: var(--border-width) solid var(--color-border);
    border-radius: var(--radius-lg);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 var(--space-3);
    margin-bottom: var(--space-3);
  }
  /* The arrow itself lines up with the headings under it. */
  .back {
    margin: 0 var(--space-1) 0 calc(-1 * var(--space-3));
  }
  .back :global(.icon) {
    transform: rotate(90deg);
  }
  .actions {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }
  h2 {
    margin: 0;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .similar {
    margin-right: var(--space-2);
    padding: 0 var(--space-2);
    border: var(--border-width) solid var(--color-border);
    border-radius: var(--radius-pill);
    color: var(--color-text-secondary);
  }
  h3 {
    margin: var(--space-4) var(--space-3) var(--space-2);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-bold);
    color: var(--color-text-secondary);
  }
  .link {
    border: none;
    background: transparent;
    padding: 0;
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    color: var(--color-text-secondary);
  }
  .link:hover {
    color: var(--color-text);
    text-decoration: underline;
  }
  .icon {
    width: var(--control-size);
    height: var(--control-size);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-tertiary);
  }
  .icon:hover {
    color: var(--color-text);
    background: var(--color-surface-hover);
  }
  .scroller {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding-bottom: var(--space-5);
  }
  .spacer {
    position: relative;
  }
  .drop {
    position: absolute;
    left: var(--space-3);
    right: var(--space-3);
    top: 0;
    height: var(--drop-line);
    background: var(--accent, var(--color-accent-fallback));
    z-index: 1;
  }
  .row {
    display: grid;
    grid-template-columns: var(--art-xs) minmax(0, 1fr) auto var(--control-size);
    align-items: center;
    gap: var(--space-3);
    height: var(--row-height);
    padding: 0 var(--space-2);
    border-radius: var(--radius-md);
  }
  .auto-head {
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
    height: var(--row-height);
    padding: 0 var(--space-3) var(--space-2);
  }
  .auto-head h3 {
    margin: 0;
  }
  .auto-head span {
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  .window .row:hover {
    background: var(--color-surface-hover);
  }
  .row.dragging {
    opacity: 0.5;
  }
  .current .t {
    color: var(--accent, var(--color-accent-fallback));
  }
  .text {
    min-width: 0;
    display: flex;
    flex-direction: column;
    text-align: left;
  }
  .play {
    border: none;
    background: transparent;
    padding: 0;
  }
  .t,
  .a {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .t {
    font-weight: var(--font-weight-medium);
  }
  .a,
  .d {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .empty {
    padding: 0 var(--space-3);
    color: var(--color-text-tertiary);
  }
</style>
