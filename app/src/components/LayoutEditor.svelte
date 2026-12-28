<script lang="ts">
  // The page while the layout is edited: how it works, the saved
  // layouts, and the way out. The pieces themselves are dragged in place,
  // around it.
  import { tick, type ComponentProps } from "svelte";
  import { BARS, DEFAULT_SNAPSHOT, DENSITIES, READY_LAYOUTS, setTopPages, topPages, type PieceId } from "../lib/layout";
  import { useLyrics } from "../lib/lyrics.svelte";
  import { useVideos } from "../lib/videos.svelte";
  import LayoutPiece from "./LayoutPiece.svelte";
  import { useLayout, type SavedLayout } from "../lib/layout.svelte";
  import Icon from "./Icon.svelte";
  import LayoutThumb from "./LayoutThumb.svelte";
  import RowMenu, { type MenuEntry } from "./RowMenu.svelte";

  let { playerOn = false }: { playerOn?: boolean } = $props();

  const layout = useLayout();
  const lyrics = useLyrics();
  const videos = useVideos();
  const VIEW_ICONS: Partial<Record<PieceId, ComponentProps<typeof Icon>["name"]>> = {
    "view.song": "image",
    "view.lyrics": "lyrics",
    "view.video": "video",
    "view.more": "more",
    "view.effects": "effects",
  };
  function exists(id: PieceId): boolean {
    if (id === "view.lyrics") return lyrics != null;
    if (id === "view.video") return videos != null;
    return true;
  }
  const top = $derived(topPages(layout.current));
  const NAMES = { compact: "Compact", normal: "Normal", roomy: "Roomy", slim: "Slim", tall: "Tall" };
  const isDefault = $derived(layout.isCurrent(null));

  let menu = $state<{ x: number; y: number; items: MenuEntry[] } | null>(null);
  function openMenu(e: MouseEvent, s: SavedLayout) {
    e.preventDefault();
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const items: MenuEntry[] = [{ label: "Rename", run: () => (layout.naming = s.id) }];
    if (!layout.isCurrent(s)) items.push({ label: "Replace with the layout in use", icon: "layout", run: () => layout.replace(s.id) });
    items.push({ label: "Delete layout", run: () => layout.remove(s.id) });
    const point = e.type === "contextmenu";
    menu = { x: point ? e.clientX : r.left, y: point ? e.clientY : r.bottom, items };
  }

  /** The name's text box, ready to type over. */
  function typing(node: HTMLInputElement) {
    void tick().then(() => {
      node.focus();
      node.select();
    });
  }
  function nameKey(e: KeyboardEvent, s: SavedLayout) {
    if (e.key === "Enter") layout.rename(s.id, (e.currentTarget as HTMLInputElement).value);
    else if (e.key === "Escape") layout.naming = null;
  }
</script>

