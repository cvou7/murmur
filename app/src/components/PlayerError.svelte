<script lang="ts">
  // The card that says why a song didn't play: a short
  // sentence, a plain reason, Retry and Skip, and what the player really said
  // tucked behind Details. It stays until dismissed or the player moves on.
  import Icon from "./Icon.svelte";
  import { friendlyError } from "../lib/playerror";

  let {
    error,
    below = 0,
    onRetry,
    onSkip,
    onDismiss,
  }: { error: string; /** Pixels under the panels it stays clear of. */ below?: number; onRetry: () => void; onSkip: () => void; onDismiss: () => void } = $props();

  const f = $derived(friendlyError(error));
  let details = $state(false);
</script>

<div class="card" role="alert" style:--below={`${below}px`}>
  <div class="text">
    <strong>{f.title}</strong>
    {#if f.reason}<span class="reason">{f.reason}</span>{/if}
    {#if details && f.title !== f.raw}<code>{f.raw}</code>{/if}
  </div>
  <div class="actions">
    {#if f.retry}<button class="primary" onclick={onRetry}>Retry</button>{/if}
    <button onclick={onSkip}>Skip</button>
    {#if f.title !== f.raw}<button onclick={() => (details = !details)} aria-expanded={details}>Details</button>{/if}
    <button class="x" aria-label="Dismiss" onclick={onDismiss}><Icon name="close" size="sm" /></button>
  </div>
</div>

<style>
  .card {
    position: fixed;
    left: 50%;
    bottom: calc(var(--below) + var(--space-6));
    transform: translateX(-50%);
    z-index: 15;
    width: max-content;
    max-width: var(--dialog-width);
    display: flex;
    align-items: center;
    gap: var(--space-5);
    padding: var(--space-4) var(--space-5);
    background: var(--color-float);
    backdrop-filter: var(--float-filter);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-float);
    font-size: var(--font-size-sm);
  }
  .text {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
    user-select: text;
  }
  .reason {
    color: var(--color-text-secondary);
  }
  code {
    margin-top: var(--space-2);
    color: var(--color-text-tertiary);
    font-size: var(--font-size-xs);
    word-break: break-word;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    flex: none;
  }
  button {
    padding: var(--space-2) var(--space-4);
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-surface-active);
    color: var(--color-text);
  }
  button:hover {
    background: var(--color-surface-hover);
  }
  .primary {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .x {
    display: inline-flex;
    padding: var(--space-2) var(--space-3);
    background: transparent;
    color: var(--color-text-tertiary);
  }
</style>
