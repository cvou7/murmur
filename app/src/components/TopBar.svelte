<script lang="ts">
  import { isTauri } from "@tauri-apps/api/core";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";
  import type { PieceId, ZoneId } from "../lib/layout";
  import { useLayout } from "../lib/layout.svelte";
  import LayoutPiece from "./LayoutPiece.svelte";

  let {
    canBack = false,
    canForward = false,
    onBack,
    onForward,
    query = "",
    onSearch,
    onSpecific,
    specificActive = false,
    advanced,
    onSettings,
    settingsActive = false,
    panelHidden = false,
    onTogglePanel,
    tabs,
    wideTabs = false,
  }: {
    canBack?: boolean;
    canForward?: boolean;
    onBack?: () => void;
    onForward?: () => void;
    /** The search that's showing; the box follows it (for example on Back). */
    query?: string;
    /** Present only when the search module is on. */
    onSearch?: (query: string) => void;
    /** Opens or closes the advanced search dropdown (the sliders in the box; search module). */
    onSpecific?: () => void;
    /** The dropdown is open. */
    specificActive?: boolean;
    /** The dropdown itself, drawn under the box while open. */
    advanced?: Snippet;
    /** Present only when some module has settings. */
    onSettings?: () => void;
    settingsActive?: boolean;
    /** The library panel is collapsed. */
    panelHidden?: boolean;
    /** Collapses or opens the library panel; absent while there is none. */
    onTogglePanel?: () => void;
    /** The screens, drawn after Back and Forward. */
    tabs?: Snippet;
    /** Many screens have an icon, so the sides need more room. */
    wideTabs?: boolean;
  } = $props();

  // Where each button sits, and which are hidden.
  const layout = useLayout();
  function exists(id: PieceId): boolean {
    if (id === "top.panel") return !!onTogglePanel;
    if (id === "top.nav") return !!(onBack || onForward);
    return !!onSettings;
  }

  /** How long typing pauses before the search runs. */
  const TYPING_PAUSE = 450;
  /* The box narrows with the window, and with more icons beside it; below this
     the long hint would be cut off. 0 is before it's been measured. */
  const SHORT_HINT_BELOW = 350;
  const SHORTEST_HINT_BELOW = 240;
  let boxWidth = $state(0);
  const hint = $derived(
    !boxWidth || boxWidth >= SHORT_HINT_BELOW
      ? "Search songs and artists, or paste a link"
      : boxWidth >= SHORTEST_HINT_BELOW
        ? "Search or paste a link"
        : "Search",
  );
  let text = $state("");
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    text = query;
  });

  function run() {
    clearTimeout(timer);
    if (text.trim()) onSearch?.(text);
  }

  function typed() {
    clearTimeout(timer);
    timer = setTimeout(run, TYPING_PAUSE);
  }

  // The window has no system frame; this bar is its title bar.
  const desktop = isTauri();
  const win = desktop ? getCurrentWindow() : null;
</script>