<section class="editor" aria-label="Edit layout">
  <header>
    <div>
      <h1>Edit layout</h1>
      <p>Drag anything around this page to move it. Click it to hide or show it.</p>
      <p>Drag a panel, or a part of Now Playing, to any edge of another panel. Held over the middle of this page, it floats.</p>
    </div>
    <button class="primary" onclick={() => layout.done()}>Done</button>
  </header>

  <h2>Layouts</h2>
  <ul>
    <li>
      <button class="card" class:on={isDefault} aria-pressed={isDefault} onclick={() => layout.use(null)}>
        <LayoutThumb snapshot={DEFAULT_SNAPSHOT} />
        <span class="name">Default</span>
      </button>
    </li>
    {#each READY_LAYOUTS as r (r.name)}
      {@const on = layout.isCurrent(r)}
      <li>
        <button class="card" class:on aria-pressed={on} onclick={() => layout.use(r)}>
          <LayoutThumb snapshot={r} />
          <span class="name">{r.name}</span>
        </button>
      </li>
    {/each}
    {#each layout.saved as s (s.id)}
      {@const on = layout.isCurrent(s)}
      <li>
        {#if layout.naming === s.id}
          <div class="card" class:on>
            <LayoutThumb snapshot={s} />
            <input
              value={s.name}
              maxlength="40"
              aria-label="Layout name"
              use:typing
              onkeydown={(e) => nameKey(e, s)}
              onblur={(e) => layout.naming === s.id && layout.rename(s.id, e.currentTarget.value)}
            />
          </div>
        {:else}
          <button class="card" class:on aria-pressed={on} onclick={() => layout.use(s)} oncontextmenu={(e) => openMenu(e, s)}>
            <LayoutThumb snapshot={s} />
            <span class="name">{s.name}</span>
          </button>
          <button class="more" title="More" aria-label={`More for ${s.name}`} aria-haspopup="menu" onclick={(e) => openMenu(e, s)}>
            <Icon name="more" size="sm" />
          </button>
        {/if}
      </li>
    {/each}
    {#if !isDefault && ![...READY_LAYOUTS, ...layout.saved].some((s) => layout.isCurrent(s))}
      <li>
        <button class="card new" onclick={() => layout.keep()}>
          <LayoutThumb snapshot={layout.snapshot()} />
          <span class="name"><Icon name="plus" size="sm" /> Save this layout</span>
        </button>
      </li>
    {/if}
  </ul>

  <h2 class="views">Lists and panels</h2>
  <div class="pills" role="group" aria-label="Size of lists and panels">
    {#each DENSITIES as d (d)}
      <button class="pill" class:on={layout.current.density === d} aria-pressed={layout.current.density === d} onclick={() => layout.set({ ...layout.current, density: d }, "Changed the size of lists and panels")}>{NAMES[d]}</button>
    {/each}
  </div>
  {#if playerOn}
    <h2 class="views">Player bar</h2>
    <div class="pills" role="group" aria-label="Height of the player bar">
      {#each BARS as b (b)}
        <button class="pill" class:on={layout.current.bar === b} aria-pressed={layout.current.bar === b} onclick={() => layout.set({ ...layout.current, bar: b }, "Changed the player bar's height")}>{NAMES[b]}</button>
      {/each}
    </div>
  {/if}

  <h2 class="views">Top bar</h2>
  <div class="pills" role="group" aria-label="Views with an icon in the top bar">
    <button class="pill" class:on={top === "all"} aria-pressed={top === "all"} onclick={() => layout.set(setTopPages(layout.current, "all"), "Gave every view an icon")}>All views</button>
    <button class="pill" class:on={top === "main"} aria-pressed={top === "main"} title="The others go in the ⋯ menu" onclick={() => layout.set(setTopPages(layout.current, "main"), "Kept the main views in the top bar")}>Main views</button>
  </div>

  {#if playerOn}
    <!-- These two views can't be open beside this page, so their parts are here. -->
    <h2 class="views">Full screen and mini full view</h2>
    <div class="parts" data-zone="view" data-dir="x">
      {#each layout.show("view", exists) as id (id)}<LayoutPiece {id} zone="view" row icon={VIEW_ICONS[id]} />{/each}
    </div>
    <div class="parts" data-zone="viewButtons" data-dir="x">
      {#each layout.show("viewButtons", exists) as id (id)}<LayoutPiece {id} zone="viewButtons" row icon={VIEW_ICONS[id]} />{/each}
    </div>
  {/if}
</section>

{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
{/if}

<style>
  .editor {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-6);
  }
  header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-5);
    margin-bottom: var(--space-7);
  }
  h1 {
    margin: 0 0 var(--space-4);
    font-size: var(--font-size-xxl);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
  }
  h2 {
    margin: 0 0 var(--space-4);
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .views {
    margin-top: var(--space-7);
  }
  .pills {
    display: flex;
    gap: var(--space-3);
  }
  .pill {
    height: var(--pill-height);
    padding: 0 var(--space-4);
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-surface-raised);
    color: var(--color-text);
  }
  .pill:hover:not(.on) {
    background: var(--color-surface-hover);
  }
  .pill.on {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .parts {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
    margin-bottom: var(--space-3);
  }
  .parts :global(.piece) {
    flex: 1;
    min-width: var(--library-tile);
  }
  p {
    margin: 0 0 var(--space-2);
    color: var(--color-text-secondary);
  }
  .primary {
    flex: none;
    height: var(--button-height);
    padding: 0 var(--space-6);
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
    font-weight: var(--font-weight-bold);
  }
  .primary:hover {
    background: var(--color-primary-bg-hover);
  }
  ul {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(var(--card-width), 1fr));
    gap: var(--space-4);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    position: relative;
    min-width: 0;
  }
  .card {
    width: 100%;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-3);
    border: none;
    border-radius: var(--radius-lg);
    background: transparent;
    color: var(--color-text-secondary);
    text-align: left;
    transition: background var(--duration-fast) var(--ease);
  }
  .card:hover {
    background: var(--color-surface-hover);
  }
  .card.on {
    background: var(--color-surface-active);
    color: var(--color-text);
  }
  .name {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    height: var(--status-mark);
    padding: 0 calc(var(--control-size) - var(--space-3)) 0 var(--space-2);
    font-weight: var(--font-weight-medium);
    white-space: nowrap;
    overflow: hidden;
  }
  .new {
    border: var(--border-width) dashed var(--color-border-strong);
  }
  .new .name {
    padding-right: 0;
  }
  input {
    width: 100%;
    height: var(--status-mark);
    padding: 0 var(--space-2);
    border: none;
    border-radius: var(--radius-sm);
    background: var(--color-surface-hover);
    color: var(--color-text);
    user-select: text;
  }
  .more {
    position: absolute;
    right: var(--space-2);
    bottom: var(--space-2);
    width: var(--control-size);
    height: var(--control-size);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-tertiary);
  }
  .more:hover {
    color: var(--color-text);
  }
</style>
