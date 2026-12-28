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
  import StickyGlass from "./StickyGlass.svelte";
  import Loading from "./Loading.svelte";
  import Cover from "./Cover.svelte";
  import ImportRow from "./ImportRow.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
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
  let finding = $state<{ done: number; total: number } | null>(null);
  let list = $state<HTMLDivElement | undefined>();
  /** Which songs the list shows; "unfound" is to pick, not found and still looking. */
  type Show = "all" | "matched" | "pick" | "missing" | "skip" | "unfound";
  let show = $state<Show>("all");
  /** Songs the user changed while the list was narrowed: they stay in sight. */
  let changed = $state<number[]>([]);
  let asking = $state(false);
  let timer: ReturnType<typeof setTimeout> | null = null;
  /** Goes up when a new read starts, so an old lookup stops. */
  let run = 0;

  const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));
  const reading = $derived(job?.state === "reading");
  const c = $derived(pi.counts(rows));
  const unfound = $derived(c.pick + c.missing + c.finding);

  function inView(r: pi.Row, v: Show): boolean {
    const s = pi.status(r);
    if (v === "all") return true;
    if (v === "matched") return s === "library" || s === "youtube" || s === "soundcloud";
    if (v === "unfound") return s === "pick" || s === "missing" || s === "finding";
    return s === v;
  }
  const shown = $derived(rows.filter((r) => inView(r, show) || changed.includes(r.item.index)));

  /** Narrows the list to one count's songs; the same one again shows all. */
  function narrow(v: Show) {
    show = show === v ? "all" : v;
    changed = [];
  }

  const chips = $derived(
    (
      [
        ["matched", c.matched, "matched"],
        ["pick", c.pick, "to pick"],
        ["missing", c.missing, "not found"],
        ["skip", c.skip, "left out"],
      ] as const
    ).filter(([v, n]) => n > 0 || show === v),
  );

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
    show = "all";
    changed = [];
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

  async function doImport() {
    asking = false;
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
      const left = pi.notFound(imp.record).length;
      library.notice = `Imported ${imp.record.name}: ${imp.record.songs} songs${left ? `, ${left} not found` : ""}.`;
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
            {imp.record.songs} songs from {imp.record.site}{#if pi.notFound(imp.record).length}, {pi.notFound(imp.record).length} not found{/if}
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
    <div class="counts tabular" role="group" aria-label="Show songs">
      <button class="chip" class:chosen={show === "all"} aria-pressed={show === "all"} onclick={() => narrow("all")}>
        All {rows.length.toLocaleString()}
      </button>
      {#each chips as [v, n, label] (v)}
        {@const on = show === v || (show === "unfound" && (v === "pick" || v === "missing"))}
        <button class="chip {v}" class:chosen={on} aria-pressed={on} onclick={() => narrow(v)}>
          {n.toLocaleString()} {label}
        </button>
      {/each}
      {#if finding}
        <span class="detail"><Loading label="Looking songs up" /> Looking up {finding.done} of {finding.total} on YouTube Music and SoundCloud</span>
      {/if}
    </div>
    {#if !searchOn && rows.some((r) => !r.choice && !r.options.length && !r.item.unavailable)}
      <p class="detail">Search is turned off, so songs that aren't in your library can't be looked up on YouTube Music or SoundCloud.</p>
    {/if}

    <ol class="songs">
      {#each shown as r (r.item.index)}
        <ImportRow
          row={r}
          {searchOn}
          last={{
            label: "Leave out",
            checked: r.choice?.kind === "skip",
            run: () => {
              r.choice = { kind: "skip" };
              r.picked = true;
              changed.push(r.item.index);
            },
          }}
          onPicked={() => changed.push(r.item.index)}
          onError={(e) => (error = msg(e))}
        />
      {/each}
    </ol>
    {#if !shown.length}
      <p class="detail">No songs here now.</p>
    {/if}

    <div class="go">
      <StickyGlass />
      <button
        class="primary"
        disabled={working || c.matched === 0 || !name.trim()}
        onclick={() => (unfound ? (asking = true) : doImport())}
      >
        {working ? "Importing…" : "Import"}
      </button>
      <span class="detail">
        You can undo it afterwards.
      </span>
    </div>
  </div>
{/if}

{#if asking}
  <ConfirmDialog
    title={`Import without ${unfound.toLocaleString()} ${unfound === 1 ? "song" : "songs"}?`}
    note={`${[c.pick && `${c.pick} still to pick`, c.missing && `${c.missing} not found`, c.finding && `${c.finding} still being looked up`].filter(Boolean).join(", ")}. The playlist keeps a note of them, so you can find them later.`}
    confirm="Import anyway"
    cancel="Look at them"
    tone="primary"
    onAnswer={(yes) => {
      if (yes) return void doImport();
      asking = false;
      show = "unfound";
      changed = [];
      list?.scrollIntoView({ behavior: "smooth", block: "start" });
    }}
  />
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
    gap: var(--space-2);
    margin: var(--space-4) 0 var(--space-2);
  }
  .chip {
    height: var(--button-height);
    padding: 0 var(--space-4);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: transparent;
    font-size: var(--font-size-sm);
  }
  .chip:hover {
    background: var(--color-surface-hover);
  }
  .chip.pick,
  .chip.missing {
    border-color: var(--color-warning);
    color: var(--color-warning);
  }
  .chip.chosen {
    border-color: transparent;
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .songs {
    margin: 0;
    padding: 0;
    list-style: none;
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
    background: var(--color-sticky);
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
