<script lang="ts">
  // An update's download: how far it is, then that it's being installed.
  import type { UpdateProgress } from "../lib/updates";

  let { progress }: { progress: UpdateProgress } = $props();

  const share = $derived(progress.done ? 1 : progress.total ? Math.min(1, progress.downloaded / progress.total) : null);
  const text = $derived(
    progress.done
      ? "Installing…"
      : share != null
        ? `Downloading… ${Math.floor(share * 100)}%`
        : `Downloading… ${Math.floor(progress.downloaded / 1_000_000)} MB`,
  );
</script>

<div class="download">
  <p>{text}</p>
  {#if share != null}
    <div class="track" role="progressbar" aria-label="Update download" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.floor(share * 100)}>
      <div class="fill" style="width: {share * 100}%"></div>
    </div>
  {/if}
</div>

<style>
  .download {
    margin-top: var(--space-3);
  }
  p {
    margin: 0 0 var(--space-2);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .track {
    height: var(--space-2);
    overflow: hidden;
    border-radius: var(--radius-pill);
    background: var(--color-surface-hover);
  }
  .fill {
    height: 100%;
    background: var(--color-primary-bg);
  }
</style>
