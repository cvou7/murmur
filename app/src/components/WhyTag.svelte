<script lang="ts">
  // Why a song was suggested, where there's no room for a column of its own:
  // a small tag, so it can't be taken for a second artist line.
  import Icon from "./Icon.svelte";
  import ReasonText from "./ReasonText.svelte";

  let { reason, onArtist }: { reason: string; onArtist: (name: string) => void } = $props();
</script>

<span class="why" title={reason}><Icon name="discover" size="sm" /><span><ReasonText {reason} {onArtist} /></span></span>

<style>
  .why {
    display: inline-flex;
    align-items: center;
    align-self: flex-start;
    gap: var(--space-2);
    max-width: 100%;
    margin-top: var(--space-1);
    padding: 0 var(--space-2);
    border-radius: var(--radius-sm);
    background: var(--color-surface-raised);
    color: var(--color-text-tertiary);
    font-size: var(--font-size-xs);
  }
  .why span {
    min-width: 0;
  }
</style>
