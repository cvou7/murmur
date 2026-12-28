<script lang="ts">
  // Import. Pick the player (MusicBee for now), then step 1:
  // where its files are.
  // Step 2: a summary of what would come over, with a switch per part.
  // Nothing is saved until Import, and Undo takes it all back out.
  // MusicBee's files are only read.
  import Said from "../components/Said.svelte";
  import { formatDateTime } from "../lib/dates";
  import { onMount, tick } from "svelte";
  import { isTauri } from "@tauri-apps/api/core";
  import StickyGlass from "../components/StickyGlass.svelte";
  import Switch from "../components/Switch.svelte";
  import Loading from "../components/Loading.svelte";
  import ConfirmDialog from "../components/ConfirmDialog.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import { useRatings } from "../lib/ratings.svelte";
  import { usePlayer } from "../lib/player.svelte";
  import ServiceImport from "../components/ServiceImport.svelte";
  import LinkImport from "../components/LinkImport.svelte";
  import MurmurImport from "../components/MurmurImport.svelte";
  import { linkIntent } from "../lib/linkintent.svelte";
  import * as mb from "../lib/musicbee";
  import type { View } from "../lib/view.svelte";

  // Which players this build can import from (the modules that are on).
  type Source = "link" | "murmur" | "musicbee" | "lastfm" | "listenbrainz";
  let { view, sources = ["musicbee"], searchOn = true }: { view: View; sources?: Source[]; searchOn?: boolean } = $props();
  let picked = $state<Source | null>(null);
  // A link pasted in search, or the + menu's "Import playlist from link":
  // the Playlist link source.
  $effect(() => {
    if (linkIntent.n > 0) picked = "link";
  });
  const source = $derived(picked && sources.includes(picked) ? picked : (sources[0] ?? "musicbee"));

  const library = useLibrary();
  const playlists = usePlaylists();
  const ratings = useRatings();
  const player = usePlayer();
  const on: mb.Modules = { ratings: ratings != null, playlists: playlists != null, playback: player != null };

  let xml = $state("");
  let dir = $state("");
  let last = $state<mb.Import | null>(null);
  let loading = $state(true);
  let reading = $state(false);
  let working = $state(false);
  let error = $state<string | null>(null);
  let preview = $state<mb.Preview | null>(null);
  let parts = $state<mb.Parts>({ ratings: true, counts: true, dates: true, playlists: true });
  let confirmUndo = $state(false);
  let showMissing = $state(false);
  let summary = $state<HTMLDivElement | undefined>();

  const plan = $derived.by(() => {
    if (!preview) return null;
    const rated = new Set(Object.values(ratings?.byTrack ?? {}).filter((r) => r.rating != null).map((r) => r.track_id));
    return mb.plan(preview, rated, new Set(playlists?.list.map((p) => p.name) ?? []));
  });
  const nothing = $derived(
    !!plan &&
      !!preview &&
      !(parts.ratings && on.ratings && plan.ratings.length) &&
      !(parts.counts && on.playback && preview.counts.length) &&
      !(parts.dates && preview.dates.length) &&
      !(parts.playlists && on.playlists && plan.playlists.length),
  );

  onMount(async () => {
    if (!sources.includes("musicbee")) {
      loading = false;
      return;
    }
    try {
      const s = await mb.status();
      xml = s.xml ?? "";
      dir = s.playlists_dir ?? "";
      last = s.last;
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      loading = false;
    }
  });

  async function pick(kind: "xml" | "dir") {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const chosen = await open(
      kind === "xml"
        ? { title: "MusicBee's library file", filters: [{ name: "iTunes library (XML)", extensions: ["xml"] }] }
        : { title: "MusicBee's playlists folder", directory: true },
    );
    if (typeof chosen !== "string") return;
    if (kind === "xml") xml = chosen;
    else dir = chosen;
    preview = null;
  }

  async function look() {
    reading = true;
    error = null;
    try {
      await ratings?.load();
      await playlists?.load();
      preview = await mb.preview(xml.trim() || null, dir.trim() || null);
      // The results open below the form: bring them into view.
      await tick();
      summary?.scrollIntoView({ behavior: "smooth", block: "start" });
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      reading = false;
    }
  }

  async function doImport() {
    if (!preview || !plan) return;
    working = true;
    error = null;
    try {
      last = await mb.run(preview, plan, parts, on);
      preview = null;
      await Promise.all([ratings?.load(), playlists?.load(), player?.loadPlays()]);
      library.changed();
      library.notice = "Imported from MusicBee.";
    } catch (e) {
      error = `Nothing was imported: ${e instanceof Error ? e.message : String(e)}`;
    } finally {
      working = false;
    }
  }

  async function answerUndo(yes: boolean) {
    confirmUndo = false;
    if (!yes || !last) return;
    working = true;
    error = null;
    try {
      await mb.undo(last, on);
      last = null;
      await Promise.all([ratings?.load(), playlists?.load(), player?.loadPlays()]);
      library.changed();
      library.notice = "The MusicBee import is undone.";
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      working = false;
    }
  }

  const n = (x: number) => x.toLocaleString();
  const s = (x: number, one: string, many: string) => `${n(x)} ${x === 1 ? one : many}`;
