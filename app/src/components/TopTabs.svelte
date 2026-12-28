<script lang="ts">
  // The screens, as icons in the top bar. Those the layout puts away
  // sit in a ⋯ menu. While it's edited
  // the menu's pages lie open beside it, to drag in and out.
  import Icon from "./Icon.svelte";
  import RowMenu, { type MenuItem } from "./RowMenu.svelte";
  import type { PieceId, ZoneId } from "../lib/layout";
  import { useLayout } from "../lib/layout.svelte";
  import LayoutPiece from "./LayoutPiece.svelte";
  import type { ScreenDef, ScreenId } from "../lib/modules";

  let {
    screens,
    active,
    counts = {},
    onSelect,
  }: {
    screens: readonly ScreenDef[];
    active: ScreenId | null;
    counts?: Partial<Record<ScreenId, number>>;
    onSelect: (id: ScreenId) => void;
  } = $props();

  const layout = useLayout();
  const piece = (s: ScreenDef) => `page.${s.id}` as PieceId;
  const placed = (zone: ZoneId) =>
    layout.show(zone, (p) => screens.some((s) => piece(s) === p)).map((p) => screens.find((s) => piece(s) === p)!);
  const shown = $derived(placed("pages"));
  const rest = $derived(placed("morePages"));
  // A count shows on its icon; for one inside the menu, ⋯ gets a dot.
  const waiting = $derived(rest.some((s) => counts[s.id]));
  let menu = $state.raw<{ x: number; y: number; items: MenuItem[] } | null>(null);

  const named = (s: ScreenDef) => (counts[s.id] ? `${s.label} (${counts[s.id]})` : s.label);

  function openMenu(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const items = rest.map((s) => ({ label: named(s), icon: s.icon, run: () => onSelect(s.id) }));
    menu = menu ? null : { x: r.left, y: r.bottom, items };
  }
</script>

{#if layout.editing}
  <div class="tabs" role="group" aria-label="Views" data-tauri-drag-region="false">
    <div class="zone" data-zone="pages" data-dir="x">
      {#each shown as s (s.id)}<LayoutPiece id={piece(s)} zone="pages"><span class="glyph"><Icon name={s.icon} size="sm" /></span></LayoutPiece>{/each}
    </div>
    <div class="zone more" data-zone="morePages" data-dir="x" title="In the More menu">
      <span class="glyph"><Icon name="more" size="sm" /></span>
      {#each rest as s (s.id)}<LayoutPiece id={piece(s)} zone="morePages"><span class="glyph"><Icon name={s.icon} size="sm" /></span></LayoutPiece>{/each}
    </div>
  </div>
{:else if shown.length || rest.length}
<nav class="tabs" data-tour="tabs" aria-label="Views">
  {#each shown as s (s.id)}
    <button
      class="bar-button"
      data-tour={`tab-${s.id}`}
      class:active={s.id === active}
      aria-current={s.id === active ? "page" : undefined}
      title={named(s)}
      aria-label={s.label}
      onclick={() => onSelect(s.id)}
    >
      <Icon name={s.icon} size="sm" />
      {#if counts[s.id]}<span class="count tabular">{counts[s.id]}</span>{/if}
    </button>
  {/each}
  {#if rest.length}
    <button
      class="bar-button"
      data-tour="tabs-more"
      class:active={rest.some((s) => s.id === active)}
      title={waiting ? "More (something is waiting)" : "More"}
      aria-label="Other views"
      aria-haspopup="menu"
      aria-expanded={menu != null}
      onclick={openMenu}
    >
      <Icon name="more" size="sm" />
      {#if waiting}<span class="dot" aria-hidden="true"></span>{/if}
    </button>
  {/if}
</nav>
{/if}
{#if menu}
  <!-- The menu sits in the title bar's markup: pressing on it mustn't drag the window. -->
  <div class="menu-host" data-tauri-drag-region="false">
    <RowMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
  </div>
{/if}

<style>
  .menu-host {
    display: contents;
  }
  .tabs {
    display: flex;
    gap: var(--space-2);
    padding-left: var(--space-3);
    border-left: var(--border-width) solid var(--color-border-strong);
  }
  .zone {
    display: flex;
    gap: var(--space-2);
  }
  /* The menu, lying open. */
  .zone.more {
    border: var(--border-width) dashed var(--color-border-strong);
    border-radius: var(--radius-md);
  }
  .glyph {
    width: var(--button-height);
    height: var(--button-height);
    display: grid;
    place-items: center;
    color: var(--color-text-secondary);
  }
  .count {
    position: absolute;
    top: 0;
    right: 0;
    font-size: var(--font-size-xs);
    line-height: 1;
    color: var(--color-text-secondary);
  }
  .dot {
    position: absolute;
    top: var(--space-3);
    right: var(--space-3);
    width: var(--space-3);
    height: var(--space-3);
    border-radius: var(--radius-pill);
    background: var(--color-text);
  }
</style>
