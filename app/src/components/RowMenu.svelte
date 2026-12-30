<script lang="ts" module>
  import { copyPicture, pictureAt, savePicture, type Picture } from "../lib/pictures";
  import type { MenuIconName } from "../lib/menuicons";

  /** One entry in a menu: something to do, or a list that opens beside it. */
  export interface MenuItem {
    label: string;
    /** Its icon, when the label alone doesn't say (lib/menuicons has the rest). */
    icon?: MenuIconName;
    /** Says in plain words what it does, on hover. */
    hint?: string;
    /** Stays open after it's chosen, to change several (a column list). */
    stay?: boolean;
    run?: () => void;
    /** A list that opens beside this item (playlists to pick from). */
    items?: MenuEntry[];
    /** A set to choose from, drawn in this item's place as one row of icons,
     * each saying its name on hover. The item's label names the set. */
    row?: (MenuItem & { icon: MenuIconName })[];
    /** An on/off item: shown with the switch, on or off. */
    on?: boolean;
    /** One of a set to choose from: the chosen one has a check mark. */
    checked?: boolean;
    /** A checkbox before the label (a playlist that has the song or not).
     * Asked when drawn, as it may be looked up after the menu opens. */
    box?: () => Tick;
  }

  export interface Tick {
    /** "some": part of a selection, drawn as a dash. */
    state: "on" | "off" | "some";
    /** Words at the item's end ("1 of 3"). */
    text: string | null;
  }

  /** How many lists of checkboxes are on screen. */
  export const checklists = $state({ open: 0 });

  /** A thin line between groups of items. */
  export const divider = { divider: true } as const;
  export type MenuEntry = MenuItem | typeof divider;

  /** `entries` with "Save image" and "Copy image" under "More". */
  export function withPicture(entries: MenuEntry[], picture: Picture, failed: (e: unknown) => void): MenuEntry[] {
    const added: MenuItem[] = [
      { label: "Save image", run: () => void savePicture(picture).catch(failed) },
      { label: "Copy image", run: () => void copyPicture(picture).catch(failed) },
    ];
    const has = entries.some((e) => !isDivider(e) && e.label === "More" && e.items);
    if (!has) return [...entries, divider, { label: "More", items: added }];
    return entries.map((e) => (!isDivider(e) && e.label === "More" && e.items ? { ...e, items: [...e.items, divider, ...added] } : e));
  }

  export const isDivider = (e: MenuEntry): e is typeof divider => "divider" in e;

  /** Drops dividers at the ends and doubled ones, so groups that came out
   * empty leave no trace. */
  export function tidy(entries: readonly MenuEntry[]): MenuEntry[] {
    const out: MenuEntry[] = [];
    for (const e of entries) {
      if (isDivider(e) && (out.length === 0 || isDivider(out[out.length - 1]))) continue;
      out.push(e);
    }
    while (out.length && isDivider(out[out.length - 1])) out.pop();
    return out;
  }

  // What was last clicked: a menu that opens takes it as the button it came
  // from, so clicking that button again closes the menu instead of closing
  // and reopening it. A right-click menu has no such button.
  let lastPressed: Element | null = null;
  // The picture a right-click was on: its menu offers to save or copy it.
  let lastPicture: Picture | null = null;
  if (typeof window !== "undefined") {
    window.addEventListener(
      "click",
      (e) => {
        lastPressed = (e.target as Element | null)?.closest?.("button, [role='button']") ?? null;
        lastPicture = null;
      },
      true,
    );
    window.addEventListener(
      "contextmenu",
      (e) => {
        lastPressed = null;
        lastPicture = pictureAt(e.target);
      },
      true,
    );
  }

  /** Keeps the click that follows this press from reaching the opener. */
  function swallowClick(opener: Element) {
    const eat = (e: Event) => {
      done();
      if (!opener.contains(e.target as Node)) return;
      e.preventDefault();
      e.stopPropagation();
    };
    // A press dragged away never becomes a click: stop waiting for one.
    const up = () => setTimeout(done);
    const done = () => {
      window.removeEventListener("click", eat, true);
      window.removeEventListener("pointerup", up, true);
    };
    window.addEventListener("click", eat, true);
    window.addEventListener("pointerup", up, true);
  }
</script>

<script lang="ts">
  // A menu for a song row, a playlist or the player: groups of items with
  // thin lines between them, lists that open beside an item, and a small
  // title when it acts on a selection.
  // Opens at the pointer, keeps itself in the window, and closes on any
  // click elsewhere, Escape, scrolling or leaving the window. Arrow keys,
  // Home/End, Enter and a first letter move around it.
  import MenuPanel from "./MenuPanel.svelte";

  let {
    x,
    y,
    items,
    title = null,
    keepFocus = false,
    onClose,
  }: {
    x: number;
    y: number;
    items: MenuEntry[];
    title?: string | null;
    /** The focus stays where it is (a text box's menu, opened by the mouse). */
    keepFocus?: boolean;
    onClose: () => void;
  } = $props();

  let root: HTMLDivElement | undefined = $state();
  const opener = lastPressed;
  const picture = lastPicture;
  // Said by the guard, since the menu is gone by then.
  const failed = () => window.dispatchEvent(new CustomEvent("murmur-notice", { detail: "Couldn't save or copy that picture." }));
  const entries = $derived(picture ? withPicture(items, picture, failed) : items);

  /** Closed from the keyboard: the focus goes back to the button it came from. */
  function back() {
    onClose();
    if (opener instanceof HTMLElement && opener.isConnected) opener.focus({ preventScroll: true });
  }
</script>

<svelte:window
  onpointerdown={(e) => {
    const t = e.target as Node;
    if (root?.contains(t)) return;
    if (e.button === 0 && opener?.contains(t)) swallowClick(opener);
    onClose();
  }}
  onkeydown={(e) => {
    // Escape with the focus outside the menu (the menu handles its own).
    if (e.key === "Escape") onClose();
  }}
  onblur={onClose}
  onresize={onClose}
/>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="menu-root" bind:this={root} onmousedown={keepFocus ? (e) => e.preventDefault() : undefined}>
  <MenuPanel items={entries} {title} at={{ x, y }} focusOnOpen={!keepFocus} onPick={onClose} onBack={back} />
</div>

<style>
  /* The menu floats (fixed) wherever it's opened; its holder takes no room,
     so opening it inside a grid of cards doesn't push the next card along. */
  .menu-root {
    display: contents;
  }
</style>
