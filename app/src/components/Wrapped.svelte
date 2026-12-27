<script lang="ts">
  // A year's Wrapped: the moving view of that year, and a summary
  // of it all on one page.
  import Said from "./Said.svelte";
  import { onMount } from "svelte";
  import { get, coverUrl } from "../lib/api";
  import { useArtists } from "../lib/artists.svelte";
  import { statsView } from "../lib/statsview.svelte";
  import { counted, duration, newPeriod, range, summarize, type Report } from "../lib/stats";
  import type { Track } from "../lib/types";
  import Icon from "./Icon.svelte";
  import Skeleton from "./Skeleton.svelte";
  import StatsStory from "./StatsStory.svelte";

  let { year, library, onClose }: { year: number; library: Map<number, Track>; onClose: () => void } = $props();

  const artists = useArtists();

  const span = $derived(range({ ...newPeriod("year"), day: new Date(year, 0, 1) })!);
  const running = $derived(year === new Date().getFullYear());
  let report = $state<Report | null>(null);
  let error = $state<string | null>(null);

  onMount(() => {
    get<Report>(`/api/stats?from=${span.from}&to=${span.to}`)
      .then((r) => (report = r))
      .catch((e) => (error = e instanceof Error ? e.message : String(e)));
  });

  const sum = $derived(report ? summarize(report, span.from, artists) : null);
  const best = $derived((sum?.rated ?? []).slice(0, 5));


  function keys(e: KeyboardEvent) {
    if (e.key === "Escape") onClose();
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div class="wrapped" role="region" aria-label={`${year} Wrapped`} onkeydown={keys}>
  <header>
    <button class="back" aria-label="Back to Stats" onclick={onClose}><Icon name="back" /> Stats</button>
    {#if sum?.plays}
      <div class="pills" role="group" aria-label="View">
        <button class="pill" class:active={!statsView.summary} aria-pressed={!statsView.summary} onclick={() => (statsView.summary = false)}>Story</button>
        <button class="pill" class:active={statsView.summary} aria-pressed={statsView.summary} onclick={() => (statsView.summary = true)}>Summary</button>
      </div>
    {/if}
  </header>

  {#if error}
    <p class="message" role="alert"><Said text={error} /></p>
  {:else if !sum}
    <div class="message"><Skeleton count={4} label="Loading Wrapped" /></div>
  {:else if !sum.plays}
    <p class="message">Nothing was played in {year}.</p>
  {:else if statsView.summary}
    <div class="summary">
      <h1>{year}{running ? " so far" : ""}</h1>
      <p class="line">
        {[
          counted(sum.plays, "play"),
          sum.heard > 0 ? `${duration(sum.heard)} listened` : null,
          counted(sum.songs.length, "song"),
          counted(sum.artists.length, "artist"),
        ]
          .filter(Boolean)
          .join(" · ")}
      </p>
      <div class="columns">
        <section>
          <h2>Top songs</h2>
          <ol>
            {#each sum.songs.slice(0, 5) as s (s.index)}
              <li>{s.song.title}<small>{s.song.artist ?? ""}</small></li>
            {/each}
          </ol>
        </section>
        {#if sum.artists.length}
          <section>
            <h2>Top artists</h2>
            <ol>
              {#each sum.artists.slice(0, 5) as a (a.key)}
                <li>{a.name}<small>{counted(a.plays, "play")}</small></li>
              {/each}
            </ol>
          </section>
        {/if}
        {#if sum.albums.length}
          <section>
            <h2>Top albums</h2>
            <ol>
              {#each sum.albums.slice(0, 5) as a (a.key)}
                <li>{a.name}<small>{a.by}</small></li>
              {/each}
            </ol>
          </section>
        {/if}
        {#if best.length}
          <section>
            <h2>Highest rated</h2>
            <ol>
              {#each best as s (s.index)}
                <li>{s.song.title}<small>{s.song.rating!.toFixed(1)} · {s.song.artist ?? ""}</small></li>
              {/each}
            </ol>
          </section>
        {/if}
      </div>
    </div>
  {:else}
    <StatsStory {sum} report={report!} {library} title={`${year}${running ? " so far" : ""}`} onEnd={() => (statsView.summary = true)} />
  {/if}
</div>

<style>
  .wrapped {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-4) var(--space-6);
  }
  .back {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    border: none;
    background: none;
    color: var(--color-text-secondary);
    font: inherit;
    font-weight: var(--font-weight-bold);
  }
  .back:hover {
    color: var(--color-text);
  }
  .pills {
    display: flex;
    gap: var(--space-3);
  }
  .pill {
    height: var(--pill-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-surface-raised);
    color: var(--color-text);
    font: inherit;
  }
  .pill.active {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .message {
    margin: 0;
    padding: var(--space-6);
    color: var(--color-text-tertiary);
  }
  h1,
  .line {
    margin: 0;
  }
  h1 {
    font-size: var(--font-size-hero);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
  }
  .line {
    color: var(--color-text-secondary);
    font-size: var(--font-size-lg);
  }
  small {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  .summary {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0 var(--space-6) var(--space-6);
  }
  .summary h1 {
    margin-bottom: var(--space-3);
  }
  .summary .line {
    margin-bottom: var(--space-7);
  }
  .columns {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(var(--status-width), 1fr));
    gap: var(--space-6);
  }
  h2 {
    margin: 0 0 var(--space-4);
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .summary ol {
    margin: 0;
    padding-left: var(--space-6);
  }
  .summary li {
    margin-bottom: var(--space-3);
  }
</style>
