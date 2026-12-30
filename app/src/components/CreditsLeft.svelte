<script lang="ts">
  // Searching by producer only knows songs whose credits have been looked up:
  // says so while some haven't, and where to have them all looked up.
  import { onMount } from "svelte";
  import { findOwnProducers } from "../lib/libraryfind";
  import { useSongCredits } from "../lib/songcredits.svelte";
  import type { View } from "../lib/view.svelte";

  let {
    view,
    text,
    none = false,
  }: {
    view: View;
    /** Under a list with a search box: what's typed. Shown only when it fits a producer, or found nothing. */
    text?: string;
    none?: boolean;
  } = $props();
  const credits = useSongCredits();
  const all = $derived(credits?.enabled ? credits.lookAll : null);
  const wanted = $derived(text == null || none || (!!credits && findOwnProducers(credits.producers, text).length > 0));

  // The count moves as credits are looked up.
  onMount(() => void credits?.load());

  function open() {
    view.settingsSection = "lyrics";
    view.go("settings");
  }
</script>

{#if all?.left && wanted}
  <p class:list={text != null}>
    {#if all.on}
      Producers are still being looked up for {all.left.toLocaleString()} of your {all.total.toLocaleString()} songs, so some may be missing.
    {:else}
      {all.left.toLocaleString()} of your {all.total.toLocaleString()} songs haven't had their credits looked up, so some producers may be missing.
      <button onclick={open}>Look up every song in Settings</button>
    {/if}
  </p>
{/if}

<style>
  p {
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  /* In line with the list's rows. */
  .list {
    margin: var(--space-5) var(--space-4);
  }
  button {
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-secondary);
    font: inherit;
    text-decoration: underline;
  }
  button:hover {
    color: var(--color-text);
  }
</style>
