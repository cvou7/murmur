<script lang="ts">
  // Search inside a list: a small search icon that opens into a
  // box and filters as you type. Escape or ✕ clears and closes it. Ctrl+F
  // opens it too, since only one list is on screen at a time.
  import { tick } from "svelte";
  import Icon from "./Icon.svelte";

  let { value = $bindable(""), label }: { value?: string; label: string } = $props();
  let open = $state(value !== "");
  let input: HTMLInputElement | undefined = $state();

  async function show() {
    open = true;
    await tick();
    // Never let the browser scroll anything to show it.
    input?.focus({ preventScroll: true });
    input?.select();
  }

  function close() {
    value = "";
    open = false;
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "f") {
      e.preventDefault();
      show();
    }
  }}
/>

<div class="find" class:open>
  {#if open}
    <span class="glass"><Icon name="search" size="sm" /></span>
    <input
      bind:this={input}
      bind:value
      type="text"
      spellcheck="false"
      autocomplete="off"
      placeholder={label}
      aria-label={label}
      onkeydown={(e) => {
        if (e.key === "Escape") {
          e.stopPropagation();
          close();
        }
      }}
      onblur={() => {
        if (!value.trim()) open = false;
      }}
    />
    <button class="clear" title="Clear" aria-label="Clear search" onmousedown={(e) => e.preventDefault()} onclick={close}>
      <Icon name="close" size="sm" />
    </button>
  {:else}
    <button class="toggle" title={`${label} (Ctrl+F)`} aria-label={label} onclick={show}>
      <Icon name="search" />
    </button>
  {/if}
</div>

<style>
  .find {
    display: flex;
    align-items: center;
  }
  .toggle {
    width: var(--control-main);
    height: var(--control-main);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-secondary);
  }
  .toggle:hover {
    color: var(--color-text);
    background: var(--color-surface-hover);
  }
  .open {
    position: relative;
    width: var(--list-search-width);
    height: var(--control-main);
    border-radius: var(--radius-md);
    background: var(--color-surface-raised);
    animation: grow var(--duration-normal) var(--ease);
  }
  .glass {
    position: absolute;
    left: var(--space-3);
    display: grid;
    color: var(--color-text-tertiary);
    pointer-events: none;
  }
  input {
    width: 100%;
    height: 100%;
    padding: 0 var(--control-size) 0 calc(var(--space-3) * 2 + var(--icon-sm));
    border: var(--border-width) solid transparent;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--color-text);
    font: inherit;
    font-size: var(--font-size-sm);
  }
  input::placeholder {
    color: var(--color-text-tertiary);
  }
  input:focus {
    outline: none;
    border-color: var(--color-border-strong);
  }
  .clear {
    position: absolute;
    right: var(--space-1);
    width: var(--control-size);
    height: var(--control-size);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-tertiary);
  }
  .clear:hover {
    color: var(--color-text);
  }
  @keyframes grow {
    from {
      width: var(--control-main);
      opacity: 0;
    }
  }
</style>
