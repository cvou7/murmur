<script lang="ts">
  // The first start of a new install: where the music is, where downloads go
  // and whether added songs download. Each part belongs to its module and is
  // left out when that module is off. Everything here can be changed later in
  // Settings.
  import Said from "./Said.svelte";
  import { onMount } from "svelte";
  import { isTauri } from "@tauri-apps/api/core";
  import { del, get, put } from "../lib/api";
  import { isOn } from "../lib/modules";
  import { offerTour } from "../lib/tour.svelte";
  import type { OnAdd } from "../lib/types";
  import RowMenu, { type MenuEntry } from "./RowMenu.svelte";

  let { modules, onChanged }: { modules: readonly string[]; onChanged: () => void } = $props();

  // Modules don't change while the app runs.
  // svelte-ignore state_referenced_locally
  const libraryOn = isOn(modules, "library");
  // svelte-ignore state_referenced_locally
  const downloadsOn = isOn(modules, "downloads");

  let open = $state(false);
  let folders = $state<string[] | null>(null);
  let downloadsTo = $state<string | null>(null);
  let typed = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);
  let changed = false;
  let dialog: HTMLDivElement | undefined = $state();

  const ON_ADD: { value: OnAdd; label: string }[] = [
    { value: "ask", label: "Ask every time" },
    { value: "always", label: "Always download" },
    { value: "never", label: "Never download" },
  ];
  let onAdd = $state<OnAdd>("ask");
  let menu = $state<{ x: number; y: number } | null>(null);
  const items = $derived<MenuEntry[]>(
    ON_ADD.map((o) => ({ label: o.label, checked: o.value === onAdd, run: () => void choose(o.value) })),
  );
  const current = $derived(ON_ADD.find((o) => o.value === onAdd)?.label ?? ON_ADD[0].label);

  const say = (e: unknown) => (error = e instanceof Error ? e.message : String(e));

  onMount(async () => {
    try {
      open = (await get<{ pending: boolean }>("/api/welcome")).pending === true;
    } catch {
      return; // the app works without it
    }
    if (!open) return;
    if (libraryOn) {
      get<{ folders: string[] }>("/api/library").then((l) => (folders = l.folders), say);
    }
    if (downloadsOn) {
      get<{ on_add: OnAdd }>("/api/downloads/settings").then((s) => (onAdd = s.on_add), say);
      get<{ modules: Record<string, { details?: { library_dir?: string } }> }>("/health").then(
        (h) => (downloadsTo = h.modules.downloads?.details?.library_dir ?? null),
        () => {},
      );
    }
  });

  $effect(() => dialog?.focus());

  async function save(list: string[]) {
    busy = true;
    try {
      // A folder taken off here was never wanted: its songs go out of sight too.
      const r = await put<{ folders: string[] }>("/api/library/folders", { folders: list, hide_removed: true });
      folders = r.folders;
      changed = true;
      typed = "";
      error = null;
    } catch (e) {
      say(e);
    } finally {
      busy = false;
    }
  }

  async function add() {
    if (!folders) return;
    let path = typed.trim();
    if (!path && isTauri()) {
      const picker = await import("@tauri-apps/plugin-dialog");
      const chosen = await picker.open({ title: "Add a music folder", directory: true });
      if (typeof chosen !== "string") return;
      path = chosen;
    }
    if (path) await save([...folders, path]);
  }

  async function choose(value: OnAdd) {
    const before = onAdd;
    onAdd = value;
    try {
      await put("/api/downloads/settings", { on_add: value });
    } catch (e) {
      onAdd = before;
      say(e);
    }
  }

  async function finish() {
    busy = true;
    try {
      await del("/api/welcome");
    } catch (e) {
      busy = false;
      return say(e);
    }
    open = false;
    // Changed folders reload the app, which then offers the tour itself.
    if (changed) onChanged();
    else void offerTour();
  }

  function pick(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.bottom };
  }

  // Keys stay in here: Space or an arrow must not drive the player behind it.
  function onKey(e: KeyboardEvent) {
    e.stopPropagation();
    if (e.key === "Escape") return void finish();
    if (e.key !== "Tab" || !dialog) return;
    const all = [...dialog.querySelectorAll<HTMLElement>("button:not(:disabled), input")];
    if (!all.length) return;
    const first = all[0];
    const last = all[all.length - 1];
    const at = document.activeElement;
    if (e.shiftKey && (at === first || at === dialog)) {
      e.preventDefault();
      last.focus();
    } else if (!e.shiftKey && at === last) {
      e.preventDefault();
      first.focus();
    }
  }
