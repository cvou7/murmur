<script lang="ts">
  // Where a song comes from, in its own Source column (source and status are separate)
  // : the site's small gray mark,
  // or a note for a library file with no link. Lists where every song is from
  // one site leave the column out.
  import SiteIcon from "./SiteIcon.svelte";
  import type { Site } from "../lib/types";

  let { site }: { site: Site | "local" | null } = $props();
</script>

<span class="source">{#if site}<SiteIcon {site} size="sm" />{/if}</span>

<style>
  .source {
    width: var(--status-mark);
    height: var(--status-mark);
    display: inline-grid;
    place-items: center;
    color: var(--color-text-tertiary);
  }
</style>
