<script lang="ts">
  // One level of a menu (RowMenu): its items, and the list one of them has
  // open beside it.
  import { onMount, tick, untrack } from "svelte";
  import { checklists, isDivider, tidy, type MenuEntry, type MenuItem } from "./RowMenu.svelte";
  import MenuPanel from "./MenuPanel.svelte";
  import Icon from "./Icon.svelte";
  import { menuIcon } from "../lib/menuicons";

  /** How long the pointer rests on an item before its list opens or closes. */
  const HOVER_MS = 140;

  let {
    items,
    title = null,
    at,
    depth = 0,
    focusOnOpen = true,
    onPick,
    onBack,
    onHold,
  }: {
    items: MenuEntry[];
    title?: string | null;
    /** A point for the top menu; the item's box for a list opened beside it. */
    at: { x: number; y: number } | DOMRect;
    depth?: number;
    /** Opened by the keyboard (or a click): focus goes into it. */
    focusOnOpen?: boolean;
    /** An item was chosen: the whole menu closes. */
    onPick: () => void;
    /** Left or Escape: this level closes (the top one closes the menu). */
    onBack: () => void;
    /** The pointer reached this list: the level above keeps it open. */
    onHold?: () => void;
  } = $props();

  let panel: HTMLDivElement | undefined = $state();
  let list: HTMLDivElement | undefined = $state();
  let left = $state(0);
  let top = $state(0);
  let placed = $state(false);

  /** The item whose list is open, its box, and whether it has the focus. */
  let open = $state.raw<{ item: MenuItem; rect: DOMRect; focus: boolean } | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;

  const shown = $derived(tidy(items));

  // While boxes are being ticked, the "Added to…" note waits (Shell).
  const boxes = $derived(shown.some((e) => !isDivider(e) && e.box));
  $effect(() => {
    if (!boxes) return;
    untrack(() => checklists.open++);
    return () => void checklists.open--;
  });
  /** Only choices from a set (a check mark on one): the compact look. */
  const choices = $derived(shown.length > 0 && shown.every((e) => isDivider(e) || e.row || e.checked !== undefined));

  function buttons(): HTMLButtonElement[] {
    return list ? [...list.querySelectorAll<HTMLButtonElement>(":scope > button, :scope > .icons > button")] : [];
  }

  async function place() {
    // Read now: a menu closed before it's placed has no point to read any more.
    const where = at;
    await tick();
    if (!panel) return;
    const r = panel.getBoundingClientRect();
    const w = window.innerWidth;
    const h = window.innerHeight;
    if ("width" in where) {
      // Beside the item: to the right, or to the left when there's no room.
      const rightSide = where.right - 2;
      left = rightSide + r.width <= w ? rightSide : Math.max(0, where.left - r.width + 2);
      top = Math.max(0, Math.min(where.top - 6, h - r.height));
    } else {
      left = Math.max(0, Math.min(where.x, w - r.width));
      top = Math.max(0, Math.min(where.y, h - r.height));
    }
    placed = true;
  }

  // Opened by hovering, then entered with the keyboard: focus moves in.
  let focused = false;
  $effect(() => {
    if (!placed || !focusOnOpen || focused) return;
    focused = true;
    buttons()[0]?.focus({ preventScroll: true });
  });

  onMount(() => {
    place();
    return () => clearTimeout(timer);
  });

  function openSub(item: MenuItem, el: HTMLElement, focus: boolean) {
    clearTimeout(timer);
    if (open?.item === item) {
      if (focus) open = { ...open, focus: true };
      return;
    }
    open = { item, rect: el.getBoundingClientRect(), focus };
  }

  function closeSub(refocus: boolean) {
    const was = open?.item;
    open = null;
    if (refocus && was) {
      const i = shown.indexOf(was);
      const b = list?.querySelector<HTMLButtonElement>(`:scope > button[data-i="${i}"]`);
      b?.focus({ preventScroll: true });
    }
  }

  function pick(item: MenuItem, e: MouseEvent) {
    if (item.items) {
      // A click (or Enter) opens the list with the focus in it.
      openSub(item, e.currentTarget as HTMLElement, true);
      return;
    }
    if (!item.stay) onPick();
    item.run?.();
  }

  function hover(item: MenuItem, el: HTMLElement) {
    clearTimeout(timer);
    if (open?.item === item) return;
    timer = setTimeout(() => {
      if (item.items) openSub(item, el, false);
      else open = null;
    }, HOVER_MS);
  }

  function move(by: number | "first" | "last") {
    const all = buttons();
    if (!all.length) return;
    const at = all.indexOf(document.activeElement as HTMLButtonElement);
    let i: number;
    if (by === "first") i = 0;
    else if (by === "last") i = all.length - 1;
    else if (at < 0) i = by > 0 ? 0 : all.length - 1;
    else i = (at + by + all.length) % all.length;
    all[i].focus({ preventScroll: false });
  }

  function keydown(e: KeyboardEvent) {
    // A key meant for the list open beside this one is handled there.
    if (open?.focus && !panel?.querySelector(":scope > .items")?.contains(e.target as Node)) return;
    let handled = true;
    switch (e.key) {
      case "ArrowDown":
        move(1);
        break;
      case "ArrowUp":
        move(-1);
        break;
      case "Home":
        move("first");
        break;
      case "End":
        move("last");
        break;
      case "ArrowRight": {
        const b = document.activeElement as HTMLButtonElement | null;
        const i = Number(b?.dataset.i);
        const item = shown[i];
        if (b && item && !isDivider(item) && item.items) openSub(item, b, true);
        break;
      }
      case "ArrowLeft":
        if (depth > 0) onBack();
        break;
      case "Escape":
        onBack();
        break;
      case "Tab":
        // Focus stays in the menu.
        move(e.shiftKey ? -1 : 1);
        break;
      default:
        handled = false;
        // A letter jumps to the next item that starts with it.
        if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
          const all = buttons();
          const at = all.indexOf(document.activeElement as HTMLButtonElement);
          const key = e.key.toLowerCase();
          for (let n = 1; n <= all.length; n++) {
            const b = all[(at + n) % all.length];
            if (b.textContent?.trim().toLowerCase().startsWith(key)) {
              b.focus();
              handled = true;
              break;
            }
          }
        }
    }
    if (handled) {
      e.preventDefault();
      e.stopPropagation();
    }
  }
