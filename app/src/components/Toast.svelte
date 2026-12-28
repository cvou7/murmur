<script lang="ts">
  // One short message at the bottom, gone after a few seconds. An error said
  // in plain words keeps its technical text behind Details.
  import { rawOf } from "../lib/plainerror";

  let { text, below = 0, onDone, action, stay = false }: { text: string; /** Pixels under the panels it stays clear of. */ below?: number; onDone: () => void; action?: { label: string; run: () => void }; /** Stays until it's answered. */ stay?: boolean } = $props();

  const raw = $derived(rawOf(text));
  /** The text whose details are open: it stays until it's closed. */
  let opened = $state<string | null>(null);

  $effect(() => {
    void text;
    if (stay || opened === text) return;
    const t = setTimeout(onDone, 6000);
    return () => clearTimeout(t);
  });
</script>

<div class="toast" role="alert" style:--below={`${below}px`}>
  <span class="said">{text}{#if raw && opened === text}<code>{raw}</code>{/if}</span>
  {#if raw}
    <button class="action" onclick={() => (opened = opened === text ? null : text)} aria-expanded={opened === text}>Details</button>
    {#if opened === text}<button class="action" onclick={onDone}>Close</button>{/if}
  {/if}
  {#if action}<button class="action" onclick={action.run}>{action.label}</button>{/if}
</div>

<style>
  .toast {
    position: fixed;
    left: 50%;
    bottom: calc(var(--below) + var(--space-6));
    transform: translateX(-50%);
    z-index: 15;
    max-width: var(--dialog-width);
    padding: var(--space-3) var(--space-5);
    background: var(--color-float);
    backdrop-filter: var(--float-filter);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-float);
    font-size: var(--font-size-sm);
    user-select: text;
    display: flex;
    align-items: center;
    gap: var(--space-5);
  }
  code {
    display: block;
    margin-top: var(--space-2);
    color: var(--color-text-tertiary);
    font-size: var(--font-size-xs);
    word-break: break-word;
  }
  .action {
    flex: none;
    padding: 0;
    border: none;
    background: none;
    color: var(--accent, var(--color-accent-fallback));
    font: inherit;
    font-weight: var(--font-weight-bold);
  }
  .action:hover {
    text-decoration: underline;
  }
</style>
