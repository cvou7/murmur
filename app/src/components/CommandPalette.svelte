<script lang="ts">
  // Ctrl+K: type to find a song, artist, album, playlist, page or
  // action, and do it without the mouse. ↑↓ move, Enter does the main thing,
  // Shift+Enter queues, Ctrl+Enter plays, Tab opens the item's menu.
  import { onMount, tick } from "svelte";
  import { ready, search } from "../lib/palette";
  import { actionItems, libraryItems, startGroups, type PaletteContext, type PaletteItem } from "../lib/paletteitems";
  import type { Palette } from "../lib/palettestore.svelte";
  import Cover from "./Cover.svelte";
  import Icon from "./Icon.svelte";
  import RowMenu, { isDivider, type MenuEntry } from "./RowMenu.svelte";

  let { palette, context }: { palette: Palette; context: PaletteContext } = $props();

  let text = $state("");
  let at = $state(0);
  let input: HTMLInputElement | undefined = $state();
  let list: HTMLDivElement | undefined = $state();
  let menu = $state.raw<{ x: number; y: number; items: MenuEntry[]; title: string } | null>(null);

  const actions = $derived(actionItems(context));
  const stored = $derived(libraryItems(context, palette.tracks).map(ready));
  const prepared = $derived([...actions.map(ready), ...stored]);
  const groups = $derived.by(() => {
    const typed = text.trim();
    if (!typed) return startGroups(actions).map((g) => ({ ...g, more: 0 }));
    const found: { heading: string; items: PaletteItem[]; more: number }[] = search(prepared, typed).map((g) => ({ ...g, heading: g.label }));
    const online = context.search;
    if (online) {
      // Always last: what the library doesn't have may be online.
      const link = /^(https?:\/\/|www\.)\S+$/i.test(typed);
      const go: PaletteItem = {
        id: "online",
        kind: "command",
        title: link ? "Open this link" : `Search online for “${typed}”`,
        sub: link ? typed : null,
        icon: link ? "link" : "search",
        verb: link ? "Open" : "Search",
        run: () => {
          context.view.setFullScreen(false);
          online(typed);
        },
      };
      found.push({ heading: "Online", items: [go], more: 0 });
    }
    return found;
  });
  const flat = $derived(groups.flatMap((g) => g.items));
  const chosen = $derived(flat[Math.min(at, flat.length - 1)]);
  /** Each item's place among all of them, for the arrow keys. */
  const place = $derived(new Map(flat.map((i, n) => [i.id, n])));

  $effect(() => {
    // New words start at the best answer.
    void text;
    at = 0;
    if (list) list.scrollTop = 0;
  });

  $effect(() => {
    // Read at once, and again if the library changes while it's open.
    void context.library.version;
    void palette.load(context.library);
  });

  onMount(() => {
    const before = document.activeElement as HTMLElement | null;
    input?.focus();
    return () => {
      // Back to where the keyboard was, unless something else took it.
      if (before?.isConnected && (document.activeElement === document.body || document.activeElement == null)) before.focus({ preventScroll: true });
    };
  });

  async function move(to: number) {
    if (!flat.length) return;
    at = (to + flat.length) % flat.length;
    await tick();
    list?.querySelector("[aria-selected='true']")?.scrollIntoView?.({ block: "nearest" });
  }

  function act(item: PaletteItem, what: "run" | "queue" | "play" = "run") {
    // Something to choose from opens its list, however it was picked.
    if (item.verb === "Choose") return void openMenu(item);
    const go = what === "queue" ? item.queue : what === "play" ? (item.play ?? item.run) : item.run;
    if (!go) return;
    palette.close();
    go();
  }

  /** Choosing anything in the menu closes the palette too. */
  function closing(entries: MenuEntry[]): MenuEntry[] {
    return entries.map((e) => {
      if (isDivider(e)) return e;
      const { run, items: more } = e;
      return {
        ...e,
        run: run && !e.stay ? () => (palette.close(), run()) : run,
        items: more && closing(more),
      };
    });
  }

  async function openMenu(item: PaletteItem, point?: { x: number; y: number }) {
    if (!item.menu) return;
    const entries = await item.menu();
    const row = list?.querySelector(`[data-id="${CSS.escape(item.id)}"]`)?.getBoundingClientRect();
    const where = point ?? { x: (row?.right ?? 0) - (row?.width ?? 0) / 3, y: row?.bottom ?? 0 };
    menu = { ...where, items: closing(entries), title: item.menuTitle ?? item.title };
  }

  function closeMenu() {
    menu = null;
    input?.focus();
  }

  function key(e: KeyboardEvent) {
    // Keys that are part of typing a character (Japanese, Chinese, Korean).
    if (e.isComposing) return;
    const mod = e.ctrlKey || e.metaKey;
    if (e.key === "Escape" || (mod && e.key.toLowerCase() === "k")) {
      if (!e.repeat) palette.close();
    } else if (mod && e.key.toLowerCase() === "f") {
      /* not the web view's own find bar over the palette */
    }
    else if (e.key === "ArrowDown") void move(at + 1);
    else if (e.key === "ArrowUp") void move(at - 1);
    else if (e.key === "PageDown") void move(Math.min(flat.length - 1, at + 8));
    else if (e.key === "PageUp") void move(Math.max(0, at - 8));
    else if (e.key === "Enter") {
      if (chosen) act(chosen, e.shiftKey ? "queue" : mod ? "play" : "run");
    } else if (e.key === "Tab") {
      // The focus stays in the box; Tab is for the item's menu.
      if (chosen) void openMenu(chosen);
    } else return;
    e.preventDefault();
  }
