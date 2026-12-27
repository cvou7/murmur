<script lang="ts">
  // Discover: music the user doesn't have yet. Everything here plays from
  // its site; nothing is added to the library or downloaded unless asked.
  import DiscoverArtists from "../components/DiscoverArtists.svelte";
  import DiscoverMixes from "../components/DiscoverMixes.svelte";
  import MixPage from "../components/MixPage.svelte";
  import DiscoverReleases from "../components/DiscoverReleases.svelte";
  import { discoverView, type DiscoverTab } from "../lib/discovery.svelte";
  import type { View } from "../lib/view.svelte";

  let { view }: { view: View } = $props();

  const TABS: { id: DiscoverTab; label: string }[] = [{ id: "artists", label: "Artists" }, { id: "mixes", label: "Mixes" }, { id: "releases", label: "New releases" }];
</script>

{#if discoverView.tab === "mixes" && discoverView.mix != null}
  <MixPage {view} />
{:else}
<div class="screen">
  <header>
    <h1>Discover</h1>
    {#if TABS.length > 1}
      <div class="pills" role="tablist" aria-label="What to discover">
        {#each TABS as t (t.id)}
          <button role="tab" class="pill" class:active={discoverView.tab === t.id} aria-selected={discoverView.tab === t.id} onclick={() => (discoverView.tab = t.id)}>
            {t.label}
          </button>
        {/each}
      </div>
    {/if}
  </header>
  <div class="scroll" data-scroll>
    {#if discoverView.tab === "mixes"}
      <DiscoverMixes />
    {:else if discoverView.tab === "releases"}
      <DiscoverReleases {view} />
    {:else}
      <DiscoverArtists {view} />
    {/if}
  </div>
</div>
{/if}

<style>
  .screen {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    padding: var(--space-6) var(--space-6) 0;
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-3) var(--space-5);
    margin-bottom: var(--space-5);
  }
  h1 {
    margin: 0;
    font-size: var(--font-size-xxl);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
  }
  .pills {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
  }
  .pill {
    height: var(--pill-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-surface-raised);
    color: var(--color-text);
    font-weight: var(--font-weight-medium);
    white-space: nowrap;
  }
  .pill:hover:not(.active) {
    background: var(--color-surface-hover);
  }
  .pill.active {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding-bottom: var(--space-6);
  }
</style>
