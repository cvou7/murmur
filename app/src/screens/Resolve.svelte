<script lang="ts">
  // Resolve metadata: everything that's wrong with the songs in
  // one place. One list is on screen at a time, picked by a tab and, inside
  // it, a pill; so a long list never hides another.
  //   Fixes             to say yes to: from catalogs, names from titles, songs
  //                     to pick a version for, artists the credits module
  //                     found, what the source changed, and removed songs.
  //   Missing info      not searched yet (Find fixes asks the catalogs, only
  //                     when pressed), and no match.
  //   Duplicates, Music videos   the duplicates module's part.
  //   Recently changed  each with Undo, and what was left as it is.
  // Nothing changes until it's picked here.
  import Said from "../components/Said.svelte";
  import { onMount, untrack } from "svelte";
  import ArtistChange from "../components/ArtistChange.svelte";
  import Cover from "../components/Cover.svelte";
  import DetailChange from "../components/DetailChange.svelte";
  import DuplicateLists from "../components/Duplicates.svelte";
  import Icon from "../components/Icon.svelte";
  import Loading from "../components/Loading.svelte";
  import NamesFromTitles from "../components/NamesFromTitles.svelte";
  import { reason, type CreditItem, type Credits } from "../lib/credits.svelte";
  import { formatRelease } from "../lib/dates";
  import type { Duplicates } from "../lib/duplicates.svelte";
  import { useMetadata } from "../lib/metadata.svelte";
  import { openLink } from "../lib/open";
  import { formatTime, type Player } from "../lib/player.svelte";
  import type { Playlists } from "../lib/playlists.svelte";
  import type { Ratings } from "../lib/ratings.svelte";
  import {
    byAlbum,
    detailProblems,
    howLong,
    listed,
    placeName,
    problemText,
    titleFix,
    type Bunch,
    type Choice,
    type ProblemKind,
    type Resolve,
    type Troubled,
  } from "../lib/resolve.svelte";
  import type { ResolveTab, View } from "../lib/view.svelte";

  let {
    view,
    credits,
    resolve,
    duplicates = null,
    player = null,
    ratings = null,
    playlists = null,
  }: {
    view: View;
    credits: Credits | null;
    resolve: Resolve | null;
    duplicates?: Duplicates | null;
    player?: Player | null;
    ratings?: Ratings | null;
    playlists?: Playlists | null;
  } = $props();
  const metadata = useMetadata();

  onMount(() => {
    void resolve?.open();
    void credits?.load();
    duplicates?.open();
    return () => {
      resolve?.close();
      duplicates?.close();
      view.resolveTab = null;
    };
  });

  const items = $derived(resolve?.items ?? []);
  const pending = $derived(credits?.pending ?? []);
  const progress = $derived(resolve?.progress);
  const waiting = (t: Troubled) => !!progress?.waiting.includes(t.track_id);

  const isGone = (t: Troubled) => t.problems.some((p) => p.kind === "gone");
  const gone = $derived(items.filter(isGone));
  const goneUnasked = $derived(gone.filter((t) => !t.asked && !waiting(t)));
  // A removed song is still in the library, so its details can be fixed too.
  const site = $derived(items.filter((t) => t.site));
  const titled = $derived(items.filter(titleFix));
  const catalog = $derived(items.filter((t) => !t.site && t.choices.length === 1 && !titleFix(t)));
  const versions = $derived(items.filter((t) => !t.site && t.choices.length > 1));
  const nothing = $derived(items.filter((t) => t.asked && !isGone(t) && !t.site && !t.choices.length));
  // Names read from a title can still be looked up, to have them confirmed.
  // Removed songs have a button of their own.
  const unasked = $derived(items.filter((t) => !t.asked && !isGone(t) && detailProblems(t).length));
  const found = $derived(pending.filter((p) => p.state === "found" && p.choices.length > 1));
  const review = $derived(pending.filter((p) => p.state === "review"));
  const changed = $derived((resolve?.changed.length ?? 0) + (credits?.changed.length ?? 0));

  type Group = "catalog" | "titled" | "pick" | "found" | "site" | "gone" | "unasked" | "nothing" | "copies" | "maybe" | "videos" | "changed" | "fine";
  interface Part {
    id: Group;
    label: string;
    n: number;
  }
  const groupsOf = (c: "sure" | "maybe") => duplicates?.groups?.filter((g) => g.certainty === c).length ?? 0;
  /** What each tab holds; a list with nothing in it isn't shown. */
  const parts = $derived<Record<ResolveTab, Part[]>>({
    fixes: [
      { id: "catalog", label: "Ready to apply", n: catalog.length },
      { id: "titled", label: "Check names", n: titled.length },
      { id: "pick", label: "Choose a match", n: versions.length + review.length },
      { id: "found", label: "Missing artists", n: found.length },
      { id: "site", label: "Changed online", n: site.length },
      { id: "gone", label: "No longer online", n: gone.length },
    ],
    lookup: [
      { id: "unasked", label: "Not searched yet", n: unasked.length },
      { id: "nothing", label: "No match", n: nothing.length },
    ],
    copies: [
      { id: "copies", label: "Same song", n: groupsOf("sure") },
      { id: "maybe", label: "Possible matches", n: groupsOf("maybe") },
    ],
    videos: [{ id: "videos", label: "Music videos", n: duplicates?.videos.length ?? 0 }],
    changed: [
      { id: "changed", label: "Changed", n: changed },
      { id: "fine", label: "Marked as fine", n: resolve?.dismissed.length ?? 0 },
    ],
  });
  const total = (t: ResolveTab) => parts[t].reduce((n, p) => n + p.n, 0);

  const details = $derived(resolve != null || credits != null);
  const tabs = $derived.by(() => {
    const out: { id: ResolveTab; label: string }[] = [];
    if (details) out.push({ id: "fixes", label: "Fixes" });
    if (resolve) out.push({ id: "lookup", label: "Missing info" });
    if (duplicates) out.push({ id: "copies", label: "Duplicates" }, { id: "videos", label: "Music videos" });
    if (details && total("changed")) out.push({ id: "changed", label: "Recently changed" });
    return out;
  });
  const tab = $derived<ResolveTab>(tabs.some((t) => t.id === view.resolveTab) ? view.resolveTab! : (tabs[0]?.id ?? "fixes"));
  // Opens where there's something to do, then stays put: songs that move to
  // Fixes while they're looked up don't take the page along.
  $effect(() => {
    if (view.resolveTab || (resolve && !resolve.loaded)) return;
    untrack(() => {
      if (!details) view.resolveTab = "copies";
      else view.resolveTab = !total("fixes") && total("lookup") ? "lookup" : "fixes";
    });
  });

  let picked = $state<Partial<Record<ResolveTab, Group>>>({});
  const pills = $derived(parts[tab].filter((p) => p.n > 0));
  // The last one of a list was dealt with: on to the next list.
  const part = $derived<Group | null>(pills.find((p) => p.id === picked[tab])?.id ?? pills[0]?.id ?? null);

  let scroller: HTMLDivElement | undefined = $state();
  function show(t: ResolveTab, p?: Group) {
    view.resolveTab = t;
    if (p) picked[t] = p;
    scroller?.scrollTo?.({ top: 0 });
  }

  // Long lists show a part at a time; Apply takes only what's on screen.
  const STEP = 40;
  let more = $state<Partial<Record<Group, number>>>({});
  const upTo = (g: Group) => STEP + (more[g] ?? 0);
  const catalogShown = $derived(catalog.slice(0, upTo("catalog")));
  let naming = $state(false);
  const foundShown = $derived(found.slice(0, upTo("found")));

  let busy = $state(false);
  async function run(fn: () => Promise<unknown> | undefined) {
    if (busy) return;
    busy = true;
    try {
      await fn();
    } finally {
      busy = false;
    }
  }

  let openAlbums = $state<string[]>([]);

  /** An artist line as saved (joined with ", "), as a list for showing. */
  function names(line: string | null): string[] {
    return line ? line.split(", ").filter(Boolean) : [];
  }
  function creditWhy(c: CreditItem): string {
    return c.auto && c.state !== "accepted" ? "Credited in the song's title" : "You picked this";
  }
  function kindsOf(songs: Troubled[]): ProblemKind[] {
    return [...new Set(songs.flatMap((t) => detailProblems(t).map((p) => p.kind)))];
  }
  /** The problems a bunch of songs share, in words, each once. */
  function troubles(songs: Troubled[]): string {
    return [...new Set(songs.flatMap((t) => detailProblems(t).map((p) => problemText(p, t))))].slice(0, 4).join(" · ");
  }
  function why(c: Choice): string {
    return c.confirmed ? `From ${listed(c.sources)}` : "Read from the song's title. Not found in a catalog.";
  }
  /** The song's other problems, which this fix doesn't touch. */
  function stays(t: Troubled, c: Choice): string {
    const fixed = new Set<string>(c.rows.map((r) => (r.field === "released" ? "date" : r.field)));
    if (c.rows.some((r) => r.field === "title" || r.field === "artist")) fixed.add("reupload");
    return detailProblems(t)
      .filter((p) => !fixed.has(p.kind))
      .map((p) => problemText(p, t))
      .join(" · ");
  }
  function goneSince(t: Troubled): string {
    return t.gone_since ? `, seen ${formatRelease(t.gone_since.slice(0, 10))}` : "";
  }
