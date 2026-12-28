<script lang="ts">
  // Reuploads whose names are only read from their own title:
  // every old and new name in one list, to go through before any is used.
  // Each can be left out; the rest are applied together, with one Undo.
  import { onMount, untrack } from "svelte";
  import type { Troubled } from "../lib/resolve.svelte";
  import Cover from "./Cover.svelte";
  import Switch from "./Switch.svelte";

  let {
    songs,
    onApply,
    onClose,
  }: {
    songs: Troubled[];
    onApply: (songs: Troubled[]) => void;
    onClose: () => void;
  } = $props();

  // As it was when opened: nothing moves or joins while it's being read.
  const list = untrack(() => $state.snapshot(songs) as Troubled[]);
  let left = $state<number[]>([]);
  const taken = $derived(list.filter((t) => !left.includes(t.track_id)));
  let dialog: HTMLDivElement | undefined = $state();

  onMount(() => {
    // The safe choice has focus, so Enter never applies an unread list.
    dialog?.querySelector<HTMLButtonElement>("button.cancel")?.focus();
  });

  function take(id: number, on: boolean) {
    left = on ? left.filter((x) => x !== id) : [...left, id];
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === "Escape") onClose();
  }}
/>

<div class="backdrop" role="presentation" onclick={(e) => e.target === e.currentTarget && onClose()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="names-title" bind:this={dialog}>
    <header>
      <div>
        <h2 id="names-title">{list.length} name fixes to check</h2>
        <p class="note">Read from the songs’ own titles, not confirmed by a catalog. Turn off any that are wrong.</p>
      </div>
      <button class="text-button" onclick={() => (left = taken.length ? list.map((t) => t.track_id) : [])}>
        {taken.length ? "Turn all off" : "Turn all on"}
      </button>
    </header>
    <ul>
      {#each list as t (t.track_id)}
        {@const c = t.choices[0].candidate}
        {@const on = !left.includes(t.track_id)}
        <li class:off={!on}>
          <Cover trackId={t.track_id} size="xs" />
          <div class="names">
            <div class="before">{t.title} · {t.artist ?? "No artist"}</div>
            <div class="after"><span class="arrow" aria-label="becomes">→</span> {c.title}<span class="by">{` · ${c.artists.join(", ")}`}</span></div>
          </div>
          <Switch checked={on} onchange={(v) => take(t.track_id, v)} title={`Apply the name fix for ${c.title}`} />
        </li>
      {/each}
    </ul>
    <div class="buttons">
      <button class="ghost cancel" onclick={onClose}>Cancel</button>
      <button class="primary" disabled={!taken.length} onclick={() => onApply(taken)}>Apply {taken.length} {taken.length === 1 ? "fix" : "fixes"}</button>
    </div>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 20;
    display: grid;
    /* The row is the window's height, however long the list: so the dialog
       stays inside it and the list scrolls. */
    grid-template-rows: minmax(0, 1fr);
    place-items: center;
    background: var(--color-overlay);
    backdrop-filter: var(--overlay-filter);
  }
  .dialog {
    display: flex;
    flex-direction: column;
    width: min(var(--lookup-width), calc(100% - var(--space-8)));
    max-height: calc(100% - var(--space-8));
    padding: var(--space-6);
    background: var(--color-float);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-float);
  }
  header {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: var(--space-4);
  }
  h2 {
    margin: 0;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .note {
    margin: var(--space-1) 0 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  /* Only the list scrolls: Apply is always in sight. */
  ul {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    list-style: none;
    margin: var(--space-4) 0 0;
    padding: 0 var(--space-3) 0 0;
  }
  li {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-3) 0;
  }
  li + li {
    border-top: var(--border-width) solid var(--color-border);
  }
  .names {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .before {
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  .after {
    font-weight: var(--font-weight-medium);
  }
  .arrow {
    color: var(--color-text-tertiary);
  }
  .by {
    color: var(--color-text-secondary);
    font-weight: var(--font-weight-regular);
  }
  .off .names {
    opacity: 0.5;
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-3);
    margin-top: var(--space-5);
  }
  .ghost,
  .primary {
    height: var(--button-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    font-weight: var(--font-weight-bold);
    transition: background var(--duration-fast) var(--ease);
  }
  .ghost {
    background: transparent;
    color: var(--color-text);
  }
  .ghost:hover {
    background: var(--color-surface-hover);
  }
  .primary {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .primary:hover:not(:disabled) {
    background: var(--color-primary-bg-hover);
  }
  .primary:disabled {
    opacity: 0.5;
  }
  .text-button {
    flex: none;
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-secondary);
    font: inherit;
    font-size: var(--font-size-sm);
    cursor: pointer;
  }
  .text-button:hover {
    color: var(--color-text);
    text-decoration: underline;
  }
</style>
