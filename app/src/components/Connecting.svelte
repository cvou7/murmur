<script lang="ts">
  let { error, onRetry }: { error: string | null; onRetry: () => void } = $props();
</script>

<div class="wrap">
  {#if error}
    <div class="box" role="alert">
      <h1>Murmur can't reach its backend</h1>
      <p class="reason">{error}</p>
      <button class="primary" onclick={onRetry}>Retry</button>
    </div>
  {:else}
    <p class="waiting" aria-live="polite">Starting Murmur…</p>
  {/if}
</div>

<style>
  .wrap {
    flex: 1;
    display: grid;
    place-items: center;
    padding: var(--space-7);
  }
  .box {
    max-width: var(--content-max);
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--space-4);
  }
  h1 {
    margin: 0;
    font-size: var(--font-size-xl);
    font-weight: var(--font-weight-heavy);
  }
  .reason {
    margin: 0;
    color: var(--color-text-secondary);
    white-space: pre-wrap;
    user-select: text;
  }
  .waiting {
    color: var(--color-text-tertiary);
  }
  .primary {
    height: var(--button-height);
    padding: 0 var(--space-6);
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
    font-weight: var(--font-weight-bold);
  }
  .primary:hover {
    background: var(--color-primary-bg-hover);
  }
</style>
