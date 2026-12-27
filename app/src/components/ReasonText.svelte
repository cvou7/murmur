<script lang="ts">
  // Why a song was suggested, with each artist it names opening their page.
  import { reasonParts } from "../lib/discovery.svelte";

  let { reason, onArtist }: { reason: string; onArtist: (name: string) => void } = $props();
</script>

{#each reasonParts(reason) as p, i (i)}{#if p.artist}<button class="link" onclick={() => onArtist(p.text)}>{p.text}</button
    >{:else}{p.text}{/if}{/each}

<style>
  .link {
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
  }
  .link:hover {
    color: var(--color-text);
    text-decoration: underline;
  }
</style>
