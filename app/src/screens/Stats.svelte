<script lang="ts">
  // Stats: what was played in a week, month, year,
  // ever or between two days, and from here the year's Wrapped. Everything
  // comes from the play log, ratings and imported plays; a number that can't
  // be known isn't shown.
  import { useMenus } from "../lib/entitymenu.svelte";
  import Said from "../components/Said.svelte";
  import { keep, kept } from "../lib/keep";
  import { onMount } from "svelte";
  import { get } from "../lib/api";
  import { useArtists } from "../lib/artists.svelte";
  import { statsView } from "../lib/statsview.svelte";
  import {
    WEEKDAYS,
    counted,
    duration,
    hourName,
    newPeriod,
    periodLabel,
    range,
    statRow,
    step,
    summarize,
    timeline,
    type PeriodKind,
    type Ranked,
    type Report,
  } from "../lib/stats";
  import type { Track } from "../lib/types";
  import type { View } from "../lib/view.svelte";
  import BarChart from "../components/BarChart.svelte";
  import Icon from "../components/Icon.svelte";
  import OnThisDay from "../components/OnThisDay.svelte";
  import RankList from "../components/RankList.svelte";
  import Skeleton from "../components/Skeleton.svelte";
  import TrackList from "../components/TrackList.svelte";
  import Wrapped from "../components/Wrapped.svelte";
  import StatsStory from "../components/StatsStory.svelte";

  let { view, searchOn = false, artistsOn = false }: { view: View; searchOn?: boolean; artistsOn?: boolean } = $props();

  const artists = useArtists();
  const KINDS: { kind: PeriodKind; label: string }[] = [
    { kind: "week", label: "Week" },
    { kind: "month", label: "Month" },
    { kind: "year", label: "Year" },
    { kind: "all", label: "All time" },
    { kind: "custom", label: "Custom" },
  ];
  const TOP = 10;
  const MORE = 50;

  const period = $derived(statsView.period);
  const span = $derived(range(period));

  const before = kept<{ report: Report; from: number | null; to: number | null }>("stats:report");
  let report = $state<Report | null>(before?.report ?? null);
  /** The period the report is for. */
  let shownFrom = $state<number | null>(before?.from ?? null);
  let shownTo = $state<number | null>(before?.to ?? null);
  let error = $state<string | null>(null);
  let library = $state(kept<Map<number, Track>>("stats:library") ?? new Map<number, Track>());

  async function loadLibrary() {
    try {
      const all: Track[] = [];
      for (;;) {
        const r = await get<{ tracks: Track[]; total: number }>(`/api/tracks?limit=5000&offset=${all.length}`);
        all.push(...r.tracks);
        if (r.tracks.length < 5000 || all.length >= r.total) break;
      }
      library = new Map(all.map((t) => [t.id, t]));
      keep("stats:library", library);
    } catch {
      // Without it, songs show by the names in the report.
    }
  }
  onMount(() => void loadLibrary());

  // Only the latest period asked for is shown.
  let asked = 0;
  $effect(() => {
    const r = span;
    if (!r) return;
    const mine = ++asked;
    const q = [r.from != null ? `from=${r.from}` : "", r.to != null ? `to=${r.to}` : ""].filter(Boolean).join("&");
    get<Report>(`/api/stats${q ? `?${q}` : ""}`)
      .then((got) => {
        if (mine !== asked) return;
        report = got;
        keep("stats:report", { report: got, from: r.from, to: r.to });
        shownFrom = r.from;
        shownTo = r.to;
        error = null;
      })
      .catch((e) => {
        if (mine === asked) error = e instanceof Error ? e.message : String(e);
      });
  });

  const sum = $derived(report ? summarize(report, shownFrom, artists) : null);
  const bars = $derived(report ? timeline(report.events, { from: shownFrom, to: shownTo }) : []);
  const hours = $derived((sum?.hours ?? []).map((plays, h) => ({ label: hourName(h), title: hourName(h), plays })));
  const weekdays = $derived((sum?.weekdays ?? []).map((plays, i) => ({ label: WEEKDAYS[i].slice(0, 3), title: WEEKDAYS[i], plays })));

  let allSongs = $state(false);
  const topSongs = $derived((sum?.songs ?? []).slice(0, allSongs ? MORE : TOP).map((s) => statRow(s, library, artists)));
  const ratedRows = $derived((sum?.rated ?? []).slice(0, TOP).map((s) => statRow(s, library, artists)));

  // Arrows stop where there's nothing: before the first play, or in the future.
  const canBack = $derived(report?.first_play != null && span?.from != null && report.first_play < span.from);
  const canForward = $derived(span?.to != null && span.to * 1000 <= Date.now());
  const stepped = $derived(period.kind === "week" || period.kind === "month" || period.kind === "year");

  /** Years that have a Wrapped, newest first. */
  const years = $derived.by(() => {
    if (report?.first_play == null) return [];
    const first = new Date(report.first_play * 1000).getFullYear();
    const out: number[] = [];
    for (let y = new Date().getFullYear(); y >= first; y--) out.push(y);
    return out;
  });
  const wrappedYear = $derived(period.kind === "year" && years.includes(period.day.getFullYear()) ? period.day.getFullYear() : years[0]);

  function pick(kind: PeriodKind) {
    // Custom keeps the dates already typed.
    statsView.period = { ...newPeriod(kind), first: period.first, last: period.last };
    allSongs = false;
  }

  const openArtist = $derived(artistsOn ? (r: Ranked) => view.openArtist({ site: "local", id: r.name, name: r.name }) : undefined);
  const openAlbum = $derived(
    artistsOn ? (r: Ranked) => view.openRelease({ site: "local", id: `${r.by}\u001f${r.name}`, name: r.name }) : undefined,
  );

  // Null outside the shell; the right-click then does nothing.
  const menus = useMenus();
