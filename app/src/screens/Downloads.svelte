<script lang="ts">
  import { useMenus } from "../lib/entitymenu.svelte";
  import Said from "../components/Said.svelte";
  import { keep, kept } from "../lib/keep";
  import { onMount } from "svelte";
  import { ApiError, get, listen, post } from "../lib/api";
  import {
    hideRetried,
    formatBytes,
    formatEta,
    formatSpeed,
    JOB_LIMIT,
    jobFailure,
    jobView,
    sourceFromUrl,
    sourceName,
    upsertJob,
    mergeJobs,
  } from "../lib/jobs";
  import type { Health, Job, NameChanges, SubmitResult, Track } from "../lib/types";
  import { useLibrary } from "../lib/library.svelte";
  import { usePlayer } from "../lib/player.svelte";
  import Cover from "../components/Cover.svelte";
  import Icon from "../components/Icon.svelte";
  import RemoveSongsDialog from "../components/RemoveSongsDialog.svelte";
  import { Selection, onRowItself, selectionKeys, selectionTitle } from "../lib/selection.svelte";
  import { hasFile } from "../lib/track";

  let jobs = $state<Job[]>([]);
  let tracks = $state<Record<number, Track>>({});
  let problems = $state<string[]>([]);
  let loadError = $state<string | null>(null);

  // Null when the playback module is off.
  const player = usePlayer();

  let link = $state("");
  let busy = $state(false);
  /** Failed downloads whose raw error is showing. */
  let detailed = $state<Record<number, boolean>>({});
  let note = $state<{ kind: "info" | "error"; text: string } | null>(null);

  async function loadJobs() {
    try {
      const r = await get<{ jobs: Job[] }>(`/api/downloads/jobs?limit=${JOB_LIMIT}`);
      // Events that came in while the list loaded are kept (they're newer).
      // A tie goes to the list: removing a song cuts its job's link without
      // touching the job's time.
      const fetched = new Map(r.jobs.map((j) => [j.id, j.updated_at]));
      jobs = mergeJobs(r.jobs, jobs.filter((j) => j.updated_at > (fetched.get(j.id) ?? "")));
      loadError = null;
    } catch (e) {
      loadError = e instanceof Error ? e.message : String(e);
    }
  }

  async function loadHealth() {
    try {
      const h = await get<Health>("/health");
      problems = h.modules.downloads?.details.problems ?? [];
    } catch {
      /* the job list shows the connection problem */
    }
  }

  // Title and artist of finished songs come from their track.
  const requested = new Set<number>();
  $effect(() => {
    for (const j of jobs) {
      const id = j.track_id;
      if (id != null && !requested.has(id)) {
        requested.add(id);
        get<Track>(`/api/tracks/${id}`)
          .then((t) => {
            tracks[id] = t;
          })
          .catch(() => requested.delete(id));
      }
    }
  });

  // A failed job that was retried is replaced by its retry. A finished one
  // whose song has left the library goes too (Undo brings both back).
  const shown = $derived(hideRetried(jobs).filter((j) => j.status !== "done" || j.track_id != null));

  // Several rows can be picked, for the menu and the Delete key.
  const selection = new Selection<number>();
  const order = $derived(shown.map((j) => j.id));
  $effect(() => selection.keep(order));

  /** The library songs behind the picked rows, each once. */
  function songsOf(jobIds: number[]): Track[] {
    const picked = new Set(jobIds);
    const ids = new Set(shown.filter((j) => picked.has(j.id) && j.track_id != null).map((j) => j.track_id as number));
    return [...ids].map((id) => tracks[id]).filter((t) => t != null);
  }

  /** Songs waiting for "Remove from your library?". */
  let removeAsk = $state<{ ids: number[]; withFiles: number } | null>(null);

  function askRemove(ts: Track[]) {
    if (!library || !ts.length) return;
    removeAsk = { ids: ts.map((t) => t.id), withFiles: ts.filter(hasFile).length };
  }

  onMount(() => {
    loadJobs();
    loadHealth();
    const stop = listen<Job>(
      "/api/downloads/events",
      "job",
      (job) => {
        const before = jobs.find((j) => j.id === job.id);
        jobs = upsertJob(jobs, job);
        // A finished or failed job can change what's missing (tools re-checked).
        if (job.status === "failed" && before?.status !== "failed") loadHealth();
      },
      () => {
        loadJobs();
        loadHealth();
      },
    );
    return stop;
  });

  async function submit(target = link) {
    const url = target.trim();
    if (!url || busy) return;
    busy = true;
    note = null;
    try {
      const r = await post<SubmitResult>("/api/downloads", { url });
      if (r.result === "already_downloaded") {
        const t = r.track;
        note = { kind: "info", text: `Already in your library: ${t.title}${t.artist ? ` by ${t.artist}` : ""}.` };
      } else {
        jobs = upsertJob(jobs, r.job);
        if (r.result === "already_queued") note = { kind: "info", text: "That song is already in the queue." };
      }
      if (target === link) link = "";
    } catch (e) {
      note = { kind: "error", text: e instanceof ApiError ? e.message : String(e) };
      if (e instanceof ApiError && e.status === 503) loadHealth();
    } finally {
      busy = false;
    }
  }

  /** Plays a finished download, with the other finished ones queued after it. */
  function playTrack(trackId: number) {
    if (!player) return;
    const ids = shown
      .filter((x) => x.status === "done" && x.track_id != null)
      .map((x) => x.track_id as number);
    const unique = [...new Set(ids)];
    player.playTracks(unique, Math.max(0, unique.indexOf(trackId)), undefined, true);
  }

  /** The menu of the picked rows when the row is one of them, else of the row. */
  function jobMenu(e: MouseEvent, j: Job) {
    const ts = songsOf(selection.target(j.id, order));
    if (!ts.length) {
      void menus?.song(e, j.track_id != null ? { track_id: j.track_id, title: title(j) } : { url: j.url, title: title(j) });
      return;
    }
    const ids = ts.map((t) => t.id);
    void menus?.tracks(e, ts, {
      title: selectionTitle(ts.length),
      play: () => (ts.length === 1 ? playTrack(ids[0]) : player?.playTracks(ids)),
      end: [{ label: "Remove from library", run: () => askRemove(ts) }],
    });
  }

  /** Streams the pasted link without downloading it. */
  function streamLink() {
    const url = link.trim();
    if (!player || !url) return;
    player.playUrl(url);
  }

  function onPaste(e: ClipboardEvent) {
    // Pasting a link straight into the empty box starts it at once.
    const text = e.clipboardData?.getData("text") ?? "";
    if (!link.trim() && /^https?:\/\//.test(text.trim())) {
      e.preventDefault();
      link = text.trim();
      submit();
    }
  }

  // Absent when the screen is shown on its own (tests): Songs then has
  // nothing to reload.
  const library = (() => {
    try {
      return useLibrary();
    } catch {
      return null;
    }
  })();

  // A song removed, restored or changed anywhere: read the list and its songs again.
  let seenVersion = library?.version;
  $effect(() => {
    if (!library || library.version === seenVersion) return;
    seenVersion = library.version;
    requested.clear();
    void loadJobs();
  });

  /** Whether cleaning changed what the app shows. */
  function cleaned(n: NameChanges): boolean {
    const artist = n.cleaned.artists.length ? n.cleaned.artists.join(", ") : null;
    return n.original.title !== n.cleaned.title || n.original.artist !== artist;
  }

  const names = (s: { title: string; artists: string[] }) =>
    s.artists.length ? `${s.artists.join(", ")} — ${s.title}` : s.title;

  function original(n: NameChanges): string {
    const o = n.original;
    return o.artist ? `${o.artist} — ${o.title ?? ""}` : (o.title ?? "");
  }

  /** Undo the cleanup, or apply or dismiss the suggestion. */
  async function act(j: Job, action: "undo" | "apply" | "dismiss") {
    try {
      const r = await post<{ job: Job; track: Track }>(`/api/downloads/jobs/${j.id}/names`, { action });
      jobs = upsertJob(jobs, r.job);
      tracks[r.track.id] = r.track;
      library?.changed();
    } catch (e) {
      note = { kind: "error", text: e instanceof ApiError ? e.message : String(e) };
    }
  }

  function title(j: Job): string {
    const t = j.track_id != null ? tracks[j.track_id] : undefined;
    return t?.title ?? j.title ?? j.url;
  }

  function artist(j: Job): string | null {
    const t = j.track_id != null ? tracks[j.track_id] : undefined;
    return t?.artist ?? null;
  }

  // Null outside the shell; the right-click then does nothing.
  const menus = useMenus();
