<script lang="ts">
  // Asks before something that can't be undone (deleting a playlist), or
  // that starts a lot of work (downloading many songs: tone "primary").
  import { onMount } from "svelte";

  let {
    title,
    note,
    confirm,
    cancel = "Cancel",
    onAnswer,
    tone = "danger",
    other,
  }: {
    title: string;
    note: string;
    confirm: string;
    cancel?: string;
    onAnswer: (yes: boolean) => void;
    tone?: "danger" | "primary";
    /** A second, less common choice, set apart from the others. */
    other?: { label: string; run: () => void };
  } = $props();
  let dialog: HTMLDivElement | undefined = $state();

  onMount(() => {
    // The safe choice has focus, so Enter never deletes by accident.
    dialog?.querySelector<HTMLButtonElement>("button.cancel")?.focus();
  });
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === "Escape") onAnswer(false);
  }}
/>

<div class="backdrop">
  <div class="dialog" role="alertdialog" aria-modal="true" aria-labelledby="confirm-title" bind:this={dialog}>
    <h2 id="confirm-title">{title}</h2>
    <p class="note">{note}</p>
    <div class="buttons">
      {#if other}<button class="ghost other" onclick={other.run}>{other.label}</button>{/if}
      <button class="ghost cancel" onclick={() => onAnswer(false)}>{cancel}</button>
      <button class={tone} onclick={() => onAnswer(true)}>{confirm}</button>
    </div>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 20;
    display: grid;
    place-items: center;
    background: var(--color-overlay);
    backdrop-filter: var(--overlay-filter);
  }
  .dialog {
    width: var(--dialog-width);
    max-width: calc(100% - var(--space-8));
    padding: var(--space-6);
    background: var(--color-float);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-float);
  }
  h2 {
    margin: 0 0 var(--space-4);
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
    line-height: var(--line-height-tight);
    overflow-wrap: anywhere;
  }
  .note {
    margin: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    flex-wrap: wrap;
    gap: var(--space-3);
    margin-top: var(--space-6);
  }
  button {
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
  .other {
    margin-right: auto;
    color: var(--color-danger);
  }
  .primary {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .primary:hover {
    background: var(--color-primary-bg-hover);
  }
  .danger {
    background: var(--color-danger);
    color: var(--color-primary-text);
  }
  .danger:hover {
    background: var(--color-danger-hover);
  }
</style>
