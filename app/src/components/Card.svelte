<script lang="ts">
  // A square-cover card like an album's: a community playlist,
  // one of the user's playlists or a library album on Search. A right-click
  // shows `menu`, when there is one.
  import Cover from "./Cover.svelte";
  import SavedMark from "./SavedMark.svelte";
  import SiteIcon from "./SiteIcon.svelte";
  import type { Site } from "../lib/types";
  import RowMenu, { type MenuEntry } from "./RowMenu.svelte";

  let {
    title,
    sub = null,
    cover = null,
    onOpen,
    menu = null,
    saved = false,
    site = null,
    drag = null,
  }: {
    title: string;
    sub?: string | null;
    /** A picture link, or a library song's cover. */
    cover?: { src?: string | null; track_id?: number | null } | null;
    onOpen: () => void;
    menu?: (() => MenuEntry[]) | null;
    /** Already in the library (search). */
    saved?: boolean;
    /** The site it's from, said on mixed lists (search). */
    site?: Site | null;
    /** Makes the card draggable: starts the drag (a site playlist onto the library panel). */
    drag?: { start: (e: DragEvent) => void; end: () => void } | null;
  } = $props();

  let open = $state<{ x: number; y: number; items: MenuEntry[] } | null>(null);
  function openMenu(e: MouseEvent) {
    if (!menu) return;
    e.preventDefault();
    open = { x: e.clientX, y: e.clientY, items: menu() };
  }
</script>

<button
  class="card"
  {title}
  onclick={onOpen}
  oncontextmenu={openMenu}
  draggable={drag != null}
  ondragstart={(e) => drag?.start(e)}
  ondragend={() => drag?.end()}
>
  <span class="art"><Cover trackId={cover?.track_id ?? null} src={cover?.src ?? null} size="fill" /></span>
  <span class="title">{title}</span>
  {#if sub || saved || site}<span class="sub tabular">{#if site}<span class="from"><SiteIcon {site} size="sm" /></span>{/if}{#if saved}<SavedMark />{/if}{sub ?? ""}</span>{/if}
</button>

{#if open}
  <RowMenu x={open.x} y={open.y} items={open.items} onClose={() => (open = null)} />
{/if}

<style>
  .card {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    min-width: 0;
    padding: var(--space-3);
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--color-text);
    text-align: left;
    transition: background var(--duration-fast) var(--ease);
  }
  .card:hover {
    background: var(--color-surface-hover);
  }
  .art {
    margin-bottom: var(--space-2);
    overflow: hidden;
    border-radius: var(--radius-art);
  }
  .title,
  .sub {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title {
    font-weight: var(--font-weight-medium);
  }
  .sub {
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .from {
    display: inline-flex;
    vertical-align: middle;
    margin-right: var(--space-1);
  }
</style>