</script>

<div
  class="menu"
  class:choices
  class:placed
  role="menu"
  tabindex="-1"
  bind:this={panel}
  style:left={`${left}px`}
  style:top={`${top}px`}
  onkeydown={keydown}
  onpointerenter={() => onHold?.()}
>
  {#if title}<div class="title">{title}</div>{/if}
  <div class="items" bind:this={list}>
    {#each shown as entry, i (i)}
      {#if isDivider(entry)}
        <div class="divider" role="separator"></div>
      {:else if entry.row}
        <div class="icons" role="group" aria-label={entry.label}>
          {#each entry.row as choice (choice.label)}
            <button
              role="menuitemradio"
              aria-checked={choice.checked}
              aria-label={choice.label}
              title={choice.label}
              class:on={choice.checked}
              onclick={(e) => pick(choice, e)}
              onpointerenter={(e) => hover(choice, e.currentTarget)}><Icon name={choice.icon} size="sm" /></button
            >
          {/each}
        </div>
      {:else}
        {@const tick = entry.box?.()}
        <button
          role={tick || entry.on !== undefined ? "menuitemcheckbox" : entry.checked !== undefined ? "menuitemradio" : "menuitem"}
          aria-checked={tick ? (tick.state === "some" ? "mixed" : tick.state === "on") : (entry.on ?? entry.checked)}
          data-i={i}
          title={entry.hint}
          class:has-sub={entry.items}
          class:open={open?.item === entry}
          aria-haspopup={entry.items ? "menu" : undefined}
          aria-expanded={entry.items ? open?.item === entry : undefined}
          onclick={(e) => pick(entry, e)}
          onpointerenter={(e) => hover(entry, e.currentTarget)}
          >{#if tick}<span class="box {tick.state}" aria-hidden="true">{#if tick.state === "on"}<Icon name="check" size="sm" />{/if}</span>{:else if entry.checked !== undefined && !choices}<span class="mark" aria-hidden="true">{#if entry.checked}<Icon name="check" size="sm" />{/if}</span>{:else if entry.checked !== undefined}{:else}{@const icon = entry.icon ?? menuIcon(entry.label)}{#if icon}<span class="mark" aria-hidden="true"><Icon name={icon} size="sm" /></span>{/if}{/if}<span class="label">{entry.label}</span>{#if tick?.text}<span class="part" aria-hidden="true">{tick.text}</span>{/if}{#if choices}<span class="mark tick" aria-hidden="true">{#if entry.checked}<Icon name="check" size="sm" />{/if}</span>{/if}{#if entry.items}<span class="chev"><Icon name="forward" size="sm" /></span>{/if}{#if entry.on !== undefined}<span
              class="switch"
              class:on={entry.on}
              aria-hidden="true"><span class="knob"></span></span
            >{/if}</button
        >
      {/if}
    {/each}
  </div>
  {#if open}
    {#key open.item}
      <MenuPanel
        items={open.item.items ?? []}
        at={open.rect}
        depth={depth + 1}
        focusOnOpen={open.focus}
        {onPick}
        onBack={() => closeSub(true)}
        onHold={() => clearTimeout(timer)}
      />
    {/key}
  {/if}
</div>

<style>
  .menu {
    position: fixed;
    z-index: 10;
    min-width: var(--menu-width);
    max-width: var(--dialog-width);
    padding: var(--space-2);
    background: transparent;
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-float);
    outline: none;
    visibility: hidden;
  }
  /* The fill is a layer behind: a blur on the menu itself would pin the
     lists that open beside it to the menu. */
  .menu::before {
    content: "";
    position: absolute;
    inset: 0;
    z-index: -1;
    border-radius: inherit;
    background: var(--color-float);
    backdrop-filter: var(--float-filter);
  }
  .menu.placed {
    visibility: visible;
  }
  .title {
    padding: var(--space-2) var(--space-4) var(--space-3);
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  .tick {
    justify-content: flex-end;
  }
  /* Every menu shows in full: it only scrolls when the window itself is too
     short to hold it. */
  .items {
    max-height: var(--menu-fit-height);
    overflow-y: auto;
  }
  .divider {
    height: var(--border-width);
    margin: var(--space-2) var(--space-3);
    background: var(--color-border);
  }
  button {
    width: 100%;
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-2) var(--space-4);
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    text-align: left;
  }
  .icons {
    display: flex;
    gap: var(--space-2);
    padding: 0 var(--space-2);
  }
  .icons button {
    flex: 1;
    justify-content: center;
    height: var(--control-size);
    padding: 0;
    color: var(--color-text-secondary);
  }
  .icons button.on {
    background: var(--color-surface-active);
    color: var(--color-text);
  }
  .label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* "1 of 3", at the end of a playlist that has part of a selection. */
  .part {
    flex: none;
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  /* A playlist's checkbox, in the icon's room. */
  .box :global(.icon) {
    /* Inside the border, so the tick sits in the middle. */
    width: 100%;
    height: 100%;
  }
  .box {
    display: grid;
    flex: none;
    place-items: center;
    box-sizing: border-box;
    width: var(--icon-sm);
    height: var(--icon-sm);
    border: var(--border-width) solid var(--color-text-tertiary);
    border-radius: var(--radius-sm);
  }
  .box.on,
  .box.some {
    background: var(--color-primary-bg);
    border-color: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .box.some::after {
    content: "";
    width: 50%;
    height: var(--space-1);
    background: var(--color-primary-text);
  }
  .chev {
    display: inline-flex;
    flex: none;
    color: var(--color-text-tertiary);
  }
  /* An item's icon, or the check mark of a set to choose from, in the same
     room so the labels line up. */
  .mark {
    display: inline-flex;
    flex: none;
    width: var(--icon-sm);
    color: var(--color-text-secondary);
  }
  /* The look of Switch.svelte, for an on/off menu item (a real checkbox
     can't sit inside a menu button). */
  .switch {
    position: relative;
    flex: none;
    width: var(--switch-width);
    height: var(--switch-height);
    border-radius: var(--radius-pill);
    background: var(--color-surface-active);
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
  button:hover,
  button:focus-visible,
  button.open {
    background: var(--color-surface-hover);
    outline: none;
  }
</style>
