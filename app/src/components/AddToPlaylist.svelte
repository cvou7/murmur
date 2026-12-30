<script lang="ts">
  // The "+" on the Now playing panel (the player bar has it in its ⋯ menu): adds it to a playlist, the
  // same list of playlists as a song row's menu. A stream goes into the
  // library first (a streaming entry), the way adding it from search does.
  import { usePlaylists } from "../lib/playlists.svelte";
  import { addQueueItem, queueIds } from "../lib/songmenu";
  import type { PlaylistRef, QueueItem } from "../lib/types";
  import Icon from "./Icon.svelte";
  import RowMenu, { type MenuEntry } from "./RowMenu.svelte";

  let { item }: { item: QueueItem } = $props();

  const playlists = usePlaylists();
  let menu = $state<{ x: number; y: number; items: MenuEntry[] } | null>(null);
  // A stream's title arrives a moment after it starts; it can't be added without one.
  const ready = $derived(item.kind === "track" || !!item.title);

  function open(e: MouseEvent) {
    if (!playlists) return;
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    // The menu shows its playlists straight away; it keeps itself on screen.
    // It stays open, so it keeps to this song if the next one starts.
    const song = item;
    const lists = playlists;
    const items = lists.addMenu((p) => addQueueItem(lists, song, p), queueIds(song)).items ?? [];
    menu = { x: r.left, y: r.top, items };
  }
</script>

{#if playlists}
  <button
    class="add"
    title="Add to playlist"
    aria-label="Add to playlist"
    aria-haspopup="menu"
    disabled={!ready}
    onclick={open}
  >
    <Icon name="playlist-add" size="sm" />
  </button>
  {#if menu}
    <RowMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
  {/if}
{/if}

<style>
  .add {
    flex: none;
    width: var(--control-size);
    height: var(--control-size);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-secondary);
    transition: color var(--duration-fast) var(--ease);
  }
  .add:hover:not(:disabled) {
    color: var(--color-text);
  }
  .add:disabled {
    color: var(--color-text-tertiary);
    cursor: default;
  }
</style>
