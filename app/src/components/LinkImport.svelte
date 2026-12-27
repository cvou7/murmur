<script lang="ts">
  // Importing a playlist from a link. Paste a YouTube,
  // SoundCloud, Spotify or Apple Music link; Murmur reads it, matches each
  // song exactly (library first, then the song's own stream, YouTube Music,
  // SoundCloud), and shows the result. Nothing is guessed and nothing is
  // saved until Import. Undo removes the playlist and the streaming entries
  // it added.
  // A YouTube Music or SoundCloud playlist (with search on) needs no review:
  // its songs are native, so the copy is made at once and opened
  // . Spotify and Apple Music keep the review.
  import Said from "./Said.svelte";
  import { formatDateTime } from "../lib/dates";
  import { onDestroy, onMount, tick } from "svelte";
  import Loading from "./Loading.svelte";
  import Cover from "./Cover.svelte";
  import RowMenu, { divider, type MenuEntry } from "./RowMenu.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import { formatTime } from "../lib/player.svelte";
  import * as pi from "../lib/playlistimport";
  import { linkIntent } from "../lib/linkintent.svelte";
  import { copySitePlaylist, sitePlaylistOf } from "../lib/sitecopy";
  import type { View } from "../lib/view.svelte";

  let { view, searchOn = true }: { view: View; searchOn?: boolean } = $props();
  const library = useLibrary();
  const playlists = usePlaylists();

  let link = $state("");
  let job = $state<pi.Job | null>(null);
  let review = $state<pi.Review | null>(null);
  let rows = $state<pi.Row[]>([]);
  let name = $state("");
  let error = $state<string | null>(null);
  let working = $state(false);
  let recent = $state<pi.Import[]>([]);
  let undoing = $state<pi.Import | null>(null);
  let menu = $state<{ x: number; y: number; row: pi.Row; items: MenuEntry[] } | null>(null);
  /** The row whose search words are being changed. */
  let asking = $state<{ row: pi.Row; q: string; mode: "search" | "link" } | null>(null);
  let finding = $state<{ done: number; total: number } | null>(null);
  let list = $state<HTMLDivElement | undefined>();
  let timer: ReturnType<typeof setTimeout> | null = null;
  /** Goes up when a new read starts, so an old lookup stops. */
  let run = 0;

  const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));
  const reading = $derived(job?.state === "reading");
  const c = $derived(pi.counts(rows));

  onMount(loadRecent);

  // Handed a link (pasted in search) or asked to import one (+ menu).
  let handled = 0;
  let box = $state<HTMLInputElement | undefined>();
  $effect(() => {
    const n = linkIntent.n;
    if (n === handled) return;
    handled = n;
    const l = linkIntent.link;
    linkIntent.link = "";
    if (l) {
      link = l;
      if (job?.state === "reading") pi.cancel(job.id).catch(() => undefined);
      void start();
    } else {
      tick().then(() => box?.focus());
    }
  });
  onDestroy(() => {
    run++;
    if (timer) clearTimeout(timer);
    if (job?.state === "reading") pi.cancel(job.id).catch(() => undefined);
  });

  async function loadRecent() {
    try {
      recent = await pi.recent();
    } catch {
      /* the box just doesn't show */
    }
  }

  async function start() {
    error = null;
    review = null;
    rows = [];
    finding = null;
    run++;
    const site = searchOn && playlists ? sitePlaylistOf(link) : null;
    if (site && playlists) {
      working = true;
      const made = await copySitePlaylist(playlists, site, { recordImport: true });
      working = false;
      if (made) {
        link = "";
        await loadRecent();
        view.openPlaylist({ id: made.id, name: made.name });
      }
      return;
    }
    try {
      job = await pi.read(link);
      poll();
    } catch (e) {
      error = msg(e);
    }
  }

  async function poll() {
    if (!job) return;
    try {
      job = await pi.job(job.id);
    } catch (e) {
      error = msg(e);
      job = null;
      return;
    }
    if (job.state === "reading") {
      timer = setTimeout(poll, 600);
      return;
    }
    if (job.state === "failed") error = job.error;
    if (job.state === "done" && job.review) {
      review = job.review;
      name = review.title;
      rows = pi.firstRows(review, searchOn);
      await tick();
      list?.scrollIntoView({ behavior: "smooth", block: "start" });
      findAll();
    }
  }

  async function stop() {
    if (job?.state === "reading") {
      await pi.cancel(job.id).catch(() => undefined);
      if (timer) clearTimeout(timer);
      job = null;
    }
    run++;
    finding = null;
    for (const r of rows) r.finding = false;
  }

  /** Looks up every song that needs the sites, three at a time. */
  async function findAll() {
    const mine = run;
    const todo = rows.filter((r) => r.finding);
    if (!todo.length) return;
    finding = { done: 0, total: todo.length };
    let next = 0;
    const worker = async () => {
      while (next < todo.length && mine === run) {
        const r = todo[next++];
        try {
          await pi.find(r);
        } catch {
          r.finding = false;
        }
        if (mine === run && finding) finding = { done: finding.done + 1, total: finding.total };
      }
    };
    await Promise.all([worker(), worker(), worker()]);
    if (mine === run) finding = null;
  }

  async function searchAgain() {
    if (!asking) return;
    const { row, q, mode } = asking;
    asking = null;
    if (!q.trim()) return;
    row.finding = true;
    if (mode === "link") {
      try {
        await pi.useLink(row, q);
      } catch (e) {
        error = msg(e);
      } finally {
        row.finding = false;
      }
      return;
    }
    row.options = row.options.filter((o) => o.kind === "library" || o.song === (row.choice as pi.Option | null)?.song);
    try {
      await pi.find(row, q.trim(), { all: true });
    } catch (e) {
      error = msg(e);
      row.finding = false;
    }
  }

  function optionLabel(o: pi.Option): string {
    const where = o.kind === "library" ? (o.song.downloaded ? "Library" : "Library (streaming)") : o.kind === "stream" && o.manual ? "Your link" : o.own ? `Its own ${o.site === "youtube" ? "YouTube" : "SoundCloud"} upload` : o.site === "youtube" ? "YouTube Music" : "SoundCloud";
    const who = o.song.artist ? ` · ${o.song.artist}` : "";
    const len = o.song.duration != null ? ` · ${formatTime(o.song.duration)}` : "";
    return `${where}: ${o.song.title}${who}${len}`;
  }

  const same = (a: pi.Choice | null, o: pi.Option) =>
    !!a &&
    a.kind === o.kind &&
    (a.kind === "library" ? a.song.track_id === (o as Extract<pi.Option, { kind: "library" }>).song.track_id : a.kind === "stream" && a.song.url === (o as Extract<pi.Option, { kind: "stream" }>).song.url);

  function openMenu(e: MouseEvent, row: pi.Row) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const items: MenuEntry[] = [
      ...row.options.map((o) => ({
        label: optionLabel(o),
        checked: same(row.choice, o),
        run: () => {
          row.choice = o;
          row.picked = true;
        },
      })),
      divider,
      ...(searchOn && !row.item.unavailable
        ? [{ label: "Search with other words…", run: () => (asking = { row, q: pi.query(row.item), mode: "search" }) }]
        : []),
      { label: "Use a YouTube or SoundCloud link…", run: () => (asking = { row, q: "", mode: "link" }) },
      {
        label: "Leave out",
        checked: row.choice?.kind === "skip",
        run: () => {
          row.choice = { kind: "skip" };
          row.picked = true;
        },
      },
    ];
    menu = { x: r.left, y: r.bottom + 4, row, items };
  }

  async function doImport() {
    if (!review) return;
    working = true;
    error = null;
    try {
      const imp = await pi.save(review, rows, name, {
        addMany: (songs) => library.addMany(songs),
        playlistNames: () => playlists?.list.map((p) => p.name) ?? [],
      });
      await playlists?.load();
      library.changed();
      const left = imp.record.left_out.length;
      library.notice = `Imported ${imp.record.name}: ${imp.record.songs} songs${left ? `, ${left} left out` : ""}.`;
      review = null;
      rows = [];
      link = "";
      job = null;
      await loadRecent();
      view.openPlaylist({ id: imp.record.playlist_id, name: imp.record.name });
    } catch (e) {
      error = `Nothing was imported: ${msg(e)}`;
    } finally {
      working = false;
    }
  }

  async function answerUndo(yes: boolean) {
    const imp = undoing;
    undoing = null;
    if (!yes || !imp) return;
    working = true;
    try {
      await pi.undo(imp);
      view.forgetPlaylist(imp.record.playlist_id, "import");
      await playlists?.load();
      library.changed();
      library.notice = `The import of ${imp.record.name} is undone.`;
      await loadRecent();
    } catch (e) {
      error = msg(e);
    } finally {
      working = false;
    }
  }

  const statusOf = (r: pi.Row) => pi.status(r);