<!-- The buttons on either side, each on its own so the user can move and hide them. -->
{#snippet control(id: PieceId)}
  {#if id === "top.panel"}
    <button
      class="bar-button"
      data-tour="library-toggle"
      title={panelHidden ? "Show your library" : "Hide your library"}
      aria-label={panelHidden ? "Show your library" : "Hide your library"}
      aria-pressed={!panelHidden}
      onclick={onTogglePanel}
    >
      <Icon name="sidebar" size="sm" />
    </button>
  {:else if id === "top.nav"}
    <nav class="nav">
      <button class="bar-button" title="Back" aria-label="Back" disabled={!canBack} onclick={onBack}>
        <Icon name="back" size="sm" />
      </button>
      <button class="bar-button" title="Forward" aria-label="Forward" disabled={!canForward} onclick={onForward}>
        <Icon name="forward" size="sm" />
      </button>
    </nav>
  {:else if id === "top.settings"}
    <button class="bar-button" class:active={settingsActive} title="Settings" aria-label="Settings" onclick={onSettings}>
      <Icon name="settings" size="sm" />
    </button>
  {/if}
{/snippet}
{#snippet pieces(zone: ZoneId)}
  <div class="zone" class:editing={layout.editing} data-zone={zone} data-dir="x" data-tauri-drag-region={layout.editing ? "false" : undefined}>
    {#each layout.show(zone, exists) as id (id)}
      <LayoutPiece {id} {zone}>{@render control(id)}</LayoutPiece>
    {/each}
  </div>
{/snippet}

<!-- The window's title bar: every bit of it that isn't a button or the search
     drags the window, and a double-click there maximizes it. -->
<header class="bar" class:wide-tabs={wideTabs} data-tauri-drag-region="deep">
  <div class="side">
  {@render pieces("topLeft")}
  {@render tabs?.()}
  </div>
  <!-- A click in the box, or in what drops down from it, never drags. -->
  {#if onSearch && layout.show("search", () => true).length}
    <div class="search-wrap" data-tour="search" class:editing={layout.editing} data-zone="search" data-dir="x" data-tauri-drag-region="false">
    <LayoutPiece id="top.search" zone="search">
    <form class="search" role="search" bind:clientWidth={boxWidth} onsubmit={(e) => (e.preventDefault(), run())}>
      <Icon name="search" size="sm" />
      <input
        id="search-input"
        type="search"
        placeholder={hint}
        aria-label="Search"
        autocomplete="off"
        spellcheck="false"
        maxlength="200"
        bind:value={text}
        oninput={typed}
        onkeydown={(e) => {
          if (e.key === "Escape") (e.currentTarget as HTMLInputElement).blur();
        }}
      />
      {#if onSpecific}
        <button
          type="button"
          class="adv"
          class:open={specificActive}
          data-advanced-toggle
          title="Advanced search: an artist plus a title, year, length or lyrics"
          aria-label="Advanced search"
          aria-expanded={specificActive}
          onclick={() => onSpecific()}
        >
          <Icon name="tune" size="sm" />
        </button>
      {/if}
    </form>
    </LayoutPiece>
    {#if specificActive && advanced}{@render advanced()}{/if}
    </div>
  {/if}
  <div class="side end">
  {@render pieces("topRight")}
  {#if win}
    <div class="window">
      <button title="Minimise" aria-label="Minimise" onclick={() => win.minimize()}>
        <Icon name="minimize" size="sm" />
      </button>
      <button title="Maximise" aria-label="Maximise" onclick={() => win.toggleMaximize()}>
        <Icon name="maximize" size="sm" />
      </button>
      <button class="close" title="Close" aria-label="Close" onclick={() => win.close()}>
        <Icon name="close" size="sm" />
      </button>
    </div>
  {/if}
  </div>
</header>

<style>
  .bar {
    height: var(--topbar-height);
    display: grid;
    /* The search stays in the middle of the window. The equal sides hold the
       buttons, so it narrows before it would have to move over. */
    grid-template-columns:
      minmax(max-content, 1fr)
      min(var(--search-width), max(var(--search-least, var(--search-min)), 100% - 2 * var(--topbar-side)))
      minmax(max-content, 1fr);
    align-items: center;
    flex: none;
  }
  /* In a small window the search gives up the exact middle before it gets tiny. */
  .wide-tabs {
    --topbar-side: var(--topbar-side-all);
    --search-least: max(var(--search-min), min(var(--search-small), 100% - var(--topbar-side-all) - var(--topbar-end)));
  }
  .side {
    display: flex;
    align-items: center;
    align-self: stretch;
    gap: var(--space-4);
    padding-left: var(--space-4);
  }
  .end {
    grid-column: 3;
    justify-content: flex-end;
  }
  /* Nothing of its own: the buttons sit in the bar as if it weren't there. */
  .zone {
    display: contents;
  }
  .zone.editing {
    display: flex;
    gap: var(--space-2);
  }
  .search-wrap.editing :global(.piece) {
    flex: 1;
    min-width: 0;
  }
  .nav {
    display: flex;
    gap: var(--space-3);
  }
  .search {
    flex: 1;
    min-width: 0;
    height: var(--button-height);
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: 0 var(--space-4);
    border-radius: var(--radius-pill);
    background: var(--color-surface-raised);
    color: var(--color-text-tertiary);
    transition: background var(--duration-fast) var(--ease);
  }
  .search:hover {
    background: var(--color-surface-hover);
  }
  .search:focus-within {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  .search input {
    flex: 1;
    min-width: 0;
    border: none;
    background: transparent;
    outline: none;
    user-select: text;
  }
  .search input::-webkit-search-cancel-button {
    appearance: none;
  }
  .adv {
    flex: none;
    width: var(--icon-md);
    height: var(--icon-md);
    display: grid;
    place-items: center;
    /* The browser's own button padding pushed the icon right of center. */
    padding: 0;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-tertiary);
    transition:
      color var(--duration-fast) var(--ease),
      background var(--duration-fast) var(--ease);
  }
  .adv:hover {
    color: var(--color-text);
  }
  .adv.open {
    color: var(--color-text);
    background: var(--color-surface-active);
  }
  .search-wrap {
    grid-column: 2;
    position: relative;
    min-width: 0;
    display: flex;
  }
  .search input::placeholder {
    color: var(--color-text-tertiary);
  }
  .window {
    display: flex;
    flex: none;
    align-self: stretch;
  }
  .window button {
    width: var(--topbar-height);
    border: none;
    background: transparent;
    color: var(--color-text-secondary);
    display: grid;
    place-items: center;
    transition: background var(--duration-fast) var(--ease);
  }
  .window button:hover {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  .window .close:hover {
    background: var(--color-window-close-hover);
    color: var(--color-text);
  }
</style>
