<script lang="ts">
  // The screens, as icons in the top bar. A few have their own icon and the
  // rest sit in a ⋯ menu; `favorites` null gives every screen an icon.
  import Icon from "./Icon.svelte";
  import RowMenu, { type MenuItem } from "./RowMenu.svelte";
  import type { ScreenDef, ScreenId } from "../lib/modules";

  let {
    screens,
    favorites,
    active,
    counts = {},
    onSelect,
  }: {
    screens: readonly ScreenDef[];
    favorites: readonly ScreenId[] | null;
    active: ScreenId | null;
    counts?: Partial<Record<ScreenId, number>>;
    onSelect: (id: ScreenId) => void;
  } = $props();

  const shown = $derived(screens.filter((s) => favorites == null || favorites.includes(s.id)));
  const rest = $derived(screens.filter((s) => !shown.includes(s)));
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
