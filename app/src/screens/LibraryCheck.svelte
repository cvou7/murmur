<script lang="ts">
  // Library check: songs whose file is missing. Only listed:
  // nothing is removed or deleted from here. A missing file that comes back
  // (or moves) is picked up by the next scan.
  import Said from "../components/Said.svelte";
  import { onMount } from "svelte";
  import { get } from "../lib/api";
  import Loading from "../components/Loading.svelte";

  interface FileSong {
    track_id: number;
    title: string;
    artist: string | null;
    path: string;
  }
  interface Report {
    missing: FileSong[];
  }

  let report = $state<Report | null>(null);
  let error = $state<string | null>(null);

  onMount(async () => {
    try {
      report = await get<Report>("/api/library/check");
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    }
  });
</script>

<div class="scroll" data-scroll>
<section class="check">
  <header>
    <h1>Library check</h1>
    <p class="lede">This is only a list. Nothing is removed or deleted from here.</p>
  </header>
  {#if error}
    <p class="error" role="alert"><Said text={error} /></p>
  {:else if !report}
    <Loading />
  {:else}
    <div class="group">
      <h2>Missing files <span class="count tabular">{report.missing.length}</span></h2>
      <p class="lede">
        {report.missing.length
          ? "These songs' files aren't where they were. If you moved one, the next scan finds it in its new place."
          : "Every song's file is where Murmur expects it."}
      </p>
      {#if report.missing.length}
        <ul>
          {#each report.missing as m (m.track_id)}
            <li>
              <div class="title">{m.title}{#if m.artist}<span class="artist"> · {m.artist}</span>{/if}</div>
              <div class="path">{m.path}</div>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}
</section>
</div>

<style>
  /* The content area doesn't scroll itself: each screen does. */
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
  }
  .check {
    padding: var(--space-6);
    max-width: var(--about-width);
  }
  h1 {
    margin: 0;
    font-size: var(--font-size-xxl);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
  }
  h2 {
    margin: 0;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .lede {
    margin: var(--space-1) 0 0;
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  .group {
    margin-top: var(--space-7);
  }
  .count {
    margin-left: var(--space-2);
    color: var(--color-text-tertiary);
    font-weight: var(--font-weight-regular);
  }
  ul {
    margin: var(--space-3) 0 0;
    padding: 0;
    list-style: none;
  }
  li {
    padding: var(--space-2) 0;
  }
  .title {
    font-weight: var(--font-weight-medium);
  }
  .artist {
    color: var(--color-text-secondary);
    font-weight: var(--font-weight-regular);
  }
  .path {
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
    overflow-wrap: anywhere;
  }
  .error {
    color: var(--color-danger);
    font-size: var(--font-size-sm);
  }
</style>
