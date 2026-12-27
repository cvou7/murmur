<script lang="ts">
  // What taking a fix changes: "Released  2024 → 2024-05-16", one line per
  // detail. A cover shows both pictures.
  import { FIELD_LABEL, shown, type Field } from "../lib/metadata.svelte";
  import { formatRelease } from "../lib/dates";
  import Cover from "./Cover.svelte";

  let {
    rows,
    trackId,
    plain = false,
  }: {
    rows: { field: Field; current: string | null; new: string | null }[];
    trackId: number;
    /** Already changed: the old picture is gone from the song, so covers are named only. */
    plain?: boolean;
  } = $props();

  const say = (f: Field, v: string | null) => (f === "released" && v ? formatRelease(v) : shown(f, v));
</script>

<span class="rows">
  {#each rows as r (r.field)}
    <span class="label">{FIELD_LABEL[r.field]}</span>
    {#if r.field === "cover"}
      {#if plain}
        <span class="after">Changed</span>
      {:else}
        <span class="covers"><Cover {trackId} size="xs" /><span class="arrow" aria-label="becomes">→</span><Cover src={r.new} size="xs" /></span>
      {/if}
    {:else}
      <span class="line">
        {#if r.current}<span class="before">{say(r.field, r.current)}</span><span class="arrow" aria-label="becomes">→</span>{/if}<span class="after">{say(r.field, r.new)}</span>
      </span>
    {/if}
  {/each}
</span>

<style>
  .rows {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    gap: var(--space-1) var(--space-4);
    align-items: baseline;
    font-size: var(--font-size-sm);
    min-width: 0;
  }
  .label,
  .before,
  .arrow {
    color: var(--color-text-tertiary);
  }
  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0 var(--space-3);
    overflow-wrap: anywhere;
  }
  .after {
    color: var(--color-text);
    font-weight: var(--font-weight-medium);
  }
  .covers {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }
</style>
