<script lang="ts">
  // Picks a stretch of History to delete, with the plays in it. Deleting
  // everything asks once more.
  import { onMount } from "svelte";
  import { span, type Stretch } from "../lib/history";
  import type { WhichHistory } from "../lib/types";
  import ConfirmDialog from "./ConfirmDialog.svelte";

  let { onDelete, onClose }: { onDelete: (which: WhichHistory) => void; onClose: () => void } = $props();

  const CHOICES: { kind: Stretch; label: string }[] = [
    { kind: "hour", label: "Last hour" },
    { kind: "today", label: "Today" },
    { kind: "days", label: "Chosen days" },
    { kind: "all", label: "Everything" },
  ];
  const pad = (n: number) => String(n).padStart(2, "0");
  const now = new Date();
  const today = `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;

  let kind = $state<Stretch>("hour");
  let first = $state(today);
  let last = $state(today);
  let sure = $state(false);
  let dialog: HTMLDivElement | undefined = $state();

  const which = $derived(span(kind, first, last));
  const note =
    "They leave History, play counts and Stats. Nothing is deleted on Last.fm or ListenBrainz, and a new import won't bring them back.";

  function go() {
    if (!which) return;
    if (which === "all") sure = true;
    else onDelete(which);
  }

  onMount(() => dialog?.querySelector<HTMLButtonElement>("button.cancel")?.focus());
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === "Escape" && !sure) onClose();
  }}
/>

{#if sure}
  <ConfirmDialog
    title="Delete all of History?"
    note={`${note} You can undo this until you close Murmur.`}
    confirm="Delete everything"
    onAnswer={(yes) => (yes ? onDelete("all") : onClose())}
  />
{:else}
  <div class="backdrop">
    <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="delete-history-title" bind:this={dialog}>
      <h2 id="delete-history-title">Delete history</h2>
      <div class="pills" role="group" aria-label="What to delete">
        {#each CHOICES as c (c.kind)}
          <button class="pill" class:active={kind === c.kind} aria-pressed={kind === c.kind} onclick={() => (kind = c.kind)}>{c.label}</button>
        {/each}
      </div>
      {#if kind === "days"}
        <div class="days">
          <input type="date" aria-label="First day" bind:value={first} max={last || today} />
          <span>to</span>
          <input type="date" aria-label="Last day" bind:value={last} min={first} max={today} />
        </div>
      {/if}
      <p class="note">{note}</p>
      <div class="buttons">
        <button class="ghost cancel" onclick={onClose}>Cancel</button>
        <button class="danger" disabled={!which} onclick={go}>{kind === "all" ? "Delete everything…" : "Delete"}</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 20;
    display: grid;
    place-items: center;
    background: var(--color-overlay);
  }
  .dialog {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--space-5);
    width: var(--dialog-width);
    max-width: calc(100% - var(--space-8));
    padding: var(--space-6);
    background: var(--color-surface-raised);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-float);
  }
  h2 {
    margin: 0;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
    line-height: var(--line-height-tight);
  }
  .pills,
  .days,
  .buttons {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-3);
  }
  .days span,
  .note {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .note {
    margin: 0;
  }
  input {
    height: var(--button-height);
    padding: 0 var(--space-4);
    background: var(--color-surface);
    color: var(--color-text);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    font: inherit;
    color-scheme: dark;
  }
  .buttons {
    align-self: stretch;
    justify-content: flex-end;
  }
  button {
    height: var(--button-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    font-weight: var(--font-weight-bold);
    transition: background var(--duration-fast) var(--ease);
  }
  .pill {
    padding: 0 var(--space-4);
    background: var(--color-surface-hover);
    color: var(--color-text);
    font-size: var(--font-size-sm);
  }
  .pill.active {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .ghost {
    background: transparent;
    color: var(--color-text);
  }
  .ghost:hover {
    background: var(--color-surface-hover);
  }
  .danger {
    background: var(--color-danger);
    color: var(--color-primary-text);
  }
  .danger:hover {
    background: var(--color-danger-hover);
  }
  .danger:disabled {
    opacity: 0.5;
  }
</style>
