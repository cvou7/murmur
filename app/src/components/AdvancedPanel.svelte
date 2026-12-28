<script lang="ts">
  // The advanced search dropdown: a small panel
  // under the search box, opened by the sliders button in the box. An artist
  // (several: commas) plus any of a title guess, a year, lyric words and a
  // length range, and which places to look. Search shows the songs on the
  // Search screen; the panel closes. Escape or a click outside closes it.
  import { onMount, untrack } from "svelte";
  import { ALL_SOURCES, parseLength, parseYear, ready, type SpecificQuery, type SpecificSource } from "../lib/specific";
  import type { View } from "../lib/view.svelte";

  let {
    view,
    lyricsOn,
  }: {
    view: View;
    lyricsOn: boolean;
  } = $props();

  const SOURCES: readonly { id: SpecificSource; label: string }[] = [
    { id: "youtube", label: "YouTube Music" },
    { id: "soundcloud", label: "SoundCloud" },
    { id: "library", label: "Library" },
  ];

  const last = untrack(() => view.advanced);
  let q = $state<Required<SpecificQuery>>({
    // Starts empty (never from the search box); keeps what was last asked.
    artist: last?.artist ?? "",
    title: last?.title ?? "",
    year: last?.year ?? "",
    lyric: last?.lyric ?? "",
    sources: [...(last?.sources ?? ALL_SOURCES)],
    minLength: last?.minLength ?? "",
    maxLength: last?.maxLength ?? "",
  });
  const badYear = $derived(q.year.trim() !== "" && parseYear(q.year) == null);
  const badLength = (s: string) => s.trim() !== "" && parseLength(s) == null;

  let panel: HTMLElement | undefined = $state();
  let first: HTMLInputElement | undefined = $state();
  onMount(() => first?.focus());

  function submit(e: Event) {
    e.preventDefault();
    if (!ready(q)) return;
    view.runAdvanced({ ...q, sources: [...q.sources] });
  }

  function outside(e: PointerEvent) {
    const t = e.target as Element | null;
    if (!panel || !t || panel.contains(t) || t.closest?.("[data-advanced-toggle]")) return;
    view.toggleAdvanced(false);
  }
</script>

<svelte:window
  onpointerdown={outside}
  onkeydown={(e) => {
    if (e.key === "Escape") view.toggleAdvanced(false);
  }}
/>

<form class="panel" bind:this={panel} onsubmit={submit} aria-label="Advanced search">
  <label class="wide">
    <span>Artist</span>
    <input bind:this={first} bind:value={q.artist} placeholder="Several: separate with commas" required />
  </label>
  <label class="wide">
    <span>Title</span>
    <input bind:value={q.title} placeholder="What you think it's called" />
  </label>
  {#if lyricsOn}
    <label class="wide">
      <span>Lyrics</span>
      <input bind:value={q.lyric} placeholder="A few words of it" />
    </label>
  {/if}
  <label>
    <span>Year</span>
    <input bind:value={q.year} placeholder="2024" inputmode="numeric" maxlength="4" aria-invalid={badYear ? "true" : undefined} />
  </label>
  <label>
    <span>At least</span>
    <input bind:value={q.minLength} placeholder="1:30" aria-invalid={badLength(q.minLength) ? "true" : undefined} />
  </label>
  <label>
    <span>At most</span>
    <input bind:value={q.maxLength} placeholder="6:00" aria-invalid={badLength(q.maxLength) ? "true" : undefined} />
  </label>
  <div class="where" role="group" aria-label="Where to look">
    {#each SOURCES as s (s.id)}
      {@const on = q.sources.includes(s.id)}
      <button
        type="button"
        class="pill"
        class:active={on}
        aria-pressed={on}
        onclick={() => (q.sources = on ? q.sources.filter((x) => x !== s.id) : [...q.sources, s.id])}>{s.label}</button
      >
    {/each}
  </div>
  <button class="primary" type="submit" disabled={!ready(q)}>Search</button>
</form>

<style>
  .panel {
    position: absolute;
    top: calc(100% + var(--space-2));
    left: 0;
    z-index: 20;
    width: var(--search-width);
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: var(--space-3);
    padding: var(--space-4);
    border-radius: var(--radius-lg);
    background: var(--color-float);
    backdrop-filter: var(--float-filter);
    box-shadow: var(--shadow-float);
  }
  label {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
    font-size: var(--font-size-xs);
    color: var(--color-text-tertiary);
  }
  .wide {
    grid-column: 1 / -1;
  }
  input {
    height: var(--pill-height);
    padding: 0 var(--space-3);
    border: var(--border-width) solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    color: var(--color-text);
    font-size: var(--font-size-sm);
    user-select: text;
  }
  input:focus {
    outline: none;
    border-color: var(--color-border-strong);
  }
  input[aria-invalid="true"] {
    border-color: var(--color-danger);
  }
  .where {
    grid-column: 1 / 3;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }
  .pill {
    height: var(--pill-height);
    padding: 0 var(--space-3);
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-surface);
    color: var(--color-text-secondary);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-medium);
  }
  .pill:hover:not(.active) {
    background: var(--color-surface-hover);
  }
  .pill.active {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .primary {
    align-self: end;
    height: var(--pill-height);
    padding: 0 var(--space-4);
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
  }
  .primary:hover:not(:disabled) {
    background: var(--color-primary-bg-hover);
  }
  .primary:disabled {
    opacity: 0.5;
  }
</style>
