<script lang="ts" generics="T extends string | number">
  // A pick-one box in Murmur's own menu style (never a native dropdown): it
  // shows the chosen label, and opens the choices in the app's menu. Choices
  // can be grouped into lists that open beside an item (`groups`).
  import Icon from "./Icon.svelte";
  import RowMenu, { type MenuEntry } from "./RowMenu.svelte";

  let {
    value,
    choices,
    label,
    onPick,
    extra = [],
    shown,
  }: {
    value: T;
    choices: readonly { value: T; label: string }[];
    /** What the box is for, for screen readers. */
    label: string;
    onPick: (v: T) => void;
    /** More entries after the choices (a list that opens beside an item). */
    extra?: MenuEntry[];
    /** Text to show when it isn't one of the choices' labels. */
    shown?: string;
  } = $props();

  let menu = $state<{ x: number; y: number } | null>(null);
  const current = $derived(shown ?? choices.find((c) => c.value === value)?.label ?? "");
  const items = $derived<MenuEntry[]>([
    ...choices.map((c) => ({ label: c.label, checked: c.value === value, run: () => onPick(c.value) })),
    ...extra,
  ]);

  function open(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.bottom + 4 };
  }
</script>

<button type="button" class="picker" aria-label={`${label}: ${current}`} aria-haspopup="menu" onclick={open}>
  <span class="text">{current}</span>
  <Icon name="chevron" size="sm" />
</button>
{#if menu}
  <RowMenu x={menu.x} y={menu.y} {items} onClose={() => (menu = null)} />
{/if}

<style>
  .picker {
    min-width: 0;
    height: var(--button-height);
    display: inline-flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding: 0 var(--space-3);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    color: var(--color-text);
    font: inherit;
    text-align: left;
  }
  .picker:hover {
    background: var(--color-surface-hover);
  }
  .text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
