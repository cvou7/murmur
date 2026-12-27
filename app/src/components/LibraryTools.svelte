<script lang="ts" module>
  import { LIBRARY_STYLES } from "../lib/librarylists";
  import type { View } from "../lib/view.svelte";
  import { divider, type MenuEntry } from "./RowMenu.svelte";

  /** The four ways to draw a list, a row of icons at the end of every sort menu. */
  export function styleEntries(view: View): MenuEntry[] {
    return [
      divider,
      {
        label: "View",
        row: LIBRARY_STYLES.map((s) => ({
          label: s.label,
          icon: s.id,
          checked: view.libraryStyle === s.id,
          run: () => view.setLibraryList({ libraryStyle: s.id }),
        })),
      },
    ];
  }
</script>

<script lang="ts">
  // The line above each of the library's lists: a search that's an icon until
  // it's wanted, and the sort, which also holds how the list is drawn.
  import Icon from "./Icon.svelte";

  let {
    what,
    find = $bindable(),
    sortName,
    onSort,
  }: {
    what: "playlists" | "albums" | "artists";
    find: string;
    sortName: string;
    onSort: (e: MouseEvent) => void;
  } = $props();

  let hover = $state(false);
  let focused = $state(false);
  let input: HTMLInputElement | undefined = $state();
  const open = $derived(hover || focused || find !== "");
</script>

<div class="tools">
  <span class="search" class:open role="presentation" onmouseenter={() => (hover = true)} onmouseleave={() => (hover = false)}>
    <button class="icon" title="Search" aria-label={`Search your ${what}`} onclick={() => input?.focus()}>
      <Icon name="search" size="sm" />
    </button>
    <input
      bind:this={input}
      type="text"
      spellcheck="false"
      autocomplete="off"
      placeholder="Search"
      aria-label={`Filter your ${what}`}
      bind:value={find}
      onfocus={() => (focused = true)}
      onblur={() => (focused = false)}
      onkeydown={(e) => {
        if (e.key === "Escape") {
          e.stopPropagation();
          find = "";
          e.currentTarget.blur();
        }
      }}
    />
  </span>
  <button class="sort" aria-label={`${what[0].toUpperCase()}${what.slice(1)} sort: ${sortName}`} title="Sort and view" aria-haspopup="menu" onclick={onSort}>
    <Icon name="sort" size="sm" />
    <span>{sortName}</span>
  </button>
</div>

<style>
  .tools {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin: 0 0 var(--space-3);
    padding: 0 var(--space-3);
  }
  .search {
    display: flex;
    align-items: center;
    min-width: var(--control-size);
    height: var(--control-size);
    border-radius: var(--radius-md);
    color: var(--color-text-secondary);
  }
  .search.open {
    flex: 1;
    background: var(--color-surface-raised);
  }
  /* The whole box lights when typing, as the top bar's search does. */
  .search:focus-within {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  button {
    display: flex;
    align-items: center;
    height: var(--control-size);
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .icon {
    flex: none;
    justify-content: center;
    width: var(--control-size);
    padding: 0;
  }
  input {
    width: 0;
    min-width: 0;
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text);
    font: inherit;
    font-size: var(--font-size-sm);
    opacity: 0;
  }
  /* No ring of its own inside the box; the box shows the focus. */
  input:focus-visible {
    outline: none;
  }
  .open input {
    flex: 1;
    padding-right: var(--space-3);
    opacity: 1;
  }
  .sort {
    min-width: 0;
    margin-left: auto;
    gap: var(--space-3);
    padding: 0 var(--space-3);
  }
  .sort span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sort:hover,
  .icon:hover {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
</style>
