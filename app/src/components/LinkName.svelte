<script lang="ts">
  // What an artist link's button says: the site's mark beside its name
  // , or a plain link mark for a site without a known one.
  import { siteMark } from "../lib/siteMarks";
  import Icon from "./Icon.svelte";

  let { label }: { label: string } = $props();
  const mark = $derived(siteMark(label));
</script>

<span class="link-name">
  {#if mark}<svg viewBox="0 0 24 24" aria-hidden="true"><path d={mark} /></svg>{:else}<Icon name="link" size="sm" />{/if}
  {label}
</span>

<style>
  .link-name {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  svg {
    flex: none;
    width: var(--icon-sm);
    height: var(--icon-sm);
    fill: currentColor;
  }
</style>
