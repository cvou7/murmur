<script lang="ts">
  // Bringing your Last.fm or ListenBrainz listening history into Murmur's play log.
  // 1. Fetch it from Last.fm (saved only inside the Last.fm module).
  // 2. See how it matches your library: exact matches only, never a guess.
  //    What doesn't match is kept by name and flagged, not thrown away.
  // 3. Import. Plays Murmur already logged itself aren't added twice, and
  //    MusicBee's totals and Last.fm's plays of one song count once (the
  //    larger). Undo takes the imported plays back out.
  import Said from "./Said.svelte";
  import { formatDate } from "../lib/dates";
  import { onMount } from "svelte";
  import StickyGlass from "./StickyGlass.svelte";
  import Loading from "./Loading.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import { usePlayer } from "../lib/player.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import * as lf from "../lib/lastfm";
  import type { View } from "../lib/view.svelte";

  let { view, service }: { view: View; service: lf.Service } = $props();
  const name = $derived(lf.NAMES[service]);
  const player = usePlayer();
  const library = useLibrary();

  let st = $state<lf.Status | null>(null);
  let summary = $state<lf.Summary | null>(null);
  let outcome = $state<lf.Outcome | null>(null);
  let error = $state<string | null>(null);
  let step = $state<"" | "reading" | "working">("");
  let progress = $state<{ done: number; total: number } | null>(null);
  let confirmUndo = $state(false);
  let showUnmatched = $state(false);
  let timer: ReturnType<typeof setTimeout> | null = null;

  const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));
  const n = (x: number) => x.toLocaleString();
  const fetching = $derived(st?.fetch.state === "running");
  const imported = $derived(st?.last_import && !st.last_import.undone_at ? st.last_import : null);

  async function load() {
    try {
      const before = st?.fetch.state;
      st = await lf.status(service);
      if (st.fetch.state === "running") timer = setTimeout(load, 1000);
      else if (before === "running" || (!summary && st.history.count > 0)) await look();
    } catch (e) {
      error = msg(e);
    }
  }

  /** How the fetched history matches, then what the play log would do. */
  async function look() {
    if (!st || st.history.count === 0) {
      summary = null;
      outcome = null;
      return;
    }
    step = "reading";
    progress = null;
    try {
      summary = await lf.summary(service);
      outcome = player ? await lf.preview(service, (done, total) => (progress = { done, total })) : null;
      error = null;
    } catch (e) {
      error = msg(e);
    } finally {
      step = "";
      progress = null;
    }
  }

  async function fetchNow(full: boolean) {
    error = null;
    outcome = null;
    try {
      st = await lf.fetchHistory(service, full);
      if (timer) clearTimeout(timer);
      timer = setTimeout(load, 700);
    } catch (e) {
      error = msg(e);
    }
  }

  async function stop() {
    try {
      st = await lf.stopFetch(service);
    } catch (e) {
      error = msg(e);
    }
  }

  async function doImport() {
    if (!player) return;
    step = "working";
    error = null;
    try {
      await lf.run(service, !!imported, (done, total) => (progress = { done, total }));
      await player.loadPlays();
      library.changed();
      library.notice = `Imported your ${name} history.`;
      st = await lf.status(service);
      await look();
    } catch (e) {
      error = `Nothing was imported: ${msg(e)}`;
    } finally {
      step = "";
      progress = null;
    }
  }

  async function answerUndo(yes: boolean) {
    confirmUndo = false;
    if (!yes) return;
    step = "working";
    try {
      await lf.undo(service);
      await player?.loadPlays();
      library.changed();
      library.notice = `The ${name} import is undone.`;
      st = await lf.status(service);
      await look();
    } catch (e) {
      error = msg(e);
    } finally {
      step = "";
    }
  }

  onMount(() => {
    void load();
    return () => {
      if (timer) clearTimeout(timer);
    };
  });
</script>