</script>

{#snippet lede(text: string)}
  <p class="lede">{text}</p>
{/snippet}

{#snippet name(title: string, artist: string | null)}
  <div class="title" {title}>{title}<span class="by">{artist ? ` · ${artist}` : ""}</span></div>
{/snippet}

{#snippet moreOf(g: Group, all: number)}
  {#if all > upTo(g)}
    <button class="text-button more" onclick={() => (more[g] = (more[g] ?? 0) + STEP)}>Show more ({(all - upTo(g)).toLocaleString()} left)</button>
  {/if}
{/snippet}

{#snippet lookUp(songs: Troubled[], album: boolean, quiet: boolean)}
  {#if metadata}
    <button class="text-button" class:quiet onclick={() => metadata.open(songs.map((t) => t.track_id).slice(0, album ? 1 : undefined), album)}>
      {album ? "Look up album…" : "Look up…"}
    </button>
  {/if}
{/snippet}

{#snippet bunches(list: Troubled[], g: Group, r: Resolve)}
  {@const all = byAlbum(list)}
  <ul>
    {#each all.slice(0, upTo(g)) as b (b.key)}
      {@render bunch(b, g, r)}
    {/each}
  </ul>
  {@render moreOf(g, all.length)}
{/snippet}

{#snippet bunch(b: Bunch, g: Group, r: Resolve)}
  {@const first = b.songs[0]}
  {@const open = openAlbums.includes(b.key)}
  {@const quiet = g === "unasked"}
  <li class:review={b.album != null && open}>
    <Cover trackId={first.track_id} size="xs" />
    <div class="song">
      {@render name(b.album ?? first.title, first.artist)}
      <div class="why">
        {#if b.album}
          <button
            class="text-button small"
            aria-expanded={open}
            onclick={() => (openAlbums = open ? openAlbums.filter((k) => k !== b.key) : [...openAlbums, b.key])}
          >{b.songs.length} songs</button> ·
        {/if}
        {troubles(b.songs)}
      </div>
      {#if b.album && open}
        <ul class="songs">
          {#each b.songs as t (t.track_id)}
            <li>
              <div class="song">
                <div class="title small">{t.title}</div>
                <div class="why">{troubles([t])}</div>
              </div>
              <div class="actions">{@render lookUp([t], false, false)}</div>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
    <div class="actions">
      <button class="text-button" class:quiet disabled={busy} title="Mark it as fine, so it isn't listed again" onclick={() => run(() => r.dismiss(b.songs, kindsOf(b.songs)))}>It's fine</button>
      {@render lookUp(b.songs, b.album != null, quiet)}
      {#if b.songs.some(waiting)}
        <Loading label="Looking for fixes" />
      {:else if g === "unasked"}
        <button class="button" disabled={busy} onclick={() => run(() => r.find(b.songs.map((t) => t.track_id), true))}>Find</button>
      {/if}
    </div>
  </li>
{/snippet}

{#snippet fix(t: Troubled, c: Choice, note: string)}
  <li>
    <Cover trackId={t.track_id} size="xs" />
    <div class="song">
      {#if part === "titled"}
        <!-- Only the names change: the old line over the new one says it all. -->
        <div class="why" title={t.title}>{t.title} · {t.artist ?? "No artist"}</div>
        <div class="renamed"><span class="arrow" aria-label="becomes">→</span>{@render name(c.candidate.title, c.candidate.artists.join(", "))}</div>
      {:else}
        {@render name(t.title, t.artist)}
        <DetailChange rows={c.rows} trackId={t.track_id} />
      {/if}
      {#if note}<div class="why">{note}</div>{/if}
    </div>
    <div class="actions">
      <button class="text-button quiet" disabled={busy} title="Mark it as fine, so it isn't listed again" onclick={() => run(() => resolve?.dismiss([t], t.site ? ["changed"] : kindsOf([t])))}>It's fine</button>
      {@render lookUp([t], false, true)}
      {#if waiting(t)}
        <Loading label="Looking for fixes" />
      {/if}
      <button class="button" disabled={busy} onclick={() => run(() => resolve?.apply(t, c))}>Apply</button>
    </div>
  </li>
{/snippet}

<section class="resolve">
  <header>
    <div class="top">
      <h1>{details ? "Resolve metadata" : "Find duplicates"}</h1>
      {#if resolve && progress?.running}
        <div class="running" role="status">
          <Loading label="Finding fixes" />
          <span class="tabular">{progress.done.toLocaleString()} of {progress.total.toLocaleString()}</span>
          <button class="text-button" onclick={() => resolve.stopFinding()}>Stop</button>
        </div>
      {/if}
    </div>
    <div class="tabs" role="tablist" aria-label="What to show">
      {#each tabs as t (t.id)}
        <button role="tab" class="tab" class:active={tab === t.id} class:apart={t.id === "changed"} aria-selected={tab === t.id} onclick={() => show(t.id)}>
          {t.label}{#if t.id !== "changed" && total(t.id)}{" "}<span class="n tabular">{total(t.id).toLocaleString()}</span>{/if}
        </button>
      {/each}
    </div>
    {#if tab !== "videos" && pills.length}
      <div class="pills" role="tablist" aria-label="Which list">
        {#each pills as p (p.id)}
          <button role="tab" class="pill" class:active={part === p.id} aria-selected={part === p.id} onclick={() => show(tab, p.id)}>
            {p.label} <span class="n tabular">{p.n.toLocaleString()}</span>
          </button>
        {/each}
      </div>
    {/if}
  </header>

  <div class="scroll" data-scroll bind:this={scroller}>
    {#if tab === "copies" || tab === "videos"}
      {#if duplicates}
        <DuplicateLists part={tab === "videos" ? "videos" : part === "maybe" ? "maybe" : "copies"} {duplicates} {player} {ratings} {playlists} />
      {/if}
    {:else if resolve && !resolve.loaded}
      <div class="wait"><Loading label="Reading your library" /></div>
    {:else}
      {#if resolve?.error}<p class="error" role="alert"><Said text={resolve.error} /></p>{/if}
      {#if progress?.error}<p class="error" role="alert"><Said text={progress.error} /></p>{/if}

      {#if part === null}
        <p class="none">
          {#if tab === "lookup"}
            No song is missing info. Ones without an album, an artist or a full release date show up here.
          {:else if unasked.length}
            No fixes waiting. {unasked.length.toLocaleString()} {unasked.length === 1 ? "song hasn't" : "songs haven't"} been searched yet: see Missing info.
          {:else}
            No fixes waiting.
          {/if}
        </p>
      {:else if part === "catalog" && resolve}
        <div class="part-head">
          {@render lede("A catalog confirmed these: same title, a shared artist and the same length. Nothing changes until you apply it.")}
          {#if catalogShown.length > 1}
            <button class="button" disabled={busy} title="One Undo takes them all back" onclick={() => run(() => resolve.applyAll(catalogShown))}>
              {catalogShown.length < catalog.length ? `Apply these ${catalogShown.length}` : `Apply all ${catalog.length}`}
            </button>
          {/if}
        </div>
        <ul>
          {#each catalogShown as t (t.track_id)}
            {@const c = t.choices[0]}
            {@const rest = stays(t, c)}
            {@render fix(t, c, `${why(c)}${rest ? ` · Still: ${rest}` : ""}`)}
          {/each}
        </ul>
        {@render moreOf("catalog", catalog.length)}
      {:else if part === "titled" && resolve}
        <div class="part-head">
          {@render lede("These names were read from the songs' own titles, and no catalog confirmed them. Check them before you apply them.")}
          {#if titled.length > 1}
            <button class="button" disabled={busy} title="See them in one list, turn off the wrong ones and apply the rest" onclick={() => (naming = true)}>Check {titled.length} name fixes…</button>
          {/if}
        </div>
        <ul>
          {#each titled.slice(0, upTo("titled")) as t (t.track_id)}
            {@const c = t.choices[0]}
            {@const rest = stays(t, c)}
            {@render fix(t, c, rest ? `Still: ${rest}` : "")}
          {/each}
        </ul>
        {@render moreOf("titled", titled.length)}
      {:else if part === "pick"}
        {@render lede("More than one match fits. Choose the right one.")}
        <ul>
          {#if resolve}
            {#each versions.slice(0, upTo("pick")) as t (`release ${t.track_id}`)}
              <li class="review">
                <Cover trackId={t.track_id} size="xs" />
                <div class="song">
                  {@render name(t.title, t.artist)}
                  <div class="options" role="group" aria-label={`Fixes for ${t.title}`}>
                    {#each t.choices as c (c.id)}
                      <button class="option" disabled={busy} onclick={() => run(() => resolve.apply(t, c))}>
                        <DetailChange rows={c.rows} trackId={t.track_id} />
                        <span class="why">{why(c)}{c.candidate.album && !c.rows.some((r) => r.field === "album") ? `, on ${c.candidate.album}` : ""}</span>
                      </button>
                    {/each}
                  </div>
                </div>
                <div class="actions">
                  {@render lookUp([t], false, true)}
                  <button class="text-button quiet" disabled={busy} title="Mark it as fine, so it isn't listed again" onclick={() => run(() => resolve.dismiss([t], kindsOf([t])))}>It's fine</button>
                </div>
              </li>
            {/each}
          {/if}
          {#if credits}
            {#each review.slice(0, Math.max(0, upTo("pick") - versions.length)) as r (`artists ${r.track_id}`)}
              <li class="review">
                <Cover trackId={r.track_id} size="xs" />
                <div class="song">
                  {@render name(r.title, null)}
                  <div class="options" role="group" aria-label={`Artists for ${r.title}`}>
                    {#each r.choices.slice(1) as c, i}
                      <button class="option" disabled={busy} onclick={() => run(() => credits.apply(r.track_id, i + 1))}>
                        <ArtistChange before={r.choices[0].artists} after={c.artists} />
                        <span class="why">{reason(c.from)}</span>
                      </button>
                    {/each}
                  </div>
                  <button class="text-button keep" disabled={busy} onclick={() => run(() => credits.dismiss(r.track_id))}>
                    Keep as it is ({r.choices[0].artists.join(", ") || "no artist"})
                  </button>
                </div>
              </li>
            {/each}
          {/if}
        </ul>
        {@render moreOf("pick", versions.length + review.length)}
      {:else if part === "found" && credits}
        <div class="part-head">
          {@render lede("Other sites list artists that are missing here.")}
          <button class="button" disabled={busy} onclick={() => run(() => credits.applyFound(foundShown.map((f) => f.track_id)))}>
            {foundShown.length < found.length ? `Add these ${foundShown.length}` : "Add all"}
          </button>
        </div>
        <ul>
          {#each foundShown as f (f.track_id)}
            <li>
              <Cover trackId={f.track_id} size="xs" />
              <div class="song">
                {@render name(f.title, null)}
                <ArtistChange before={f.choices[0].artists} after={f.choices[1].artists} />
                <div class="why">{reason(f.choices[1].from)}</div>
              </div>
              <div class="actions">
                <button class="button" disabled={busy} onclick={() => run(() => credits.apply(f.track_id, 1))}>Add</button>
                <button class="text-button quiet" disabled={busy} onclick={() => run(() => credits.dismiss(f.track_id))}>It's fine</button>
              </div>
            </li>
          {/each}
        </ul>
        {@render moreOf("found", found.length)}
      {:else if part === "site" && resolve}
        {@render lede("Their details changed on YouTube or SoundCloud after you saved them. Apply the ones you want here too.")}
        <ul>
          {#each site.slice(0, upTo("site")) as t (t.track_id)}
            {@render fix(t, t.site!, `Changed on ${placeName(t.source)}`)}
          {/each}
        </ul>
        {@render moreOf("site", site.length)}
      {:else if part === "gone" && resolve}
        <div class="part-head">
          {@render lede("These were taken down or made private. They stay in your playlists, dimmed, and work again if they come back.")}
          {#if goneUnasked.length > 1}
            <button class="button" disabled={busy} onclick={() => run(() => resolve.find(goneUnasked.map((t) => t.track_id), true))}>Find other copies</button>
          {/if}
        </div>
        <ul>
          {#each gone.slice(0, upTo("gone")) as t (t.track_id)}
            <li class="review">
              <Cover trackId={t.track_id} size="xs" />
              <div class="song">
                {@render name(t.title, t.artist)}
                <div class="why">{problemText(t.problems.find((p) => p.kind === "gone")!, t)}{goneSince(t)}{detailProblems(t).length ? ` · ${troubles([t])}` : ""}</div>
                {#if t.copies.length}
                  <div class="options" role="group" aria-label={`Other copies of ${t.title}`}>
                    {#each t.copies as c (c.id)}
                      <div class="copy">
                        <Cover src={c.candidate.cover_url} size="xs" />
                        <div class="song">
                          {@render name(c.candidate.title, c.candidate.artists.join(", "))}
                          <div class="why">{[c.candidate.album, c.candidate.duration != null ? formatTime(c.candidate.duration) : null, listed(c.sources)].filter(Boolean).join(" · ")}</div>
                        </div>
                        <div class="actions">
                          {#if c.candidate.link}
                            <button class="text-button open" title={`Listen on ${listed(c.sources)} first`} onclick={() => c.candidate.link && openLink(c.candidate.link)}>Open <Icon name="external" size="sm" /></button>
                          {/if}
                          <button class="button" disabled={busy} title="Keeps its plays, rating and playlists" onclick={() => run(() => resolve.useCopy(t, c))}>Play this one</button>
                        </div>
                      </div>
                    {/each}
                  </div>
                {:else if t.asked && !waiting(t)}
                  <div class="why">No match for another copy.</div>
                {/if}
              </div>
              <div class="actions">
                {#if waiting(t)}
                  <Loading label="Looking for another copy" />
                {:else if !t.copies.length}
                  <button class="button" disabled={busy} onclick={() => run(() => resolve.find([t.track_id], true))}>{t.asked ? "Look again" : "Find another copy"}</button>
                {/if}
                <button class="text-button" disabled={busy} title="Search the sites yourself, or paste a link" onclick={() => (resolve.finding = t)}>Search yourself…</button>
                <button class="text-button" disabled={busy} title="Mark it as fine: it stays dimmed and isn't listed again" onclick={() => run(() => resolve.dismiss([t], ["gone"]))}>It's fine</button>
              </div>
            </li>
          {/each}
        </ul>
        {@render moreOf("gone", gone.length)}
      {:else if part === "unasked" && resolve}
        <div class="part-head">
          {@render lede(
            progress?.running
              ? "You can keep using Murmur. Songs move to Fixes as matches are found."
              : `Find fixes searches MusicBrainz, Apple Music, Deezer and YouTube Music, ${howLong(unasked.length)} for ${unasked.length === 1 ? "this song" : `these ${unasked.length.toLocaleString()}`}. Nothing changes until you apply it.`,
          )}
          {#if !progress?.running}
            <button class="button strong" disabled={busy} onclick={() => run(() => resolve.find(unasked.map((t) => t.track_id)))}>Find fixes</button>
          {/if}
        </div>
        {@render bunches(unasked, "unasked", resolve)}
      {:else if part === "nothing" && resolve}
        {@render lede("The search found no sure match. Look these up with your own words, or mark them as fine.")}
        {@render bunches(nothing, "nothing", resolve)}
      {:else if part === "changed"}
        {@render lede("The latest changes. Undo puts back what the song had before.")}
        <ul>
          {#each resolve?.changed ?? [] as c (`${c.what} ${c.track_id}`)}
            <li>
              <Cover trackId={c.track_id} size="xs" />
              <div class="song">
                {@render name(c.title, c.artist)}
                {#if c.what === "copy"}
                  <div class="why">Plays from another copy on {c.source_label}</div>
                {:else}
                  <DetailChange rows={c.rows} trackId={c.track_id} plain />
                  {#if c.source_label}<div class="why">{c.source_label === "Edited by you" ? c.source_label : `From ${c.source_label}`}</div>{/if}
                {/if}
              </div>
              <div class="actions">
                <button class="text-button" disabled={busy} onclick={() => run(() => resolve?.takeBack(c))}>Undo</button>
              </div>
            </li>
          {/each}
          {#each credits?.changed ?? [] as c (`credits ${c.track_id}`)}
            <li>
              <Cover trackId={c.track_id} size="xs" />
              <div class="song">
                {@render name(c.title, null)}
                <ArtistChange before={names(c.before)} after={names(c.artist)} />
                <div class="why">{creditWhy(c)}</div>
              </div>
              <div class="actions">
                <button class="text-button" disabled={busy} onclick={() => run(() => credits?.undo(c.track_id))}>Undo</button>
              </div>
            </li>
          {/each}
        </ul>
      {:else if part === "fine" && resolve}
        {@render lede("You marked these as fine. They're only listed again when something else is wrong.")}
        <ul>
          {#each resolve.dismissed.slice(0, upTo("fine")) as d (d.track_id)}
            <li>
              <Cover trackId={d.track_id} size="xs" />
              <div class="song">
                {@render name(d.title, d.artist)}
                <div class="why">{d.problems.map((p) => problemText(p, { source: "", artist: d.artist, gone_note: null })).join(" · ")}</div>
              </div>
              <div class="actions">
                <button class="text-button" disabled={busy} onclick={() => run(() => resolve.showAgain(d))}>List again</button>
              </div>
            </li>
          {/each}
        </ul>
        {@render moreOf("fine", resolve.dismissed.length)}
      {/if}
    {/if}
  </div>
</section>

{#if resolve && naming}
  <NamesFromTitles
    songs={titled}
    onClose={() => (naming = false)}
    onApply={(songs) => {
      naming = false;
      void run(() => resolve.applyNames(songs));
    }}
  />
{/if}

<style>
  /* The tabs stay in sight; only the list under them scrolls. */
  .resolve {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  header {
    flex: none;
    padding: var(--space-6) var(--space-6) 0;
    max-width: var(--resolve-width);
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-5) var(--space-6) var(--space-6);
  }
  .scroll > :global(*) {
    max-width: calc(var(--resolve-width) - 2 * var(--space-6));
  }
  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
  }
  h1 {
    margin: 0;
    font-size: var(--font-size-xxl);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
  }
  .lede {
    margin: 0;
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  .none {
    margin: 0;
    color: var(--color-text-secondary);
  }
  .tabs {
    display: flex;
    flex-wrap: wrap;
    gap: 0 var(--space-6);
    margin-top: var(--space-5);
    border-bottom: var(--border-width) solid var(--color-border);
  }
  .tab {
    padding: var(--space-3) 0;
    border: none;
    border-bottom: var(--space-1) solid transparent;
    background: none;
    color: var(--color-text-secondary);
    font: inherit;
    font-weight: var(--font-weight-medium);
    cursor: pointer;
  }
  .tab:hover {
    color: var(--color-text);
  }
  .tab.active {
    border-bottom-color: var(--color-primary-bg);
    color: var(--color-text);
  }
  /* History, not something to do. */
  .apart {
    margin-left: auto;
  }
  .pills {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
    margin-top: var(--space-5);
  }
  .pill {
    height: var(--pill-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-surface-raised);
    color: var(--color-text);
    font: inherit;
    font-weight: var(--font-weight-medium);
    cursor: pointer;
    transition: background var(--duration-fast) var(--ease);
  }
  .pill:hover:not(.active) {
    background: var(--color-surface-hover);
  }
  .pill.active {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .n {
    margin-left: var(--space-1);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-regular);
    opacity: 0.6;
  }
  .part-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-5);
  }
  .running {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    flex: none;
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  ul {
    list-style: none;
    margin: var(--space-3) 0 0;
    padding: 0;
  }
  li {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-3);
  }
  li + li {
    border-top: var(--border-width) solid var(--color-border);
  }
  li.review {
    align-items: flex-start;
  }
  .songs {
    margin: var(--space-2) 0 0;
  }
  .songs li {
    padding: var(--space-2) 0;
  }
  .song {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    flex: 1;
    min-width: 0;
  }
  .title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: var(--font-weight-medium);
  }
  .renamed {
    display: flex;
    gap: var(--space-2);
    min-width: 0;
  }
  .arrow {
    color: var(--color-text-tertiary);
  }
  .by {
    color: var(--color-text-secondary);
    font-weight: var(--font-weight-regular);
  }
  .why {
    font-size: var(--font-size-xs);
    color: var(--color-text-tertiary);
  }
  .actions {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    flex: none;
  }
  .options {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin-top: var(--space-2);
  }
  .option,
  .copy {
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
  }
  .option {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--space-1);
    padding: var(--space-3) var(--space-4);
    background: none;
    color: var(--color-text);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .option:hover:not(:disabled) {
    background: var(--color-surface-hover);
    border-color: var(--color-text-tertiary);
  }
  .copy {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-3) var(--space-4);
  }
  .open {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .keep {
    align-self: flex-start;
    margin-top: var(--space-2);
  }
  .more {
    margin: var(--space-4) var(--space-3) 0;
  }
  .button {
    flex: none;
    padding: var(--space-2) var(--space-5);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: none;
    color: var(--color-text);
    font: inherit;
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    cursor: pointer;
  }
  .button:hover:not(:disabled) {
    background: var(--color-surface-hover);
  }
  .button.strong {
    border-color: var(--color-primary-bg);
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .button.strong:hover:not(:disabled) {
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
  /* What's seldom wanted shows on the row it's for. */
  .quiet {
    opacity: 0;
  }
  li:hover .quiet,
  li:focus-within .quiet {
    opacity: 1;
  }
  .small {
    font-size: var(--font-size-xs);
  }
  .title.small {
    font-size: var(--font-size-sm);
  }
  .text-button:hover:not(:disabled) {
    color: var(--color-text);
    text-decoration: underline;
  }
  button:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .error {
    margin: var(--space-3) 0 0;
    color: var(--color-danger);
    font-size: var(--font-size-sm);
  }
</style>
