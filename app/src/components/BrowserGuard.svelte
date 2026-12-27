<script lang="ts">
  // The web view behaves like an app: its own right-click
  // menu (Reload, Save as, Print, Inspect) never shows, and its browser
  // shortcuts do nothing. A text box or selected text gets a small menu of
  // Murmur's own; anything else with no menu of its own does nothing.
  import { isTauri } from "@tauri-apps/api/core";
  import { boxMenu, selectionMenu, textBox } from "../lib/textedit";
  import { browserKey } from "../lib/browserkeys";
  import RowMenu, { type MenuEntry } from "./RowMenu.svelte";
  import Toast from "./Toast.svelte";

  let menu = $state<{ x: number; y: number; items: MenuEntry[]; keyboard: boolean } | null>(null);
  let problem = $state<string | null>(null);

  $effect(() => {
    const say = (e: Event) => (problem = (e as CustomEvent<string>).detail);
    window.addEventListener("murmur-notice", say);
    return () => window.removeEventListener("murmur-notice", say);
  });

  function oncontextmenu(e: MouseEvent) {
    // Something with its own menu has taken it.
    if (e.defaultPrevented) return;
    e.preventDefault();
    const box = textBox(e.target);
    const items = box ? boxMenu(box, () => (problem = "Couldn't paste from the clipboard.")) : selectionMenu(e.target);
    if (items.length) menu = { x: e.clientX, y: e.clientY, items, keyboard: e.button !== 2 };
  }
</script>

<svelte:window
  {oncontextmenu}
  onkeydown={(e) => {
    // In a dev build, reloading stays.
    if (browserKey(e, isTauri() && !import.meta.env.DEV)) e.preventDefault();
  }}
/>

{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} keepFocus={!menu.keyboard} onClose={() => (menu = null)} />
{/if}
{#if problem}
  <Toast text={problem} onDone={() => (problem = null)} />
{/if}