</script>

{#if statsView.wrapped != null}
  <Wrapped year={statsView.wrapped} {library} onClose={() => (statsView.wrapped = null)} />
{:else}
  <div class="screen">
    <header>
      <h1>Stats</h1>
      <div class="pills" role="group" aria-label="View">
        <button class="pill" class:active={statsView.details} aria-pressed={statsView.details} onclick={() => (statsView.details = true)}>Details</button>
        <button class="pill" class:active={!statsView.details} aria-pressed={!statsView.details} onclick={() => (statsView.details = false)}>Scroll</button>
      </div>
      {#if wrappedYear != null}
        <button
          class="wrapped"
          onclick={() => {
            statsView.summary = false;
            statsView.wrapped = wrappedYear;
          }}>{wrappedYear} Wrapped</button
        >
      {/if}
    </header>

    <div class="controls">
      <div class="pills" role="group" aria-label="Period">
        {#each KINDS as k (k.kind)}
          <button class="pill" class:active={period.kind === k.kind} aria-pressed={period.kind === k.kind} onclick={() => pick(k.kind)}>{k.label}</button>
        {/each}
      </div>
      {#if stepped}
        <div class="stepper">
          <button class="arrow" aria-label="Earlier" disabled={!canBack} onclick={() => (statsView.period = step(period, -1))}><Icon name="back" /></button>
          <span class="when tabular">{periodLabel(period)}</span>
          <button class="arrow" aria-label="Later" disabled={!canForward} onclick={() => (statsView.period = step(period, 1))}><Icon name="forward" /></button>
        </div>
      {:else if period.kind === "custom"}
        <div class="stepper">
          <input type="date" aria-label="First day" value={period.first} max={period.last} onchange={(e) => (statsView.period = { ...period, first: e.currentTarget.value })} />
          <span class="to">to</span>
          <input type="date" aria-label="Last day" value={period.last} min={period.first} onchange={(e) => (statsView.period = { ...period, last: e.currentTarget.value })} />
        </div>
      {/if}
    </div>

    {#if !statsView.details && !error && span && report && sum?.plays}
      <!-- A new period starts its story from the top. -->
      {#key report}
        <StatsStory {sum} {report} {library} title={periodLabel(period)} />
      {/key}
    {:else}
    <div class="scroll" data-scroll>
      <!-- Today's date in earlier years, whatever period is picked. -->
      <OnThisDay {library} />
      {#if error}
        <p class="error" role="alert"><Said text={error} /></p>
      {:else if !span}
        <p class="empty">Choose a first and a last day.</p>
      {:else if !report || !sum}
        <Skeleton count={6} label="Loading stats" />
      {:else if !sum.plays && !sum.skips && !sum.rated.length}
        <p class="empty">
          {report.first_play == null && !report.undated.length
            ? "Nothing to count yet. A song counts as a play after a quarter of it or two minutes."
            : "Nothing was played in this time."}
        </p>
      {:else}
        <dl class="tiles">
          <div><dt>Plays</dt><dd class="tabular">{sum.plays.toLocaleString()}</dd></div>
          {#if sum.heard > 0}
            <div><dt>Time listened</dt><dd class="tabular">{duration(sum.heard)}</dd></div>
          {/if}
          <div><dt>Songs</dt><dd class="tabular">{sum.songs.length.toLocaleString()}</dd></div>
          <div><dt>Artists</dt><dd class="tabular">{sum.artists.length.toLocaleString()}</dd></div>
          {#if sum.newArtists}
            <div><dt>New artists</dt><dd class="tabular">{sum.newArtists.length.toLocaleString()}</dd></div>
          {/if}
          {#if sum.skips}
            <div><dt>Skips</dt><dd class="tabular">{sum.skips.toLocaleString()}</dd></div>
          {/if}
        </dl>

        {#if bars.length > 1}
          <section>
            <h2>Plays over time</h2>
            <BarChart {bars} label="Plays over time" />
          </section>
        {/if}

        {#if sum.songs.length}
          <section class="list">
            <h2>Top songs</h2>
            <TrackList
              tracks={topSongs}
              label="Top songs"
              showPlays
              showSite={false}
              onArtist={searchOn || artistsOn ? (a, n) => view.openArtist({ ...a, name: n }) : undefined}
              onRelease={searchOn ? (k, t) => view.openRelease({ ...k, name: t }) : undefined}
              onPlaylist={(p, at) => view.openPlaylist(p, at)}
            />
            {#if sum.songs.length > TOP}
              <button class="more" onclick={() => (allSongs = !allSongs)}>{allSongs ? "Show less" : `Show top ${Math.min(MORE, sum.songs.length)}`}</button>
            {/if}
          </section>
        {/if}

        <div class="columns">
          {#if sum.artists.length}
            <section>
              <h2>Top artists</h2>
              <RankList items={sum.artists.slice(0, TOP)} label="Top artists" onOpen={openArtist} onMenu={(e, r) => menus?.artist(e, { site: "local", id: r.name }, () => openArtist?.(r))} canOpen={(r) => artists?.known(r.name) != null} />
            </section>
          {/if}
          {#if sum.albums.length}
            <section>
              <h2>Top albums</h2>
              <!-- Only an album with songs in the library has a page to open. -->
              <RankList items={sum.albums.slice(0, TOP)} label="Top albums" onOpen={openAlbum} onMenu={(e, r) => menus?.album(e, () => openAlbum?.(r))} canOpen={(r) => r.trackId != null} />
            </section>
          {/if}
        </div>

        {#if sum.busiest}
          <div class="columns">
            <section>
              <h2>Time of day</h2>
              <BarChart bars={hours} label="Plays by hour" />
            </section>
            <section>
              <h2>Day of the week</h2>
              <BarChart bars={weekdays} label="Plays by weekday" />
            </section>
          </div>
        {/if}

        {#if ratedRows.length}
          <section class="list">
            <h2>Rated in this time</h2>
            <p class="note">{counted(sum.rated.length, "song")}, best first.</p>
            <TrackList tracks={ratedRows} label="Rated songs" showPlays showSite={false} />
          </section>
        {/if}

        <footer>
          {#if sum.sources.length}
            <p>Played from: {sum.sources.map((s) => `${s.name} ${s.plays.toLocaleString()}`).join(" · ")}</p>
          {/if}
          {#if sum.heard > 0 && sum.unmeasured + sum.undated > 0}
            <p>Time listened leaves out {counted(sum.unmeasured + sum.undated, "play")} whose length wasn't measured (older or imported).</p>
          {/if}
          {#if sum.undated}
            <p>All time includes {counted(sum.undated, "play")} imported from MusicBee, which have no date.</p>
          {/if}
        </footer>
      {/if}
    </div>
    {/if}
  </div>
{/if}

<style>
  .screen {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    padding: var(--space-6) var(--space-6) 0;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    margin-bottom: var(--space-5);
  }
  h1 {
    margin: 0;
    font-size: var(--font-size-xxl);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
  }
  h2 {
    margin: 0 0 var(--space-4);
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .wrapped {
    flex-shrink: 0;
    white-space: nowrap;
    height: var(--button-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
    font: inherit;
    font-weight: var(--font-weight-bold);
  }
  .wrapped:hover {
    background: var(--color-primary-bg-hover);
  }
  .controls {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    margin-bottom: var(--space-5);
  }
  .pills,
  .stepper {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }
  .pills {
    flex-wrap: wrap;
  }
  .pill {
    white-space: nowrap;
    height: var(--pill-height);
    padding: 0 var(--space-4);
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-surface-raised);
    color: var(--color-text);
    font: inherit;
  }
  .pill:hover:not(.active) {
    background: var(--color-surface-hover);
  }
  .pill.active {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .arrow {
    display: grid;
    place-items: center;
    width: var(--control-size);
    height: var(--control-size);
    border: none;
    border-radius: var(--radius-pill);
    background: none;
    color: var(--color-text-secondary);
  }
  .arrow:hover:not(:disabled) {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  .arrow:disabled {
    opacity: var(--gone-opacity);
  }
  .when {
    min-width: var(--status-width);
    text-align: center;
  }
  input {
    height: var(--pill-height);
    padding: 0 var(--space-4);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-surface-raised);
    color: var(--color-text);
    color-scheme: var(--color-scheme);
    font: inherit;
  }
  .to,
  .note,
  .empty,
  footer {
    color: var(--color-text-tertiary);
  }
  .note {
    margin: 0 0 var(--space-3);
  }
  .empty {
    max-width: var(--description-width);
  }
  .error {
    color: var(--color-danger);
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding-bottom: var(--space-6);
  }
  section {
    margin-bottom: var(--space-7);
    min-width: 0;
  }
  .tiles {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-4);
    margin: 0 0 var(--space-7);
  }
  .tiles div {
    flex: 1;
    min-width: var(--status-width-sm);
    padding: var(--space-4) var(--space-5);
    border: var(--border-width) solid var(--color-border);
    border-radius: var(--radius-lg);
    background: var(--color-surface);
  }
  dt {
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  dd {
    margin: 0;
    font-size: var(--font-size-xl);
    font-weight: var(--font-weight-heavy);
  }
  .columns {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(var(--stats-column), 1fr));
    column-gap: var(--space-7);
  }
  .more {
    margin-top: var(--space-3);
    padding: var(--space-2) var(--space-4);
    border: none;
    background: none;
    color: var(--color-text-secondary);
    font: inherit;
    font-weight: var(--font-weight-bold);
  }
  .more:hover {
    color: var(--color-text);
  }
  footer p {
    margin: 0 0 var(--space-2);
    font-size: var(--font-size-sm);
  }
  header button {
    white-space: nowrap;
  }
  header .pills {
    flex-wrap: nowrap;
  }
</style>
