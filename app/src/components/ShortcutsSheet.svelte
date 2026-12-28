<script lang="ts">
  // The keys Murmur answers to, on "?". Only what works with the modules
  // that are on is listed.
  import { onMount } from "svelte";
  import Icon from "./Icon.svelte";

  let {
    playerOn,
    searchOn,
    ratingsOn,
    paletteOn,
    partsOn = false,
    onClose,
  }: { playerOn: boolean; searchOn: boolean; ratingsOn: boolean; paletteOn: boolean; partsOn?: boolean; onClose: () => void } = $props();

  interface Row {
    keys: string[];
    does: string;
    on?: boolean;
  }
  const groups = $derived<{ title: string; rows: Row[] }[]>(
    [
      {
        title: "Playback",
        rows: [
          { keys: ["Space"], does: "Play or pause" },
          { keys: ["←", "→"], does: "Back or forward 5 seconds" },
          { keys: ["Ctrl ←", "Ctrl →"], does: "Previous or next song" },
          { keys: ["Ctrl L"], does: "Find the playing song in its list" },
          { keys: ["R"], does: "Rate the playing song", on: ratingsOn },
          { keys: ["Shift drag"], does: "Mark a highlight on the seek bar", on: partsOn },
        ].filter((r) => playerOn && r.on !== false),
      },
      {
        title: "Song lists",
        rows: [
          { keys: ["↑", "↓"], does: "Move from the picked song (Shift picks more)" },
          { keys: ["Enter"], does: "Play the picked song", on: playerOn },
          { keys: ["Ctrl click", "Shift click"], does: "Pick several" },
          { keys: ["Ctrl A"], does: "Pick all" },
          { keys: ["Delete"], does: "Remove the picked songs from a playlist" },
          { keys: ["Esc"], does: "Let go of the picked songs" },
        ].filter((r) => r.on !== false),
      },
      {
        title: "Everywhere",
        rows: [
          { keys: ["Ctrl K"], does: paletteOn ? "Command palette" : "Search", on: paletteOn || searchOn },
          { keys: ["Ctrl F"], does: "Search within a list" },
          { keys: ["Ctrl Z"], does: "Undo the last change" },
          { keys: ["Alt ←", "Alt →"], does: "Back or forward a page" },
          { keys: ["?"], does: "Show or hide this list" },
        ].filter((r) => r.on !== false),
      },
    ].filter((g) => g.rows.length),
  );

  let close: HTMLButtonElement | undefined = $state();
  onMount(() => {
    const before = document.activeElement as HTMLElement | null;
    close?.focus();
    return () => before?.focus?.();
  });
</script>

<svelte:window
  onkeydowncapture={(e) => {
    // Nothing behind the sheet acts while it's up.
    if (e.key === "Tab" || e.key === "Enter") return;
    e.stopPropagation();
    e.preventDefault();
    if (e.key === "Escape" || e.key === "?") onClose();
  }}
/>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" onclick={(e) => e.target === e.currentTarget && onClose()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="shortcuts-title">
    <header>
      <h2 id="shortcuts-title">Keyboard shortcuts</h2>
      <button class="close" title="Close" aria-label="Close" bind:this={close} onclick={onClose}>
        <Icon name="close" size="sm" />
      </button>
    </header>
    {#each groups as g (g.title)}
      <h3>{g.title}</h3>
      <dl>
        {#each g.rows as r (r.does)}
          <dt>{#each r.keys as k (k)}<kbd>{k}</kbd>{/each}</dt>
          <dd>{r.does}</dd>
        {/each}
      </dl>
    {/each}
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
    max-height: calc(100% - var(--space-8));
    overflow-y: auto;
    padding: var(--space-6);
    background: var(--color-float);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-float);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  h2 {
    margin: 0;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .close {
    width: var(--control-size);
    height: var(--control-size);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-secondary);
  }
  .close:hover {
    color: var(--color-text);
    background: var(--color-surface-hover);
  }
  h3 {
    margin: var(--space-5) 0 var(--space-3);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    color: var(--color-text-tertiary);
  }
  dl {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    gap: var(--space-3) var(--space-5);
    margin: 0;
    font-size: var(--font-size-sm);
  }
  dt {
    display: flex;
    gap: var(--space-2);
  }
  dd {
    margin: 0;
    color: var(--color-text-secondary);
  }
  kbd {
    padding: 0 var(--space-2);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-sm);
    font: inherit;
    white-space: nowrap;
  }
</style>