</script>

{#if open}
  <div class="backdrop">
    <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="welcome-title" tabindex="-1" bind:this={dialog} onkeydown={onKey}>
      <h1 id="welcome-title">Welcome to Murmur</h1>
      <p class="note">You can change any of this later in Settings.</p>

      {#if libraryOn}
        <section aria-labelledby="welcome-folders">
          <h2 id="welcome-folders">Your music</h2>
          <p class="note">Songs in these folders show up in Murmur. They're only read, never moved or changed.</p>
          {#if folders}
            <ul>
              {#each folders as f (f)}
                <li>
                  <span>{f}</span>
                  <button class="link" disabled={busy} aria-label={`Remove ${f}`} onclick={() => void save((folders ?? []).filter((x) => x !== f))}>Remove</button>
                </li>
              {/each}
            </ul>
            <div class="row">
              <input type="text" bind:value={typed} aria-label="Folder path" placeholder={isTauri() ? "Type a path, or press Add folder to pick one" : "Folder path"} spellcheck="false" onkeydown={(e) => e.key === "Enter" && add()} />
              <button class="ghost" disabled={busy} onclick={add}>Add folder</button>
            </div>
          {/if}
        </section>
      {/if}

      {#if downloadsOn}
        <section aria-labelledby="welcome-downloads">
          <h2 id="welcome-downloads">Downloads</h2>
          {#if downloadsTo}<p class="note">Songs you download are saved in {downloadsTo}.</p>{/if}
          <div class="row">
            <span>When you add a song to your library</span>
            <button class="ghost" aria-haspopup="menu" aria-label={`When you add a song: ${current}`} onclick={pick}>{current} <span aria-hidden="true">⌄</span></button>
          </div>
        </section>
      {/if}

      {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
      <div class="buttons">
        <button class="primary" disabled={busy} onclick={finish}>Start using Murmur</button>
      </div>
    </div>
    {#if menu}
      <RowMenu x={menu.x} y={menu.y} {items} onClose={() => (menu = null)} />
    {/if}
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: var(--titlebar-height) 0 0;
    z-index: 20;
    display: grid;
    place-items: center;
    background: var(--color-overlay);
    backdrop-filter: var(--overlay-filter);
  }
  .dialog {
    width: var(--welcome-width);
    max-width: calc(100% - var(--space-8));
    max-height: calc(100% - var(--space-8));
    overflow-y: auto;
    padding: var(--space-7);
    background: var(--color-float);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-float);
  }
  .dialog:focus {
    outline: none;
  }
  h1 {
    margin: 0 0 var(--space-3);
    font-size: var(--font-size-xl);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
  }
  h2 {
    margin: 0 0 var(--space-3);
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  section {
    margin-top: var(--space-7);
  }
  .note {
    margin: 0 0 var(--space-4);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
    overflow-wrap: anywhere;
  }
  ul {
    list-style: none;
    margin: 0 0 var(--space-4);
    padding: 0;
  }
  li,
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    font-size: var(--font-size-sm);
  }
  li {
    padding: var(--space-2) 0;
    overflow-wrap: anywhere;
  }
  input {
    flex: 1;
    min-width: 0;
    height: var(--button-height);
    padding: 0 var(--space-3);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    color: var(--color-text);
    font: inherit;
  }
  .ghost,
  .primary {
    flex: none;
    height: var(--button-height);
    padding: 0 var(--space-5);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: transparent;
    font-weight: var(--font-weight-medium);
  }
  .ghost:hover:not(:disabled) {
    background: var(--color-surface-hover);
  }
  .primary {
    border-color: var(--color-primary-bg);
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
    font-weight: var(--font-weight-bold);
  }
  .primary:hover:not(:disabled) {
    background: var(--color-primary-bg-hover);
  }
  .link {
    flex: none;
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-secondary);
  }
  .link:hover:not(:disabled) {
    color: var(--color-text);
    text-decoration: underline;
  }
  .error {
    margin: var(--space-4) 0 0;
    font-size: var(--font-size-sm);
    color: var(--color-warning);
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    margin-top: var(--space-7);
  }
</style>