</script>

<div class="scroll" data-scroll>
<section class="musicbee">
  <header>
    <h1>Import</h1>
    <p class="lede">
      {#if source === "murmur"}
        A playlist or folder saved from Murmur (on this computer or another) comes back as it was saved: its songs in order, with
        their links. You see what comes back before anything is saved.
      {:else if source === "link"}
        A playlist from YouTube, SoundCloud, Spotify or Apple Music becomes a Murmur playlist. Each song is matched exactly
        to your library or a stream (never guessed), and you see the result before anything is saved.
      {:else if source === "lastfm" || source === "listenbrainz"}
        Your {source === "lastfm" ? "Last.fm" : "ListenBrainz"} history comes into Murmur's play log, matched to your songs exactly (never guessed). You see the
        result before anything is saved, and you can undo it.
      {:else}
        Your songs come in through your library folders (Settings). An import brings over what only your old player
        knows about them: ratings, play counts, last played, dates added and playlists. Its files are only read, and
        nothing is saved until you press Import.
      {/if}
    </p>
    <div class="from" role="radiogroup" aria-label="Import from">
      <span class="detail">From</span>
      {#each sources as src (src)}
        <button class="source" class:chosen={source === src} role="radio" aria-checked={source === src} onclick={() => (picked = src)}>
          {src === "link" ? "Playlist link" : src === "murmur" ? "Murmur playlist" : src === "lastfm" ? "Last.fm" : src === "listenbrainz" ? "ListenBrainz" : "MusicBee"}
        </button>
      {/each}
    </div>
  </header>

  {#if source === "murmur"}
    <MurmurImport {view} />
  {:else if source === "link"}
    <LinkImport {view} {searchOn} />
  {:else if source === "lastfm" || source === "listenbrainz"}
    <ServiceImport {view} service={source} />
  {:else if loading}
    <Loading />
  {:else}
    {#if last}
      <div class="done">
        <div>
          <strong>Imported from MusicBee {formatDateTime(last.imported_at)}</strong>
          <span class="detail">
            {s(last.record.ratings.length, "rating", "ratings")}, {s(last.record.playlist_ids.length, "playlist", "playlists")}{#if last.record.counts}, play counts{/if}, {s(last.record.dates.length, "date added", "dates added")}
          </span>
        </div>
        <button class="ghost" disabled={working} onclick={() => (confirmUndo = true)}>Undo import</button>
      </div>
    {/if}

    <div class="sources">
      <label>
        <span class="label">Library file</span>
        <span class="detail">
          In MusicBee: Preferences › Library › tick "export the library as an iTunes formatted XML file". MusicBee writes it
          when it closes.
        </span>
        <span class="row">
          <input type="text" bind:value={xml} placeholder="…\iTunes Music Library.xml" spellcheck="false" oninput={() => (preview = null)} />
          {#if isTauri()}<button class="ghost" onclick={() => pick("xml")}>Choose…</button>{/if}
        </span>
      </label>
      <label>
        <span class="label">Playlists folder</span>
        <span class="detail">MusicBee's "library playlists" folder (M3U). Subfolders become playlist folders.</span>
        <span class="row">
          <input type="text" bind:value={dir} placeholder="Folder path" spellcheck="false" oninput={() => (preview = null)} />
          {#if isTauri()}<button class="ghost" onclick={() => pick("dir")}>Choose…</button>{/if}
        </span>
      </label>
      <div>
        <button class="ghost" disabled={reading || working || (!xml.trim() && !dir.trim())} onclick={look}>
          {reading ? "Reading…" : preview ? "Read again" : "See what comes over"}
        </button>
      </div>
    </div>

    {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}

    {#if preview && plan}
      {@const p = preview}
      <div class="summary" bind:this={summary}>
        <h2>What comes over</h2>
        <p class="detail">Check it, switch off anything you don't want, then press Import at the bottom. Nothing is saved before that.</p>
        {#each p.problems as pr (pr)}<p class="warning">{pr}</p>{/each}
        {#if p.xml}
          <p class="matched tabular">
            {n(p.matched)} of {s(p.songs, "song", "songs")} found in your Murmur library{#if p.not_found_count}
              · <button class="text-button" onclick={() => (showMissing = !showMissing)}>{n(p.not_found_count)} not found</button>{/if}
          </p>
          {#if showMissing}
            <ul class="paths">
              {#each p.not_found as f (f)}<li>{f}</li>{/each}
              {#if p.not_found_count > p.not_found.length}<li class="detail">and {n(p.not_found_count - p.not_found.length)} more</li>{/if}
            </ul>
            <p class="detail">Songs are matched by file. These aren't in Murmur's library folders (or the scan hasn't reached them yet).</p>
          {/if}
        {/if}

        <div class="parts">
          {#if on.ratings && p.xml}
            <div class="choice">
              <Switch checked={parts.ratings} onchange={(v) => (parts.ratings = v)}>
                <span class="label">Ratings <span class="count tabular">{n(plan.ratings.length)}</span></span>
                <span class="detail">
                  Stars × 2, so 4½★ becomes 9.0.{#if plan.kept} {s(plan.kept, "song you already rated in Murmur keeps its rating", "songs you already rated in Murmur keep their ratings")}.{/if}
                </span>
              </Switch>
            </div>
          {/if}
          {#if on.playback && p.xml}
            <div class="choice">
              <Switch checked={parts.counts} onchange={(v) => (parts.counts = v)}>
                <span class="label">Play counts <span class="count tabular">{n(p.counts.length)}</span></span>
                <span class="detail">Added to Murmur's own counts. Importing again replaces them, never adds them twice.</span>
              </Switch>
            </div>
          {/if}
          {#if p.xml}
            <div class="choice">
              <Switch checked={parts.dates} onchange={(v) => (parts.dates = v)}>
                <span class="label">Dates added <span class="count tabular">{n(p.dates.length)}</span></span>
                <span class="detail">Only where MusicBee's date is earlier than Murmur's.</span>
              </Switch>
            </div>
          {/if}
          {#if on.playlists}
            <div class="choice">
              <Switch checked={parts.playlists} onchange={(v) => (parts.playlists = v)}>
                <span class="label">Playlists <span class="count tabular">{n(plan.playlists.length)}</span></span>
                <span class="detail">
                  In the same order.{#if plan.sameName.length} Left out because Murmur has one with the name: {plan.sameName.join(", ")}.{/if}{#if p.auto_playlists.length} Auto playlists aren't brought over: {p.auto_playlists.join(", ")}.{/if}
                </span>
              </Switch>
            </div>
            {#if parts.playlists && plan.playlists.length}
              <ul class="lists">
                {#each plan.playlists as l (l.file ?? l.name)}
                  <li>
                    <span class="name">{#if l.folder}<span class="folder">{l.folder} /</span>{/if}{l.name}</span>
                    <span class="detail tabular">{s(l.track_ids.length, "song", "songs")}{#if l.missing} · {n(l.missing)} not in the library{/if}</span>
                  </li>
                {/each}
              </ul>
            {/if}
          {/if}
        </div>

        <!-- Stays at the bottom of the window while the list scrolls, so Import is always in sight. -->
        <div class="go">
          <StickyGlass />
          <button class="primary" disabled={working || nothing} onclick={doImport}>{working ? "Importing…" : "Import"}</button>
          <span class="detail">You can undo it afterwards.</span>
        </div>
      </div>
    {/if}
  {/if}
</section>
</div>

{#if confirmUndo}
  <ConfirmDialog
    title="Undo the MusicBee import?"
    note="Its playlists are removed, and its ratings, play counts and dates added are taken back out. Ratings you changed since stay. No files are touched."
    confirm="Undo import"
    onAnswer={answerUndo}
  />
{/if}

<style>
  /* The content area doesn't scroll itself: each screen does. */
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
  }
  .musicbee {
    padding: var(--space-6) var(--space-6) 0;
    max-width: var(--about-width);
  }
  h1 {
    margin: 0;
    font-size: var(--font-size-xxl);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
  }
  .lede {
    margin: var(--space-2) 0 0;
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .from {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-top: var(--space-4);
  }
  .source {
    height: var(--button-height);
    padding: 0 var(--space-4);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: transparent;
    font-size: var(--font-size-sm);
  }
  .source.chosen {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
    border-color: transparent;
  }
  .done {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    margin-top: var(--space-6);
    padding: var(--space-4);
    border: var(--border-width) solid var(--color-border);
    border-radius: var(--radius-md);
  }
  .done > div {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  .sources {
    margin-bottom: var(--space-6);
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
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
  .summary {
    margin-top: var(--space-6);
    padding-top: var(--space-5);
    border-top: var(--border-width) solid var(--color-border);
  }
  .matched {
    margin: 0;
  }
  .paths {
    max-height: var(--menu-max-height);
    overflow: auto;
    margin: var(--space-2) 0;
    padding: 0;
    list-style: none;
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .parts {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin-top: var(--space-5);
  }
  .choice :global(.toggle) {
    width: 100%;
  }
  .count {
    margin-left: var(--space-2);
    color: var(--color-text-tertiary);
    font-weight: var(--font-weight-regular);
  }
  .lists {
    margin: 0 0 0 var(--space-7);
    padding: 0;
    list-style: none;
  }
  .lists li {
    display: flex;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-1) 0;
    font-size: var(--font-size-sm);
  }
  .folder {
    margin-right: var(--space-1);
    color: var(--color-text-tertiary);
  }
  .summary h2 {
    margin: 0 0 var(--space-1);
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .summary > .detail {
    display: block;
    margin-bottom: var(--space-4);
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
  .text-button {
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-secondary);
    font: inherit;
    cursor: pointer;
    text-decoration: underline;
  }
  .warning {
    margin: 0 0 var(--space-3);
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
