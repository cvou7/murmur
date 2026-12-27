<script lang="ts">
  // The line above a Discover list: what it's built from, whether it's still
  // looking, what went wrong, and a way to look again.
  import Said from "./Said.svelte";
  import Icon from "./Icon.svelte";
  import Loading from "./Loading.svelte";

  let {
    about,
    refreshing,
    error,
    onRefresh,
    label = "Refresh",
  }: {
    about: string;
    refreshing: boolean;
    error: string | null;
    onRefresh: () => void;
    label?: string;
  } = $props();
</script>

<div class="status">
  <p class="about">{about}</p>
  {#if refreshing}
    <Loading label="Looking" />
  {:else}
    <button class="again" onclick={onRefresh}><Icon name="retry" size="sm" />{label}</button>
  {/if}
</div>
{#if error && !refreshing}
  <p class="problem" role="alert"><Said text={error} /></p>
{/if}

<style>
  .status {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    margin-bottom: var(--space-4);
    padding: 0 var(--space-3);
  }
  p {
    margin: 0;
  }
  .about {
    color: var(--color-text-tertiary);
  }
  .again {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    height: var(--pill-height);
    padding: 0 var(--space-4);
    border: var(--border-width) solid var(--color-border);
    border-radius: var(--radius-pill);
    background: transparent;
  }
  .again:hover {
    background: var(--color-surface-hover);
  }
  .problem {
    margin-bottom: var(--space-4);
    padding: 0 var(--space-3);
    color: var(--color-warning);
  }
</style>
