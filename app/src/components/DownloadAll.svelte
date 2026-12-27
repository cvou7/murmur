<script lang="ts">
  // Download all: a round download button beside Play and Shuffle
  // on a playlist or folder page, there only while some of its songs only
  // stream. Hovering says
  // how many it will download. It asks first, since it can start many.
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import Icon from "./Icon.svelte";

  let { count, onKeep }: { count: number; onKeep: () => void } = $props();
  let asking = $state(false);
  const label = $derived(count === 1 ? "Download 1 song" : `Download ${count.toLocaleString()} songs`);
</script>

{#if count > 0}
  <button class="round" title={label} aria-label={label} onclick={() => (asking = true)}>
    <Icon name="download" />
  </button>
{/if}
{#if asking}
  <ConfirmDialog
    title={count === 1 ? "Download 1 song?" : `Download ${count.toLocaleString()} songs?`}
    note="They're saved to your Murmur folder, so they keep playing even if they disappear online. You can follow them in Downloads."
    confirm={count === 1 ? "Download" : `Download ${count.toLocaleString()}`}
    tone="primary"
    onAnswer={(yes) => {
      asking = false;
      if (yes) onKeep();
    }}
  />
{/if}

<style>
  .round {
    width: var(--control-main);
    height: var(--control-main);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-secondary);
  }
  .round:hover {
    color: var(--color-text);
    background: var(--color-surface-hover);
  }
</style>
