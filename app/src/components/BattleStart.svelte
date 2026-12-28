<script lang="ts">
  // The question before a battle: what's in it and about how
  // many picks it takes, or, when one from the same place isn't finished,
  // whether to pick it back up or start over.
  import { onMount } from "svelte";
  import { picksFor, type Battles } from "../lib/battle.svelte";

  let { battles }: { battles: Battles } = $props();
  const ask = $derived(battles.asking!);
  const noun = $derived(ask.kind === "albums" ? "albums" : "songs");
  const picks = $derived(picksFor(ask.items.length));
  let dialog: HTMLDivElement | undefined = $state();

  onMount(() => {
    dialog?.querySelector<HTMLButtonElement>("button.primary")?.focus();
  });
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === "Escape") battles.cancel();
  }}
/>

<div class="backdrop" role="presentation" onclick={(e) => e.target === e.currentTarget && battles.cancel()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="battle-title" bind:this={dialog}>
    <p class="eyebrow">Battle</p>
    <h2 id="battle-title">{ask.title}</h2>
    {#if ask.open}
      <p class="note tabular">
        You're {ask.open.picks} of about {ask.open.target} picks into a battle here.
      </p>
    {:else}
      <p class="note tabular">{ask.items.length} {noun} · about {picks} picks</p>
      <p class="how">
        Two at a time: pick the one you like more. While you choose, the
        preview plays. Stop whenever you like; the ranking gets sharper the
        further you go.
      </p>
    {/if}
    <div class="buttons">
      {#if ask.open}
        <button class="ghost" onclick={() => battles.begin(false)}>Start over</button>
        <button class="primary" onclick={() => battles.begin(true)}>Pick up</button>
      {:else}
        <button class="ghost" onclick={() => battles.cancel()}>Cancel</button>
        <button class="primary" onclick={() => battles.begin(false)}>Start</button>
      {/if}
    </div>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 20;
    display: grid;
    place-items: center;
    background: var(--color-overlay);
    backdrop-filter: var(--overlay-filter);
  }
  .dialog {
    width: var(--dialog-width);
    max-width: calc(100% - var(--space-8));
    padding: var(--space-6);
    background: var(--color-float);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-float);
  }
  .eyebrow {
    margin: 0 0 var(--space-2);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-bold);
    color: var(--color-text-tertiary);
  }
  h2 {
    margin: 0 0 var(--space-3);
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
    line-height: var(--line-height-tight);
    overflow-wrap: anywhere;
  }
  .note {
    margin: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .how {
    margin: var(--space-4) 0 0;
    font-size: var(--font-size-sm);
    line-height: var(--line-height-normal);
    color: var(--color-text-tertiary);
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-3);
    margin-top: var(--space-6);
  }
  button {
    height: var(--button-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    font-weight: var(--font-weight-bold);
    transition: background var(--duration-fast) var(--ease);
  }
  .ghost {
    background: transparent;
    color: var(--color-text);
  }
  .ghost:hover {
    background: var(--color-surface-hover);
  }
  .primary {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .primary:hover {
    background: var(--color-primary-bg-hover);
  }
</style>