{#if !st}
  {#if error}<p class="error" role="alert"><Said text={error} /></p>{:else}<Loading />{/if}
{:else if !st.connected}
  <div class="box">
    <p>{name} isn't connected. Connect your account in Settings first.</p>
    <button class="ghost" onclick={() => view.go("settings")}>Open Settings</button>
  </div>
{:else}
  {#if imported}
    <div class="done">
      <div>
        <strong>Imported from {name} {formatDate(imported.imported_at)}</strong>
        <span class="detail">{n(imported.added)} plays added{#if imported.unmatched}, {n(imported.unmatched)} kept by name{/if}</span>
      </div>
      <button class="ghost" disabled={step !== ""} onclick={() => (confirmUndo = true)}>Undo import</button>
    </div>
  {/if}

  <div class="fetch">
    <span class="label">Your {name} history</span>
    <span class="detail">
      {#if fetching}
        Fetching… page {st.fetch.page} of {st.fetch.pages || "?"}, {n(st.fetch.fetched)} plays so far
      {:else if st.history.count > 0}
        {n(st.history.count)} plays fetched. Fetching again only gets what's new.
      {:else}
        Nothing fetched yet. This reads your history from {name} and keeps it here; it isn't added to your play log until you import it below.
      {/if}
    </span>
    <div class="row">
      {#if fetching}
        <Loading label="Fetching your history" />
        <button class="ghost" onclick={stop}>Stop</button>
      {:else}
        <button class="ghost" disabled={step !== ""} onclick={() => fetchNow(false)}>{st.history.count > 0 ? "Fetch what's new" : "Fetch my history"}</button>
        {#if st.history.count > 0}<button class="text-button" disabled={step !== ""} onclick={() => fetchNow(true)}>Fetch everything again</button>{/if}
      {/if}
    </div>
    {#if st.fetch.state === "failed" && st.fetch.error}<p class="error" role="alert"><Said text={st.fetch.error} /> What was fetched so far is kept.</p>{/if}
  </div>

  {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
  {#if step === "reading"}
    <Loading label="Matching to your library" />
  {/if}

  {#if summary && !fetching}
    {@const s = summary}
    <div class="summary">
      <h2>What comes over</h2>
      <p class="matched tabular">
        <strong>{n(s.total)} plays</strong> of {n(s.songs)} songs{#if s.first && s.last}, {formatDate(s.first)} to {formatDate(s.last)}{/if}.
        {n(s.matched)} match a song in your library.
        {#if s.unmatched}{n(s.unmatched)} don't match any, {/if}{#if s.ambiguous}{n(s.ambiguous)} fit more than one song, {/if}{#if s.unmatched || s.ambiguous}and are kept by name, flagged as not matched. Nothing is guessed.{/if}
      </p>
      {#if outcome}
        <p class="matched tabular">
          Adds <strong>{n(outcome.added)}</strong> plays to your play log{#if outcome.in_own_log}; {n(outcome.in_own_log)} are plays Murmur already logged itself{/if}{#if outcome.already_imported}; {n(outcome.already_imported)} were imported before{/if}.
          {#if outcome.songs_with_other_totals}Songs with play counts from MusicBee keep the larger of the two counts, so nothing counts twice.{/if}
        </p>
      {/if}
      {#if s.unmatched_top.length || s.ambiguous_top.length}
        <button class="text-button" onclick={() => (showUnmatched = !showUnmatched)}>{showUnmatched ? "Hide" : "Show"} songs that didn't match</button>
        {#if showUnmatched}
          <ul class="list">
            {#each s.unmatched_top as t (t.artist + t.title)}
              <li><span>{t.artist} – {t.title}</span><span class="detail">{n(t.plays)}×</span></li>
            {/each}
            {#each s.ambiguous_top as t (t.artist + t.title)}
              <li><span>{t.artist} – {t.title}</span><span class="detail">{n(t.plays)}× · more than one song fits</span></li>
            {/each}
          </ul>
          <p class="detail">The most played ones are shown. Add the song to your library and import again to match it.</p>
        {/if}
      {/if}
      <div class="go">
        <StickyGlass />
        <button class="primary" disabled={step !== "" || !player || !outcome || outcome.added === 0} onclick={doImport}>
          {step === "working" ? `Importing…${progress ? ` ${n(progress.done)} of ${n(progress.total)}` : ""}` : "Import"}
        </button>
        <span class="detail">{player ? "You can undo it afterwards." : "Playback is off, so there's no play log to add to."}</span>
      </div>
    </div>
  {/if}
{/if}

{#if confirmUndo}
  <ConfirmDialog
    title={`Undo the ${name} import?`}
    note="The plays it added come out of your play log. Plays Murmur logged itself stay."
    confirm="Undo import"
    onAnswer={answerUndo}
  />
{/if}

<style>
  .box,
  .done,
  .fetch {
    margin-top: var(--space-6);
  }
  .box {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--space-3);
  }
  .done {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-4);
    border: var(--border-width) solid var(--color-border);
    border-radius: var(--radius-md);
  }
  .fetch {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    margin-top: var(--space-3);
  }
  .label {
    font-weight: var(--font-weight-medium);
  }
  .detail {
    display: block;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .error {
    color: var(--color-warning);
  }
  .summary {
    margin-top: var(--space-6);
  }
  h2 {
    margin: 0 0 var(--space-3);
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .matched {
    margin: 0 0 var(--space-3);
  }
  .list {
    list-style: none;
    margin: var(--space-3) 0;
    padding: 0;
    font-size: var(--font-size-sm);
  }
  .list li {
    display: flex;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-1) 0;
  }
  .go {
    position: sticky;
    bottom: 0;
    display: flex;
    align-items: center;
    gap: var(--space-4);
    margin-top: var(--space-6);
    padding: var(--space-4) 0;
    border-top: var(--border-width) solid var(--color-border);
    background: var(--color-sticky);
  }
  .ghost,
  .primary {
    height: var(--button-height);
    padding: 0 var(--space-5);
    border-radius: var(--radius-pill);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
  }
  .ghost {
    border: var(--border-width) solid var(--color-border-strong);
    background: transparent;
  }
  .ghost:hover:not(:disabled) {
    background: var(--color-surface-hover);
  }
  .primary {
    border: none;
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .primary:hover:not(:disabled) {
    background: var(--color-primary-bg-hover);
  }
  .text-button {
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-secondary);
    font: inherit;
    font-size: var(--font-size-sm);
    cursor: pointer;
  }
  .text-button:hover:not(:disabled) {
    color: var(--color-text);
    text-decoration: underline;
  }
</style>
