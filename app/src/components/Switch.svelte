<script lang="ts">
  // The one on/off switch in Murmur: every toggle
  // uses it. A real checkbox underneath, so it works with the keyboard and
  // screen readers; the label is whatever is passed in.
  import type { Snippet } from "svelte";

  let {
    checked = $bindable(false),
    onchange,
    title,
    disabled = false,
    children,
  }: {
    checked?: boolean;
    onchange?: (on: boolean) => void;
    title?: string;
    disabled?: boolean;
    children?: Snippet;
  } = $props();
</script>

<label class="toggle" {title}>
  <input type="checkbox" bind:checked {disabled} onchange={() => onchange?.(checked)} />
  <span class="track" aria-hidden="true"><span class="knob"></span></span>
  {#if children}<span class="text">{@render children()}</span>{/if}
</label>

<style>
  .toggle {
    position: relative;
    min-width: 0;
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
    color: var(--color-text-secondary);
    cursor: pointer;
    transition: color var(--duration-fast) var(--ease);
  }
  .toggle:hover {
    color: var(--color-text);
  }
  .toggle:has(input:disabled) {
    color: var(--color-text-tertiary);
    cursor: default;
  }
  input {
    position: absolute;
    opacity: 0;
    width: 0;
    height: 0;
    margin: 0;
  }
  .track {
    position: relative;
    flex: none;
    width: var(--switch-width);
    height: var(--switch-height);
    border-radius: var(--radius-pill);
    background: var(--color-surface-active);
    border: var(--border-width) solid var(--color-border-strong);
    transition: background var(--duration-fast) var(--ease), border-color var(--duration-fast) var(--ease);
  }
  .knob {
    position: absolute;
    top: var(--space-1);
    left: var(--space-1);
    width: calc(var(--switch-height) - var(--space-1) * 2 - var(--border-width) * 2);
    height: calc(var(--switch-height) - var(--space-1) * 2 - var(--border-width) * 2);
    border-radius: var(--radius-pill);
    background: var(--color-text-secondary);
    transition: transform var(--duration-fast) var(--ease), background var(--duration-fast) var(--ease);
  }
  input:checked + .track {
    background: var(--color-primary-bg);
    border-color: var(--color-primary-bg);
  }
  input:checked + .track .knob {
    background: var(--color-primary-text);
    transform: translateX(calc(var(--switch-width) - var(--switch-height)));
  }
  input:focus-visible + .track {
    outline: var(--border-width) solid var(--color-focus);
    outline-offset: var(--space-1);
  }
  .text {
    min-width: 0;
  }
</style>
