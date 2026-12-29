<script lang="ts">
  // The changes in the version just installed. Waits for the first-open tour;
  // the update card waits behind it.
  import { onMount } from "svelte";
  import { openLink } from "../lib/open";
  import { tour } from "../lib/tour.svelte";
  import { closeWhatsNew, offerWhatsNew, whatsNew } from "../lib/whatsnew.svelte";

  const OLDER = "https://cvou7.github.io/murmur/docs/whats-new.html";

  let dialog: HTMLDivElement | undefined = $state();
  let list: HTMLDivElement | undefined = $state();
  const open = $derived(whatsNew.releases.length > 0 && !tour.open);

  onMount(() => void offerWhatsNew());

  // The list has focus, so the arrows and Space scroll it.
  $effect(() => list?.focus());

  /** **Bold** and `code`, the only marks the changelog uses in a line. */
  function parts(text: string) {
    return text.split(/(\*\*[^*]+\*\*|`[^`]+`)/).map((p) => {
      if (p.startsWith("**")) return { bold: true, code: false, text: p.slice(2, -2) };
      if (p.startsWith("`")) return { bold: false, code: true, text: p.slice(1, -1) };
      return { bold: false, code: false, text: p };
    });
  }

  // Keys stay in here: Space or an arrow must not drive the player behind it.
  function onKey(e: KeyboardEvent) {
    e.stopPropagation();
    if (e.key === "Escape") return closeWhatsNew();
    if (e.key !== "Tab" || !dialog) return;
    const all = [list, ...dialog.querySelectorAll<HTMLElement>("button")].filter((el) => el !== undefined);
    e.preventDefault();
    const at = all.indexOf(document.activeElement as HTMLElement);
    all[(at + (e.shiftKey ? all.length - 1 : 1)) % all.length].focus();
  }
</script>

{#snippet line(text: string)}
  {#each parts(text) as p, i (i)}{#if p.bold}<strong>{p.text}</strong>{:else if p.code}<code>{p.text}</code>{:else}{p.text}{/if}{/each}
{/snippet}

{#if open}
  <div class="backdrop">
    <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="whats-new-title" tabindex="-1" bind:this={dialog} onkeydown={onKey}>
      <header>
        <h1 id="whats-new-title">What's new in Murmur {whatsNew.releases[0].version}</h1>
        {#if whatsNew.updated}<p class="note">Murmur has been updated.</p>{/if}
      </header>
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <div class="list" role="region" aria-label="Changes" tabindex="0" bind:this={list}>
        {#each whatsNew.releases as r, i (r.version)}
          {#if i > 0}<h2>Murmur {r.version}</h2>{/if}
          {#each r.blocks as b, j (j)}
            {#if b.kind === "heading"}
              <h3>{b.text}</h3>
            {:else if b.kind === "text"}
              <p>{@render line(b.text)}</p>
            {:else if b.kind === "list"}
              <ul>
                {#each b.items as item, k (k)}<li>{@render line(item)}</li>{/each}
              </ul>
            {/if}
          {/each}
        {/each}
      </div>
      <footer>
        <button class="link" onclick={() => void openLink(OLDER).catch(() => {})}>Older versions ↗</button>
        <button class="primary" onclick={closeWhatsNew}>Got it</button>
      </footer>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: var(--titlebar-height) 0 0;
    z-index: 20;
    display: grid;
    grid-template-rows: minmax(0, 1fr);
    place-items: center;
    background: var(--color-overlay);
    backdrop-filter: var(--overlay-filter);
  }
  .dialog {
    display: flex;
    flex-direction: column;
    width: var(--welcome-width);
    max-width: calc(100% - var(--space-8));
    max-height: calc(100% - var(--space-8));
    background: var(--color-float);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-float);
  }
  .dialog:focus {
    outline: none;
  }
  header {
    padding: var(--space-7) var(--space-7) var(--space-5);
    border-bottom: var(--border-width) solid var(--color-border);
  }
  h1 {
    margin: 0;
    font-size: var(--font-size-xl);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
  }
  .note {
    margin: var(--space-2) 0 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .list {
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-5) var(--space-7);
    overflow-wrap: anywhere;
    user-select: text;
  }
  /* It has focus from the start; a ring round the whole text says nothing. */
  .list:focus {
    outline: none;
  }
  h2 {
    margin: var(--space-7) 0 var(--space-4);
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  h3 {
    margin: var(--space-5) 0 var(--space-3);
    font-size: var(--font-size-md);
    font-weight: var(--font-weight-bold);
  }
  .list p {
    margin: 0 0 var(--space-4);
  }
  ul {
    margin: 0;
    padding: 0 0 0 var(--space-5);
  }
  li {
    margin-bottom: var(--space-4);
  }
  li::marker {
    color: var(--color-text-tertiary);
  }
  code {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--space-5) var(--space-7);
    border-top: var(--border-width) solid var(--color-border);
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .link:hover {
    color: var(--color-text);
    text-decoration: underline;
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
