<script lang="ts">
  // The banner at the head of a list page (a playlist, a mix): its cover over
  // a blur of it, then what it is, its name and what's in it.
  import type { Snippet } from "svelte";

  let {
    backdrop,
    cover,
    children,
    onMenu,
  }: { backdrop: string | null; cover: Snippet; children: Snippet; onMenu?: (e: MouseEvent) => void } = $props();
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<header class="head" oncontextmenu={onMenu}>
  {#if backdrop}
    <img class="backdrop" src={backdrop} alt="" draggable="false" onerror={(e) => ((e.currentTarget as HTMLImageElement).hidden = true)} />
  {/if}
  <div class="fade cover-shade"></div>
  {@render cover()}
  <div class="info on-art">{@render children()}</div>
</header>

<style>
  .head {
    container-type: inline-size;
    flex-shrink: 0;
    position: relative;
    display: flex;
    align-items: flex-end;
    gap: var(--space-6);
    padding: var(--space-7) var(--space-6) var(--space-6);
    overflow: hidden;
  }
  .backdrop {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    filter: blur(var(--page-blur));
    transform: scale(1.3);
    opacity: 0.45;
    mask-image: var(--page-mask);
  }
  .fade {
    position: absolute;
    inset: 0;
    background: var(--page-fade);
    mask-image: var(--page-mask);
  }
  .info {
    position: relative;
    min-width: 0;
    flex: 1;
  }
  .info :global(.kind) {
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    color: var(--color-text-secondary);
  }
  .info :global(h1) {
    overflow-wrap: anywhere;
    margin: var(--space-2) 0 var(--space-4);
    font-size: min(calc(var(--font-size-xxl) * 2), 9cqi);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
    overflow: hidden;
    text-overflow: ellipsis;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    text-shadow: var(--text-shadow-on-art);
  }
  .info :global(.meta) {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin: 0;
    color: var(--color-text-secondary);
  }
</style>