</script>

<div class="paste">
  <label>
    <span class="label">Playlist link</span>
    <span class="detail">
      From YouTube, YouTube Music, SoundCloud, Spotify or Apple Music (playlists and albums). Spotify and Apple Music
      playlists have to be public; YouTube and SoundCloud ones public, unlisted or shared by link.
    </span>
    <span class="row">
      <input
        type="text"
        bind:value={link}
        bind:this={box}
        placeholder="https://open.spotify.com/playlist/…"
        spellcheck="false"
        onkeydown={(e) => e.key === "Enter" && link.trim() && !reading && start()}
      />
      {#if reading}
        <button class="ghost" onclick={stop}>Cancel</button>
      {:else}
        <button class="ghost" disabled={!link.trim() || working} onclick={start}>Read playlist</button>
      {/if}
    </span>
  </label>
  {#if reading && job}
    <p class="progress detail">
      <Loading label="Reading the playlist" />
      {#if job.total}Reading {job.done.toLocaleString()} of {job.total.toLocaleString()} songs{:else}Reading the playlist{/if}
    </p>
  {/if}
</div>

{#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}

{#if !review && recent.length}
  <div class="recent">
    {#each recent as imp (imp.id)}
      <div class="done">
        <div>
          <strong>Imported {imp.record.name} {formatDateTime(imp.imported_at)}</strong>
          <span class="detail">
            {imp.record.songs} songs from {imp.record.site}{#if imp.record.left_out.length}, {imp.record.left_out.length} left out{/if}
          </span>
        </div>
        <button class="ghost" disabled={working} onclick={() => (undoing = imp)}>Undo import</button>
      </div>
    {/each}
  </div>
{/if}

{#if review}
  <div class="summary" bind:this={list}>
    <div class="head">
      <Cover src={review.cover} size="md" />
      <div class="about">
        <input class="name" bind:value={name} aria-label="Playlist name" spellcheck="false" />
        <span class="detail">
          {review.site_name}{#if review.owner} · {review.owner}{/if} · {review.items.length.toLocaleString()} songs read
        </span>
      </div>
    </div>
    {#if review.notice}<p class="warning">{review.notice}</p>{/if}
    <p class="counts tabular">
      {c.matched} matched{#if c.pick} · {c.pick} to pick{/if}{#if c.missing} · {c.missing} not found{/if}{#if c.skip} · {c.skip} left out{/if}
      {#if finding}
        <span class="detail"> · <Loading label="Looking songs up" /> Looking up {finding.done} of {finding.total} on YouTube Music and SoundCloud</span>
      {/if}
    </p>
    {#if !searchOn && rows.some((r) => !r.choice && !r.options.length && !r.item.unavailable)}
      <p class="detail">Search is turned off, so songs that aren't in your library can't be looked up on YouTube Music or SoundCloud.</p>
    {/if}

    <ol class="songs">
      {#each rows as r (r.item.index)}
        {@const s = statusOf(r)}
        <li class:quiet={s === "skip" || s === "missing"}>
          <span class="n tabular">{r.item.index + 1}</span>
          <span class="song">
            <span class="title">{r.item.unavailable ? "Unavailable song" : r.item.title}</span>
            <span class="detail">
              {#if r.item.unavailable}The site no longer shows this song (private or deleted).{:else}{r.item.artist ?? ""}{#if r.item.protected} · protected on SoundCloud{/if}{/if}
            </span>
          </span>
          <span class="len tabular detail">{r.item.duration != null ? formatTime(r.item.duration) : ""}</span>
          {#if asking && asking.row === r}
            <span class="ask">
              <!-- svelte-ignore a11y_autofocus -->
              <input
                bind:value={asking.q}
                autofocus
                aria-label={asking.mode === "link" ? "Song link" : "Search for"}
                placeholder={asking.mode === "link" ? "Paste a YouTube or SoundCloud song link" : undefined}
                onkeydown={(e) => {
                  if (e.key === "Enter") searchAgain();
                  if (e.key === "Escape") asking = null;
                }}
              />
              <button class="ghost small" onclick={searchAgain}>{asking.mode === "link" ? "Use" : "Search"}</button>
            </span>
          {:else if s === "finding"}
            <span class="status"><Loading label="Looking it up" /></span>
          {:else}
            <button
              class="status {s}"
              aria-haspopup="menu"
              title={r.choice && r.choice.kind !== "skip" ? optionLabel(r.choice) : undefined}
              onclick={(e) => openMenu(e, r)}
            >
              {pi.STATUS_LABEL[s]}
            </button>
          {/if}
        </li>
      {/each}
    </ol>

    <div class="go">
      <button class="primary" disabled={working || c.matched === 0 || !name.trim()} onclick={doImport}>
        {working ? "Importing…" : "Import"}
      </button>
      <span class="detail">
        {#if c.pick + c.missing + c.finding > 0}Songs still to pick, not found or being looked up are left out and listed.{:else}You can undo it afterwards.{/if}
      </span>
    </div>
  </div>
{/if}

{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
{/if}
{#if undoing}
  <ConfirmDialog
    title={`Undo the import of ${undoing.record.name}?`}
    note="The playlist is removed, and songs it added to your library go too, unless you've downloaded them or put them in another playlist since. No files are touched."
    confirm="Undo import"
    onAnswer={answerUndo}
  />
{/if}

<style>
  .paste {
    margin-top: var(--space-6);
  }
  label {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  .label {
    font-weight: var(--font-weight-medium);
  }
  .detail {
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  .row {
    display: flex;
    gap: var(--space-2);
    margin-top: var(--space-1);
  }
  input {
    flex: 1;
    min-width: 0;
    height: var(--button-height);
    padding: 0 var(--space-3);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    color: var(--color-text);
    font: inherit;
    font-size: var(--font-size-sm);
  }
  .progress {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin: var(--space-3) 0 0;
  }
  .recent {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin-top: var(--space-6);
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
  .done > div {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  .summary {
    margin-top: var(--space-6);
    padding-top: var(--space-5);
    border-top: var(--border-width) solid var(--color-border);
  }
  .head {
    display: flex;
    align-items: center;
    gap: var(--space-4);
  }
  .about {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  .name {
    flex: none;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .counts {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-1);
    margin: var(--space-4) 0 var(--space-2);
  }
  .songs {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .songs li {
    display: grid;
    grid-template-columns: var(--space-7) minmax(0, 1fr) auto auto;
    align-items: center;
    gap: var(--space-3);
    min-height: var(--row-height);
    border-bottom: var(--border-width) solid var(--color-border);
  }
  .songs li.quiet .title {
    color: var(--color-text-tertiary);
  }
  .n {
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
    text-align: right;
  }
  .song {
    display: flex;
    flex-direction: column;
    min-width: 0;
    padding: var(--space-1) 0;
  }
  .song > span {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .status {
    min-width: var(--status-width-sm);
    height: var(--button-height);
    padding: 0 var(--space-3);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: transparent;
    font-size: var(--font-size-sm);
    text-align: center;
  }
  span.status {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border-color: transparent;
  }
  .status:hover:not(:disabled) {
    background: var(--color-surface-hover);
  }
  .status.pick {
    border-color: var(--color-warning);
    color: var(--color-warning);
  }
  .status.missing,
  .status.skip {
    color: var(--color-text-tertiary);
  }
  .ask {
    grid-column: 3 / span 2;
    display: flex;
    gap: var(--space-2);
    min-width: var(--list-search-width);
  }
  .go {
    position: sticky;
    bottom: 0;
    display: flex;
    align-items: center;
    gap: var(--space-4);
    margin-top: var(--space-4);
    padding: var(--space-4) 0;
    border-top: var(--border-width) solid var(--color-border);
    background: var(--color-surface);
  }
  .ghost,
  .primary {
    flex: none;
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
  .ghost.small {
    padding: 0 var(--space-3);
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
  .warning {
    margin: var(--space-3) 0 0;
    color: var(--color-warning);
    font-size: var(--font-size-sm);
  }
  .error {
    margin-top: var(--space-4);
    color: var(--color-danger);
    font-size: var(--font-size-sm);
  }
  button:disabled {
    opacity: 0.5;
    cursor: default;
  }
</style>
