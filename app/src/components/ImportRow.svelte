<script lang="ts">
  // One song of a playlist being imported, or one an import didn't find:
  // its names, its length, and what it will be. The status opens the menu
  // to pick, search again or paste a link.
  import Loading from "./Loading.svelte";
  import RowMenu, { divider, type MenuEntry } from "./RowMenu.svelte";
  import { formatTime } from "../lib/player.svelte";
  import * as pi from "../lib/playlistimport";

  let {
    row,
    searchOn,
    last,
    onPicked,
    onError,
  }: {
    row: pi.Row;
    searchOn: boolean;
    /** The menu's last entry: leaving the song out. */
    last: MenuEntry;
    /** The user picked, searched or pasted something for this row. */
    onPicked: (row: pi.Row) => void;
    onError: (e: unknown) => void;
  } = $props();

  let menu = $state<{ x: number; y: number; items: MenuEntry[] } | null>(null);
  /** The search words or link being typed. */
  let asking = $state<{ q: string; mode: "search" | "link" } | null>(null);

  const s = $derived(pi.status(row));

  function optionLabel(o: pi.Option): string {
    const where = o.kind === "library" ? (o.song.downloaded ? "Library" : "Library (streaming)") : o.kind === "stream" && o.manual ? "Your link" : o.own ? `Its own ${o.site === "youtube" ? "YouTube" : "SoundCloud"} upload` : o.site === "youtube" ? "YouTube Music" : "SoundCloud";
    const who = o.song.artist ? ` · ${o.song.artist}` : "";
    const len = o.song.duration != null ? ` · ${formatTime(o.song.duration)}` : "";
    return `${where}: ${o.song.title}${who}${len}`;
  }

  const same = (a: pi.Choice | null, o: pi.Option) =>
    !!a &&
    a.kind === o.kind &&
    (a.kind === "library" ? a.song.track_id === (o as Extract<pi.Option, { kind: "library" }>).song.track_id : a.kind === "stream" && a.song.url === (o as Extract<pi.Option, { kind: "stream" }>).song.url);

  function openMenu(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const items: MenuEntry[] = [
      ...row.options.map((o) => ({
        label: optionLabel(o),
        checked: same(row.choice, o),
        run: () => {
          row.choice = o;
          row.picked = true;
          onPicked(row);
        },
      })),
      divider,
      ...(searchOn && !row.item.unavailable
        ? [{ label: "Search with other words…", run: () => (asking = { q: pi.query(row.item), mode: "search" }) }]
        : []),
      { label: "Use a YouTube or SoundCloud link…", run: () => (asking = { q: "", mode: "link" }) },
      last,
    ];
    menu = { x: r.left, y: r.bottom + 4, items };
  }

  async function searchAgain() {
    if (!asking) return;
    const { q, mode } = asking;
    asking = null;
    if (!q.trim()) return;
    row.finding = true;
    try {
      if (mode === "link") {
        await pi.useLink(row, q);
      } else {
        row.options = row.options.filter((o) => o.kind === "library" || o.song === (row.choice as pi.Option | null)?.song);
        await pi.find(row, q.trim(), { all: true });
      }
    } catch (e) {
      onError(e);
    }
    row.finding = false;
    onPicked(row);
  }
</script>

<li class:quiet={s === "skip" || s === "missing"}>
  <span class="n tabular">{row.item.index + 1}</span>
  <span class="song">
    <span class="title">{row.item.unavailable ? "Unavailable song" : row.item.title}</span>
    <span class="detail">
      {#if row.item.unavailable}The site no longer shows this song (private or deleted).{:else}{row.item.artist ?? ""}{#if row.item.protected} · protected on SoundCloud{/if}{/if}
    </span>
  </span>
  <span class="len tabular detail">{row.item.duration != null ? formatTime(row.item.duration) : ""}</span>
  {#if asking}
    <span class="ask">
      <!-- svelte-ignore a11y_autofocus -->
      <input
        bind:value={asking.q}
        autofocus
        aria-label={asking.mode === "link" ? "Song link" : "Search for"}
        placeholder={asking.mode === "link" ? "Paste a YouTube or SoundCloud song link" : undefined}
        onkeydown={(e) => {
          if (e.key === "Enter") searchAgain();
          if (e.key === "Escape") asking = null;
        }}
      />
      <button class="small" onclick={searchAgain}>{asking.mode === "link" ? "Use" : "Search"}</button>
    </span>
  {:else if s === "finding"}
    <span class="status"><Loading label="Looking it up" /></span>
  {:else}
    <button
      class="status {s}"
      aria-haspopup="menu"
      title={row.choice && row.choice.kind !== "skip" ? optionLabel(row.choice) : undefined}
      onclick={openMenu}
    >
      {pi.STATUS_LABEL[s]}
    </button>
  {/if}
</li>

{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
{/if}

<style>
  li {
    display: grid;
    grid-template-columns: var(--space-7) minmax(0, 1fr) auto auto;
    align-items: center;
    gap: var(--space-3);
    min-height: var(--row-height);
    border-bottom: var(--border-width) solid var(--color-border);
  }
  li.quiet .title {
    color: var(--color-text-tertiary);
  }
  .detail {
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  .n {
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
    text-align: right;
  }
  .song {
    display: flex;
    flex-direction: column;
    min-width: 0;
    padding: var(--space-1) 0;
  }
  .song > span {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .status {
    min-width: var(--status-width-sm);
    height: var(--button-height);
    padding: 0 var(--space-3);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: transparent;
    font-size: var(--font-size-sm);
    text-align: center;
  }
  span.status {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border-color: transparent;
  }
  .status:hover:not(:disabled) {
    background: var(--color-surface-hover);
  }
  .status.pick {
    border-color: var(--color-warning);
    color: var(--color-warning);
  }
  .status.missing,
  .status.skip {
    color: var(--color-text-tertiary);
  }
  .ask {
    grid-column: 3 / span 2;
    display: flex;
    gap: var(--space-2);
    min-width: var(--list-search-width);
  }
  input {
    flex: 1;
    min-width: 0;
    height: var(--button-height);
    padding: 0 var(--space-3);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    color: var(--color-text);
    font: inherit;
    font-size: var(--font-size-sm);
  }
  .small {
    flex: none;
    height: var(--button-height);
    padding: 0 var(--space-3);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: transparent;
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
  }
  .small:hover {
    background: var(--color-surface-hover);
  }
</style>