</script>

<!-- Keys pressed here are the palette's: none reach the player or the lists behind. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div onkeydown={(e) => e.stopPropagation()}>
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div class="backdrop" onclick={(e) => e.target === e.currentTarget && palette.close()}>
    <!-- The box keeps the focus wherever else the palette is clicked. -->
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_interactive_supports_focus -->
    <div class="palette" role="dialog" aria-modal="true" aria-label="Command palette" onmousedown={(e) => e.target !== input && e.preventDefault()}>
      <div class="box">
        <Icon name="search" />
        <input
          bind:this={input}
          bind:value={text}
          onkeydown={key}
          type="text"
          placeholder="Find a song, playlist, page or action"
          aria-label="Find or do anything"
          role="combobox"
          aria-expanded="true"
          aria-controls="palette-list"
          aria-activedescendant={chosen ? `palette-${place.get(chosen.id)}` : undefined}
          autocomplete="off"
          spellcheck="false"
          maxlength="200"
        />
      </div>
      <div class="list" id="palette-list" role="listbox" tabindex="-1" bind:this={list}>
        {#each groups as g (g.heading)}
          <div role="group" aria-label={g.heading}>
            <div class="heading" aria-hidden="true">
              {g.heading}{#if g.more}<span class="more">{g.more.toLocaleString()} more</span>{/if}
            </div>
            {#each g.items as item (item.id)}
              {@const n = place.get(item.id)}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <div
                class="row"
                id={`palette-${n}`}
                data-id={item.id}
                role="option"
                tabindex="-1"
                aria-selected={item === chosen}
                aria-checked={item.on}
                onmousemove={() => (at = n!)}
                onclick={(e) => act(item, e.shiftKey ? "queue" : e.ctrlKey || e.metaKey ? "play" : "run")}
                oncontextmenu={(e) => (e.preventDefault(), void openMenu(item, { x: e.clientX, y: e.clientY }))}
              >
                <span class="art">
                  {#if item.trackId != null}<Cover trackId={item.trackId} size="xs" />{:else}<Icon name={item.icon} size="sm" />{/if}
                </span>
                <span class="words">
                  <span class="name">{item.title}</span>
                  {#if item.sub}<span class="sub">{item.sub}</span>{/if}
                </span>
                {#if item.keys}<kbd>{item.keys}</kbd>{/if}
                {#if item.on !== undefined}<span class="switch" class:on={item.on} aria-hidden="true"><span class="knob"></span></span>{/if}
              </div>
            {/each}
          </div>
        {:else}
          <p class="none">Nothing matches.</p>
        {/each}
      </div>
      <div class="hints" aria-hidden="true">
        <span><kbd>↑</kbd><kbd>↓</kbd> move</span>
        {#if chosen}<span><kbd>Enter</kbd> {(chosen.verb ?? (chosen.kind === "command" ? (chosen.on === undefined ? "Run" : "Switch") : "Open")).toLowerCase()}</span>{/if}
        {#if chosen?.queue}<span><kbd>Shift</kbd><kbd>Enter</kbd> add to queue</span>{/if}
        {#if chosen?.play && chosen.kind !== "song"}<span><kbd>Ctrl</kbd><kbd>Enter</kbd> play</span>{/if}
        {#if chosen?.menu && chosen.verb !== "Choose"}<span><kbd>Tab</kbd> more</span>{/if}
        <span class="close"><kbd>Esc</kbd> close</span>
      </div>
    </div>
  </div>
  {#if menu}
    <RowMenu x={menu.x} y={menu.y} items={menu.items} title={menu.title} onClose={closeMenu} />
  {/if}
</div>

<style>
  /* Under the menus (10), over everything on the page. */
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 9;
    display: flex;
    justify-content: center;
    align-items: flex-start;
    padding: var(--palette-top) var(--space-6) var(--space-6);
    background: var(--color-overlay);
    backdrop-filter: var(--overlay-filter);
  }
  .palette {
    width: var(--palette-width);
    max-width: 100%;
    max-height: var(--palette-height);
    display: flex;
    flex-direction: column;
    background: var(--color-float);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-float);
    overflow: hidden;
  }
  .box {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: 0 var(--space-5);
    border-bottom: var(--border-width) solid var(--color-border-strong);
    color: var(--color-text-tertiary);
  }
  input {
    flex: 1;
    min-width: 0;
    height: var(--palette-input-height);
    border: none;
    outline: none;
    background: transparent;
    color: var(--color-text);
    font-size: var(--font-size-lg);
    user-select: text;
  }
  input::placeholder {
    color: var(--color-text-tertiary);
  }
  .list {
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-2);
  }
  .heading {
    display: flex;
    justify-content: space-between;
    padding: var(--space-4) var(--space-4) var(--space-2);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-bold);
    color: var(--color-text-tertiary);
  }
  .more {
    font-weight: var(--font-weight-regular);
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-2) var(--space-4);
    min-height: var(--row-height);
    border-radius: var(--radius-md);
    cursor: pointer;
  }
  .row[aria-selected="true"] {
    background: var(--color-surface-active);
  }
  .art {
    flex: none;
    width: var(--art-xs);
    height: var(--art-xs);
    display: grid;
    place-items: center;
    color: var(--color-text-secondary);
  }
  .words {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .name,
  .sub {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sub {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  kbd {
    flex: none;
    padding: 0 var(--space-2);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-sm);
    font: inherit;
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
  }
  /* The look of Switch.svelte; the whole row is the control. */
  .switch {
    position: relative;
    flex: none;
    width: var(--switch-width);
    height: var(--switch-height);
    border-radius: var(--radius-pill);
    background: var(--color-surface-hover);
    border: var(--border-width) solid var(--color-border-strong);
  }
  .knob {
    position: absolute;
    top: var(--space-1);
    left: var(--space-1);
    width: calc(var(--switch-height) - var(--space-1) * 2 - var(--border-width) * 2);
    height: calc(var(--switch-height) - var(--space-1) * 2 - var(--border-width) * 2);
    border-radius: var(--radius-pill);
    background: var(--color-text-secondary);
  }
  .switch.on {
    background: var(--color-primary-bg);
    border-color: var(--color-primary-bg);
  }
  .switch.on .knob {
    background: var(--color-primary-text);
    transform: translateX(calc(var(--switch-width) - var(--switch-height)));
  }
  .none {
    margin: 0;
    padding: var(--space-6);
    text-align: center;
    color: var(--color-text-tertiary);
  }
  .hints {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-5);
    padding: var(--space-3) var(--space-5);
    border-top: var(--border-width) solid var(--color-border-strong);
    font-size: var(--font-size-xs);
    color: var(--color-text-tertiary);
  }
  .hints span {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .hints .close {
    margin-left: auto;
  }
</style>