</script>

<div class="screen" data-scroll>
  <header>
    <h1>Downloads</h1>
    <form
      class="paste"
      onsubmit={(e) => {
        e.preventDefault();
        submit();
      }}
    >
      <input
        type="url"
        placeholder="Paste a YouTube, YouTube Music or SoundCloud link"
        aria-label="Song link"
        bind:value={link}
        onpaste={onPaste}
        spellcheck="false"
        autocomplete="off"
      />
      {#if player}
        <button class="secondary" type="button" disabled={!link.trim()} onclick={streamLink} title="Play this link without downloading it">
          <Icon name="play" size="sm" filled /> Play
        </button>
      {/if}
      <button class="primary" type="submit" disabled={busy || !link.trim()}>Download</button>
    </form>
    {#if note}
      <p class="note {note.kind}" role={note.kind === "error" ? "alert" : "status"}>{note.text}</p>
    {/if}
    {#if problems.length}
      <div class="warning" role="status">
        <Icon name="warning" size="sm" />
        <ul>
          {#each problems as p (p)}<li>{p}</li>{/each}
        </ul>
      </div>
    {/if}
  </header>

  {#if loadError}
    <p class="note error" role="alert"><Said text={loadError} /></p>
  {:else if shown.length === 0}
    <p class="empty">Nothing downloaded yet. Paste a link above to start.</p>
  {:else}
    <ul class="jobs">
      {#each shown as j, i (j.id)}
        {@const v = jobView(j)}
        {@const src = j.source ?? sourceFromUrl(j.url)}
        {@const playable = player != null && j.status === "done" && j.track_id != null}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
        <li
          class="job"
          class:selected={selection.has(j.id)}
          data-status={j.status}
          data-row={i}
          oncontextmenu={(e) => jobMenu(e, j)}
          onmousedown={(e) => selection.sweep(e, i, order)}
          onclick={(e) => onRowItself(e) && selection.click(e, j.id, order)}
          ondblclick={(e) => onRowItself(e) && playable && playTrack(j.track_id!)}
        >
          {#if playable}
            <button class="cover-play" title="Play" aria-label={`Play ${title(j)}`} onclick={() => playTrack(j.track_id!)}>
              <Cover trackId={j.track_id} />
              <span class="overlay"><Icon name="play" filled /></span>
            </button>
          {:else}
            <Cover trackId={j.status === "done" ? j.track_id : null} />
          {/if}
          <div class="text">
            <div class="title" title={title(j)}>{title(j)}</div>
            <div class="sub">
              {#if src}<span class="pill">{sourceName(src)}</span>{/if}
              {#if artist(j)}<span>{artist(j)}</span>{/if}
            </div>
            {#if j.status === "done" && j.copy_from && !j.duplicate}
              <p class="names">Age-restricted on YouTube, so it was downloaded from {j.copy_from}</p>
            {/if}
            {#if j.status === "done" && j.names}
              {@const n = j.names}
              {#if n.current === "suggestion" || (n.current === "cleaned" && cleaned(n))}
                <p class="names">
                  <span title={`Before: ${original(n)}`}>{n.current === "suggestion" ? "Suggestion applied" : "Cleaned up"}</span>
                  <button class="text-button" onclick={() => act(j, "undo")}>Undo</button>
                </p>
              {/if}
              {#if n.suggestion && n.suggestion_state === "pending" && n.current !== "suggestion"}
                <p class="names">
                  <span class="suggested" title={names(n.suggestion)}>Suggested: {names(n.suggestion)}</span>
                  <button class="text-button" onclick={() => act(j, "apply")}>Apply</button>
                  <button class="text-button" onclick={() => act(j, "dismiss")}>Dismiss</button>
                </p>
              {/if}
            {/if}
            {#if v.kind === "failed" && j.error}
              {@const why = jobFailure(j.error)}
              <p class="error-text">{why.text}</p>
              {#if why.raw}
                <button class="text-button" aria-expanded={!!detailed[j.id]} onclick={() => (detailed[j.id] = !detailed[j.id])}>Details</button>
                {#if detailed[j.id]}<p class="error-text raw">{why.raw}</p>{/if}
              {/if}
            {/if}
          </div>
          <div class="status tabular">
            {#if v.kind === "progress"}
              <div class="bar" role="progressbar" aria-label={v.label} aria-valuemin="0" aria-valuemax="100" aria-valuenow={v.progress != null ? Math.round(v.progress * 100) : undefined}>
                <div class="fill" class:unknown={v.progress == null} style:width={v.progress != null ? `${v.progress * 100}%` : null}></div>
              </div>
              <div class="meta">
                <span>{v.label}{v.progress != null && v.label === "Downloading" ? ` ${Math.round(v.progress * 100)}%` : ""}</span>
                <span>{[formatSpeed(j.speed), formatEta(j.eta)].filter(Boolean).join(" · ")}</span>
              </div>
            {:else if v.kind === "failed"}
              <div class="failed">
                <span class="danger">{v.label}</span>
                <button class="ghost" onclick={() => submit(j.url)} disabled={busy}>
                  <Icon name="retry" size="sm" /> Retry
                </button>
              </div>
            {:else}
              <span class="meta-text" class:done={v.kind === "done"}>{v.label}{v.kind === "done" && j.total_bytes ? ` · ${formatBytes(j.total_bytes)}` : ""}</span>
            {/if}
          </div>
          {#if menus && j.track_id != null}
            <button class="icon-button" title="More" aria-label={`More for ${title(j)}`} onclick={(e) => jobMenu(e, j)}>
              <Icon name="more" size="sm" />
            </button>
          {:else if menus}
            <span class="no-more"></span>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</div>

<svelte:window onkeydown={(e) => selectionKeys(e, selection, order, false, (ids) => askRemove(songsOf(ids)))} />

{#if removeAsk}
  <RemoveSongsDialog
    count={removeAsk.ids.length}
    withFiles={removeAsk.withFiles}
    onAnswer={(yes, deleteFiles) => {
      const ask = removeAsk;
      removeAsk = null;
      if (!yes || !ask) return;
      selection.clear();
      void library?.removeMany(ask.ids, ask.withFiles > 0 && !deleteFiles, deleteFiles);
    }}
  />
{/if}

<style>
  .screen {
    flex: 1;
    overflow-y: auto;
    padding: var(--space-6) var(--space-6) var(--space-8);
  }
  header {
    max-width: var(--content-max);
    margin-bottom: var(--space-6);
  }
  h1 {
    margin: 0 0 var(--space-5);
    font-size: var(--font-size-xxl);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
  }
  .paste {
    display: flex;
    gap: var(--space-3);
  }
  input {
    flex: 1;
    min-width: 0;
    height: var(--input-height);
    padding: 0 var(--space-5);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: var(--color-surface-raised);
    user-select: text;
  }
  .error-text.raw {
    color: var(--color-text-secondary);
    overflow-wrap: anywhere;
  }
  input::placeholder {
    color: var(--color-text-tertiary);
  }
  input:focus-visible {
    outline-offset: 0;
  }
  .primary {
    height: var(--input-height);
    padding: 0 var(--space-6);
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
    font-weight: var(--font-weight-bold);
  }
  .secondary {
    height: var(--input-height);
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    padding: 0 var(--space-5);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: transparent;
    font-weight: var(--font-weight-bold);
  }
  .secondary:hover:not(:disabled) {
    background: var(--color-surface-hover);
  }
  .secondary:disabled {
    color: var(--color-text-tertiary);
    cursor: default;
  }
  .cover-play {
    position: relative;
    padding: 0;
    border: none;
    background: transparent;
    border-radius: var(--radius-art);
  }
  .overlay {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    border-radius: var(--radius-art);
    background: var(--color-art-overlay);
    color: var(--color-on-overlay);
    opacity: 0;
    transition: opacity var(--duration-fast) var(--ease);
  }
  .cover-play:hover .overlay,
  .cover-play:focus-visible .overlay {
    opacity: 1;
  }
  .primary:hover:not(:disabled) {
    background: var(--color-primary-bg-hover);
  }
  .primary:disabled {
    background: var(--color-surface-active);
    color: var(--color-text-tertiary);
    cursor: default;
  }
  .note {
    margin: var(--space-4) 0 0;
    color: var(--color-text-secondary);
    user-select: text;
  }
  .note.error,
  .error-text,
  .danger {
    color: var(--color-danger);
  }
  .warning {
    display: flex;
    gap: var(--space-3);
    margin-top: var(--space-4);
    padding: var(--space-4) var(--space-5);
    border-radius: var(--radius-md);
    background: var(--color-warning-bg);
    color: var(--color-warning);
    user-select: text;
  }
  .warning ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .empty {
    color: var(--color-text-tertiary);
  }
  .jobs {
    list-style: none;
    margin: 0;
    padding: 0;
    max-width: var(--content-max);
  }
  .job {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    min-height: var(--row-height);
    padding: var(--space-3);
    border-radius: var(--radius-md);
    transition: background var(--duration-fast) var(--ease);
  }
  .job:hover {
    background: var(--color-surface-hover);
  }
  .job.selected {
    background: var(--color-surface-active);
  }
  .job.selected .pill {
    background: var(--color-surface-hover);
  }
  /* Keeps the status column in line on rows with no menu button. */
  .no-more {
    flex: none;
    width: var(--control-size);
  }
  .text {
    flex: 1;
    min-width: 0;
  }
  .title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: var(--font-weight-medium);
  }
  .job[data-status="queued"] .title,
  .job[data-status="downloading"] .title {
    color: var(--color-text-secondary);
  }
  .sub {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .pill {
    padding: 0 var(--space-3);
    border-radius: var(--radius-pill);
    background: var(--color-surface-active);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-medium);
  }
  .error-text {
    margin: var(--space-2) 0 0;
    font-size: var(--font-size-sm);
    white-space: pre-wrap;
    user-select: text;
  }
  .status {
    flex: none;
    width: var(--status-width);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .bar {
    height: var(--progress-height);
    border-radius: var(--radius-pill);
    background: var(--color-progress-track);
    overflow: hidden;
  }
  .fill {
    height: 100%;
    background: var(--color-progress-fill);
    transition: width var(--duration-normal) var(--ease);
  }
  .fill.unknown {
    width: 30%;
    opacity: 0.5;
  }
  .meta {
    display: flex;
    justify-content: space-between;
    gap: var(--space-3);
    margin-top: var(--space-2);
    white-space: nowrap;
  }
  .meta-text.done {
    color: var(--color-text-tertiary);
  }
  .failed {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .icon-button {
    flex: none;
    width: var(--control-size);
    height: var(--control-size);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-tertiary);
    opacity: 0;
    transition: opacity var(--duration-fast) var(--ease);
  }
  .job:hover .icon-button,
  .icon-button:focus-visible {
    opacity: 1;
  }
  .icon-button:hover {
    color: var(--color-text);
    background: var(--color-surface-active);
  }
  .ghost {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    height: var(--button-height);
    padding: 0 var(--space-4);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: transparent;
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
  }
  .ghost:hover:not(:disabled) {
    background: var(--color-surface-hover);
  }
  .names {
    display: flex;
    align-items: baseline;
    gap: var(--space-3);
    margin: var(--space-1) 0 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
    min-width: 0;
  }
  .suggested {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--color-text-secondary);
  }
  .text-button {
    flex: none;
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-secondary);
    font: inherit;
    font-weight: var(--font-weight-medium);
    cursor: pointer;
  }
  .text-button:hover {
    color: var(--color-text);
    text-decoration: underline;
  }
</style>
