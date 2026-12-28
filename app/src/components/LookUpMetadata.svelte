<script lang="ts">
  // Look up metadata…. For each song (one at a time when
  // several are picked): the song as it is now, then what its own site and
  // MusicBrainz say, each with plain fit marks. Picking one shows a before →
  // after table with a switch per detail; Apply writes the switched-on ones.
  // A match on a release can be used for the whole album: its tracks pair
  // with the album's songs by title and length only. Nothing changes until
  // the user picks, and Undo takes it back.
  import Said from "./Said.svelte";
  import { onMount, untrack } from "svelte";
  import { ApiError, coverUrl } from "../lib/api";
  import { formatTime } from "../lib/player.svelte";
  import {
    FIELD_LABEL,
    countryName,
    fitMarks,
    splitMatches,
    initialTicks,
    releaseLine,
    shown,
    type AlbumPlan,
    type Field,
    type LookupResult,
    type Metadata,
    type Offered,
    type Typed,
  } from "../lib/metadata.svelte";
  import Cover from "./Cover.svelte";
  import Icon from "./Icon.svelte";
  import Loading from "./Loading.svelte";
  import Switch from "./Switch.svelte";
  import { openLink } from "../lib/open";

  let { metadata }: { metadata: Metadata } = $props();

  // svelte-ignore state_referenced_locally
  const ids = untrack(() => metadata.asking?.ids ?? []);
  // svelte-ignore state_referenced_locally
  const startAtAlbum = untrack(() => metadata.asking?.album ?? false);

  let index = $state(0);
  let phase = $state<"loading" | "list" | "fields" | "album" | "typed" | "error">("loading");
  let asking = $state(false);
  // The user's own words for the catalogs (start as the song's own).
  let searchTitle = $state("");
  let searchArtist = $state("");
  let searchAlbum = $state("");
  let typed = $state<Typed>({ title: "", artist: "", album: "", kind: "", released: "" });
  let result = $state<LookupResult | null>(null);
  let error = $state<string | null>(null);
  let picked = $state<Offered | null>(null);
  let ticks = $state<Set<Field>>(new Set());
  let plan = $state<AlbumPlan | null>(null);
  let planTicks = $state<Record<number, Set<Field>>>({});
  let busy = $state(false);
  let showOthers = $state(false);
  const split = $derived(result ? splitMatches(result.candidates) : { main: [], others: [] });
  const shownMatches = $derived(showOthers ? [...split.main, ...split.others] : split.main);

  const several = ids.length > 1;
  const trackId = $derived(ids[index]);

  function fail(e: unknown) {
    error = e instanceof ApiError ? e.message : String(e);
  }

  async function load(search?: { title: string; artist: string; album?: string }) {
    phase = "loading";
    asking = !!search;
    result = null;
    picked = null;
    plan = null;
    error = null;
    showOthers = false;
    const id = trackId;
    try {
      const r = await metadata.lookUp(id, search);
      if (id !== trackId) return;
      result = r;
      if (!search) {
        searchTitle = r.current.title;
        searchArtist = r.current.artist ?? "";
        searchAlbum = r.current.album ?? "";
      }
      phase = "list";
    } catch (e) {
      if (id !== trackId) return;
      fail(e);
      phase = "error";
    }
  }

  onMount(async () => {
    const typing = metadata.asking?.typing;
    await load();
    if (typing) typeIn();
  });

  function next() {
    if (index < ids.length - 1) {
      index += 1;
      void load();
    } else metadata.close();
  }

  function back() {
    if (index > 0) {
      index -= 1;
      void load();
    }
  }

  function pick(o: Offered) {
    picked = o;
    ticks = initialTicks(o.rows);
    phase = "fields";
    error = null;
  }

  // From an album page the search is for the whole release.
  const byAlbum = startAtAlbum;
  const canSearch = $derived(!busy && (byAlbum ? searchAlbum : searchTitle).trim() !== "");

  function search(e: SubmitEvent) {
    e.preventDefault();
    if (!canSearch) return;
    void load(byAlbum ? { title: "", artist: searchArtist, album: searchAlbum } : { title: searchTitle, artist: searchArtist });
  }

  /** A song match opens its details; a release goes to the album step. */
  function choose(o: Offered) {
    if (result?.releases) void toAlbum(o);
    else pick(o);
  }

  function typeIn() {
    if (!result) return;
    const c = result.current;
    typed = {
      title: c.title,
      artist: c.artist ?? "",
      album: c.album ?? "",
      kind: (c.kind as Typed["kind"]) ?? "",
      released: c.released ?? "",
    };
    error = null;
    phase = "typed";
  }

  // After "Edited by you": the song's own details (its site, or its file)
  // for the fields that were typed, to take back.
  const ownBack = $derived.by(() => {
    const p = result?.picked;
    const own = result?.candidates.find((o) => o.candidate.source === "own");
    if (!p || !own) return null;
    const fields = own.rows.filter((r) => !r.same && p.fields.includes(r.field)).map((r) => r.field);
    if (!fields.length) return null;
    const label = own.candidate.source_label === "Your file" ? "Use the file's details" : "Use site details";
    return { own, fields, label };
  });

  async function useOwn() {
    if (!result || !ownBack || busy) return;
    busy = true;
    error = null;
    try {
      await metadata.apply(result.track_id, result.lookup_id, ownBack.own.candidate, ownBack.fields, result.current.title);
      await load();
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }

  const typedChanges = $derived.by(() => {
    if (!result) return 0;
    const c = result.current;
    const differs = (now: string | null, v: string) => v.trim() !== "" && v.trim() !== (now ?? "");
    return [
      differs(c.title, typed.title),
      differs(c.artist, typed.artist),
      differs(c.album, typed.album),
      differs(c.kind, typed.kind),
      differs(c.released, typed.released),
    ].filter(Boolean).length;
  });

  async function applyTyped() {
    if (!result || !typedChanges || busy) return;
    busy = true;
    error = null;
    try {
      await metadata.typed(result.track_id, typed, result.current.title);
      next();
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }

  const KINDS: { value: Typed["kind"]; label: string }[] = [
    { value: "album", label: "Album" },
    { value: "ep", label: "EP" },
    { value: "single", label: "Single" },
  ];

  function toggle(f: Field, on: boolean) {
    const t = new Set(ticks);
    if (on) t.add(f);
    else t.delete(f);
    ticks = t;
  }

  async function apply() {
    if (!result || !picked || !ticks.size || busy) return;
    busy = true;
    error = null;
    try {
      await metadata.apply(result.track_id, result.lookup_id, picked.candidate, [...ticks], result.current.title);
      next();
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }

  async function none() {
    if (!result || busy) return;
    busy = true;
    try {
      await metadata.none(result.track_id);
      next();
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }

  async function undoPick() {
    if (!result || busy) return;
    busy = true;
    try {
      await metadata.undoPick(result.track_id);
      await load();
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }

  async function toAlbum(o: Offered) {
    if (!result || busy) return;
    busy = true;
    error = null;
    try {
      const p = await metadata.plan(result.lookup_id, o.candidate, startAtAlbum ? ids : undefined);
      plan = p;
      planTicks = Object.fromEntries(p.pairs.map((r) => [r.track_id, initialTicks(r.rows)]));
      picked = o;
      phase = "album";
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }

  function togglePair(id: number, f: Field) {
    const t = new Set(planTicks[id] ?? []);
    if (t.has(f)) t.delete(f);
    else t.add(f);
    planTicks = { ...planTicks, [id]: t };
  }

  const planSongs = $derived(
    plan ? plan.pairs.map((p) => ({ track_id: p.track_id, fields: [...(planTicks[p.track_id] ?? [])] })).filter((s) => s.fields.length) : [],
  );

  async function applyAlbum() {
    if (!plan || !planSongs.length || busy) return;
    busy = true;
    error = null;
    try {
      await metadata.applyAlbum(plan, planSongs, plan.release.title ?? "the album");
      // The album is done: the songs picked one by one end here too.
      metadata.close();
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }

  const fileLine = $derived(
    result?.file === "left_alone"
      ? "This song's file is from your library, so only Murmur's own details change. The file itself isn't changed."
      : result?.file === "written"
        ? "Murmur downloaded this file, so its tags change too. A copy is kept first."
        : null,
  );

  const canAlbum = $derived(
    !!picked?.candidate.release_id && (startAtAlbum ? ids.length > 1 : (result?.album_songs ?? 0) > 1),
  );

  function onKey(e: KeyboardEvent) {
    if (e.key !== "Escape") return;
    if (phase === "fields" || phase === "album" || phase === "typed") phase = "list";
    else metadata.close();
  }

  const length = (d: number | null) => (d != null ? formatTime(d) : null);
</script>

<svelte:window onkeydown={onKey} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" onclick={(e) => e.target === e.currentTarget && metadata.close()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="lookup-title">
    <header>
      <h2 id="lookup-title">Look up metadata</h2>
      {#if several}
        <span class="step tabular">Song {index + 1} of {ids.length}</span>
      {/if}
      <button class="icon" title="Close" aria-label="Close" onclick={() => metadata.close()}><Icon name="close" size="sm" /></button>
    </header>

    {#if phase === "loading"}
      <Loading label={asking ? "Asking the song's site, YouTube Music, MusicBrainz, Apple Music and Deezer" : "Opening the song"} />
    {:else if phase === "error"}
      <p class="error" role="alert"><Said text={error} /></p>
    {:else if result}
      {@const cur = result.current}
      <section class="now">
        <span class="label">Now</span>
        <div class="song">
          <strong>{cur.title}</strong>
          <span>{cur.artist ?? "No artist"}</span>
          <span class="quiet">
            {[cur.album, releaseLine({ kind: (cur.kind as "album" | "ep" | "single" | null) ?? null, kind_note: null, released: cur.released }), length(cur.duration)]
              .filter(Boolean)
              .join(" · ") || "No album or date"}
          </span>
        </div>
      </section>

      {#if phase === "list"}
        {#if result.picked}
          {@const p = result.picked}
          {#if p.state === "picked" && p.source_label === "Edited by you"}
            <div class="edited" role="status">
              <Icon name="edit" size="sm" />
              <span class="edited-text">
                <strong>Edited by you</strong>
                <span>{p.fields.map((f) => FIELD_LABEL[f].toLowerCase()).join(", ")} typed in Murmur. The {ownBack?.label === "Use the file's details" ? "file's" : "site's"} own details are kept underneath.</span>
              </span>
              {#if ownBack}
                <button class="text-button" disabled={busy} onclick={useOwn}>{ownBack.label}</button>
              {/if}
              {#if p.can_undo}
                <button class="text-button" disabled={busy} onclick={undoPick}>Undo</button>
              {/if}
            </div>
          {:else}
          <p class="picked">
            {#if p.state === "none"}
              Looked up before: none of the matches was this song.
            {:else}
              Picked before: {p.source_label} · {p.title}{p.album || p.kind || p.released
                ? ` (${[p.album !== p.title ? p.album : null, releaseLine({ kind: (p.kind as "album" | "ep" | "single" | null) ?? null, kind_note: null, released: p.released })].filter(Boolean).join(", ")})`
                : ""}
              {#if p.can_undo}
                <button class="text-button" disabled={busy} onclick={undoPick}>Undo</button>
              {/if}
            {/if}
          </p>
          {/if}
        {/if}
        <form class="search" role="search" onsubmit={search} aria-label="Search with your own words">
          <Icon name="search" size="sm" />
          {#if byAlbum}
            <label class="field">
              <span class="caption">Album</span>
              <input bind:value={searchAlbum} aria-label="Album to search" maxlength="300" spellcheck="false" autocomplete="off" />
            </label>
          {:else}
            <label class="field">
              <span class="caption">Title</span>
              <input bind:value={searchTitle} aria-label="Title to search" maxlength="300" spellcheck="false" autocomplete="off" />
            </label>
          {/if}
          <span class="divider" aria-hidden="true"></span>
          <label class="field">
            <span class="caption">Artist</span>
            <input bind:value={searchArtist} aria-label="Artist to search" placeholder="Any" maxlength="300" spellcheck="false" autocomplete="off" />
          </label>
          <button class="go" type="submit" disabled={!canSearch}>Search</button>
        </form>
        {#if !result.asked}
          <p class="quiet small">
            {byAlbum
              ? "Change the words if you like, then Search for the release on YouTube Music, MusicBrainz, Apple Music and Deezer."
              : "Change the words if you like, then Search to ask the song's site, YouTube Music, MusicBrainz, Apple Music and Deezer."}
          </p>
        {:else}
        {#each result.problems as p (p)}
          <p class="problem">{p}</p>
        {/each}
        {#if result.candidates.length}
          <ul class="candidates" aria-label="Matches">
            {#each shownMatches as o (o.candidate.id)}
              {@const c = o.candidate}
              <li>
                <button class="candidate" class:good={o.fit.good} onclick={() => choose(o)}>
                  <span class="art"><Cover src={c.cover_url} size="fill" /></span>
                  <span class="what">
                    <span class="title">{c.title}</span>
                    <span class="by">{c.artists.join(", ") || "No artist"}</span>
                    <span class="rel">
                      {[c.album, releaseLine(c), countryName(c.country), c.status && c.status !== "Official" ? c.status : null].filter(Boolean).join(" · ")}
                      {#if c.released_note}<span class="quiet">({c.released_note})</span>{/if}
                    </span>
                    <span class="marks">
                      {#each fitMarks(o.fit) as m (m.text)}
                        <span class="mark" class:off={!m.ok}>{m.text}</span>
                      {/each}
                    </span>
                  </span>
                  <span class="source">{c.source_label}</span>
                </button>
              </li>
            {/each}
          </ul>
          {#if split.others.length && !showOthers}
            <button class="text-button more" onclick={() => (showOthers = true)}>
              Show {split.others.length} {split.others.length === 1 ? "song" : "songs"} by other artists with this title
            </button>
          {/if}
          {#if !split.main.length && !showOthers}
            <p class="quiet small">Nothing found by this song's artist.</p>
          {/if}
        {:else}
          <p class="quiet">Nothing found for this song.</p>
        {/if}
        {/if}
        <div class="buttons">
          {#if several}
            <button class="ghost" disabled={index === 0 || busy} onclick={back}>Back</button>
            <button class="ghost" disabled={busy} onclick={next}>Skip</button>
          {/if}
          <span class="grow"></span>
          <button class="ghost" disabled={busy} title="Fill in the details yourself" onclick={typeIn}>Type it in…</button>
          <button class="ghost" disabled={busy} onclick={none}>None of these</button>
        </div>
      {:else if phase === "typed"}
        {@const c = result.current}
        <section class="from"><span>Edited by you</span></section>
        <form
          class="typed"
          onsubmit={(e) => {
            e.preventDefault();
            void applyTyped();
          }}
        >
          <table class="fields">
            <tbody>
              <tr>
                <th scope="row">Title</th>
                <td class="before">{shown("title", c.title)}</td>
                <td class="after"><input bind:value={typed.title} aria-label="Title" maxlength="300" /></td>
              </tr>
              <tr>
                <th scope="row">Artists</th>
                <td class="before">{shown("artist", c.artist)}</td>
                <td class="after"><input bind:value={typed.artist} aria-label="Artists" placeholder="Comma between names" maxlength="300" /></td>
              </tr>
              <tr>
                <th scope="row">Album</th>
                <td class="before">{shown("album", c.album)}</td>
                <td class="after"><input bind:value={typed.album} aria-label="Album" maxlength="300" /></td>
              </tr>
              <tr>
                <th scope="row">Release type</th>
                <td class="before">{shown("kind", c.kind)}</td>
                <td class="after">
                  <span class="chips" role="group" aria-label="Release type">
                    {#each KINDS as k (k.value)}
                      <button
                        type="button"
                        class="chip"
                        class:on={typed.kind === k.value}
                        aria-pressed={typed.kind === k.value}
                        onclick={() => (typed.kind = typed.kind === k.value ? "" : k.value)}>{k.label}</button
                      >
                    {/each}
                  </span>
                </td>
              </tr>
              <tr>
                <th scope="row">Released</th>
                <td class="before">{shown("released", c.released)}</td>
                <td class="after"><input bind:value={typed.released} aria-label="Released" placeholder="2024, 2024-05 or 2024-05-16" maxlength="20" /></td>
              </tr>
            </tbody>
          </table>
          {#if fileLine}<p class="quiet small">{fileLine}</p>{/if}
          {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
          <div class="buttons">
            <button type="button" class="ghost" disabled={busy} onclick={() => (phase = "list")}>Back</button>
            <span class="grow"></span>
            <button type="submit" class="primary" disabled={busy || !typedChanges}>Apply</button>
          </div>
        </form>
      {:else if phase === "fields" && picked}
        {@const c = picked.candidate}
        <section class="from">
          <span>From {c.source_label}{c.album ? ` · ${c.album}` : ""}</span>
          {#if c.link}
            <button class="text-button" onclick={() => c.link && openLink(c.link)}>Open <Icon name="external" size="sm" /></button>
          {/if}
        </section>
        <table class="fields">
          <tbody>
            {#each picked.rows as r (r.field)}
              <tr class:same={r.same}>
                <td class="take">
                  {#if !r.same}
                    <Switch checked={ticks.has(r.field)} onchange={(on) => toggle(r.field, on)} title={`Take the ${FIELD_LABEL[r.field].toLowerCase()}`} />
                  {/if}
                </td>
                <th scope="row">{FIELD_LABEL[r.field]}</th>
                <td class="before" class:gone={ticks.has(r.field)}>
                  {#if r.field === "cover" && result}
                    <span class="cover"><Cover src={coverUrl(result.track_id)} size="fill" /></span>
                  {:else}
                    {shown(r.field, r.current)}
                  {/if}
                </td>
                <td class="arrow" aria-hidden="true">{r.same ? "" : "→"}</td>
                <td class="after" class:taken={ticks.has(r.field)}>
                  {#if r.same}
                    <span class="quiet">same</span>
                  {:else if r.field === "cover"}
                    <span class="cover"><Cover src={r.new} size="fill" /></span>
                  {:else}
                    {shown(r.field, r.new)}
                  {/if}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
        {#if fileLine}<p class="quiet small">{fileLine}</p>{/if}
        {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
        <div class="buttons">
          <button class="ghost" disabled={busy} onclick={() => (phase = "list")}>Back</button>
          <span class="grow"></span>
          {#if canAlbum}
            <button class="ghost" disabled={busy} onclick={() => picked && toAlbum(picked)}>Use this release for the album…</button>
          {/if}
          <button class="primary" disabled={busy || !ticks.size} onclick={apply}>Apply</button>
        </div>
      {:else if phase === "album" && plan}
        <section class="from">
          <span>
            {plan.release.title ?? "Release"} · {plan.release.source_label}{plan.release.kind || plan.release.released
              ? ` · ${releaseLine({ kind: (plan.release.kind as "album" | "ep" | "single" | null) ?? null, kind_note: null, released: plan.release.released })}`
              : ""}
          </span>
        </section>
        {#if plan.pairs.length}
          <ul class="pairs" aria-label="Songs matched to the release">
            {#each plan.pairs as p (p.track_id)}
              <li>
                <span class="num tabular">{p.number ?? ""}</span>
                <span class="pair-title">
                  {p.title}
                  {#if p.candidate.title !== p.title}<span class="quiet"> → {p.candidate.title}</span>{/if}
                </span>
                <span class="chips">
                  {#each p.rows.filter((r) => !r.same) as r (r.field)}
                    <button
                      class="chip"
                      class:on={planTicks[p.track_id]?.has(r.field)}
                      aria-pressed={planTicks[p.track_id]?.has(r.field) ?? false}
                      title={r.field === "cover" ? "Current cover → the release's cover" : `${shown(r.field, r.current)} → ${shown(r.field, r.new)}`}
                      onclick={() => togglePair(p.track_id, r.field)}>{FIELD_LABEL[r.field]}</button
                    >
                  {/each}
                </span>
              </li>
            {/each}
          </ul>
        {:else}
          <p class="quiet">None of the album's songs matches a song on this release by title and length.</p>
        {/if}
        {#if plan.songs_left.length}
          <p class="left">
            <span class="label">Not on this release, left as they are:</span>
            {plan.songs_left.map((s) => s.title).join(", ")}
          </p>
        {/if}
        {#if plan.tracks_left.length}
          <p class="left">
            <span class="label">On the release, not in your library:</span>
            {plan.tracks_left.map((t) => t.title).join(", ")}
          </p>
        {/if}
        {#if error}<p class="error" role="alert"><Said text={error} /></p>{/if}
        <div class="buttons">
          <button class="ghost" disabled={busy} onclick={() => (phase = startAtAlbum ? "list" : "fields")}>Back</button>
          <span class="grow"></span>
          <button class="primary" disabled={busy || !planSongs.length} onclick={applyAlbum}>
            Apply to {planSongs.length} {planSongs.length === 1 ? "song" : "songs"}
          </button>
        </div>
      {/if}
    {/if}
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 20;
    display: grid;
    place-items: center;
    background: var(--color-overlay);
    backdrop-filter: var(--overlay-filter);
  }
  .dialog {
    width: min(var(--lookup-width), calc(100% - var(--space-8)));
    max-height: calc(100% - var(--space-8));
    overflow-y: auto;
    padding: var(--space-6);
    background: var(--color-float);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-float);
  }
  header {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin-bottom: var(--space-4);
  }
  h2 {
    margin: 0;
    flex: 1;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .step {
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  .icon {
    display: grid;
    place-items: center;
    width: var(--control-size);
    height: var(--control-size);
    border: none;
    border-radius: 50%;
    background: transparent;
    color: var(--color-text-secondary);
  }
  .icon:hover {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  .now {
    display: flex;
    gap: var(--space-4);
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-md);
    background: var(--color-surface);
  }
  .label {
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
    min-width: var(--space-8);
  }
  .song {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
    font-size: var(--font-size-sm);
  }
  .song strong {
    font-size: var(--font-size-md);
  }
  .quiet {
    color: var(--color-text-tertiary);
  }
  .small {
    font-size: var(--font-size-sm);
  }
  .edited {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin: var(--space-3) 0 0;
    padding: var(--space-3) var(--space-4);
    border: var(--border-width) solid var(--accent, var(--color-accent-fallback));
    border-radius: var(--radius-md);
    background: var(--color-surface-hover);
    color: var(--accent, var(--color-accent-fallback));
    font-size: var(--font-size-sm);
  }
  .edited strong {
    color: var(--accent, var(--color-accent-fallback));
  }
  .edited-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  .edited-text span {
    color: var(--color-text-secondary);
  }
  .picked,
  .problem {
    margin: var(--space-3) 0 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .problem {
    color: var(--color-text-tertiary);
  }
  .error {
    color: var(--color-danger);
  }
  .candidates,
  .pairs {
    list-style: none;
    margin: var(--space-4) 0 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  .candidate {
    width: 100%;
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-2) var(--space-3);
    border: var(--border-width) solid transparent;
    border-radius: var(--radius-md);
    background: none;
    color: var(--color-text);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .candidate:hover {
    background: var(--color-surface-hover);
  }
  .candidate.good {
    border-color: var(--color-border);
  }
  .art {
    flex: none;
    width: var(--space-8);
    height: var(--space-8);
    border-radius: var(--radius-sm);
    overflow: hidden;
  }
  .what {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    font-size: var(--font-size-sm);
  }
  .title {
    font-weight: var(--font-weight-medium);
    font-size: var(--font-size-md);
  }
  .by,
  .rel {
    color: var(--color-text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .marks {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin-top: var(--space-1);
  }
  .mark {
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
  }
  .mark.off {
    color: var(--color-text-tertiary);
    text-decoration: line-through;
    text-decoration-color: transparent;
  }
  .mark + .mark::before {
    content: "·";
    margin-right: var(--space-2);
    color: var(--color-text-tertiary);
  }
  .source {
    flex: none;
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  .from {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin: var(--space-4) 0 var(--space-2);
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .fields {
    width: 100%;
    border-collapse: collapse;
    font-size: var(--font-size-sm);
  }
  .fields td,
  .fields th {
    padding: var(--space-2) var(--space-2);
    text-align: left;
    vertical-align: middle;
  }
  .fields th {
    color: var(--color-text-tertiary);
    font-weight: var(--font-weight-regular);
    white-space: nowrap;
  }
  .take {
    width: var(--art-sm);
  }
  .before.gone {
    color: var(--color-text-tertiary);
    text-decoration: line-through;
  }
  .after.taken {
    color: var(--color-text);
    font-weight: var(--font-weight-medium);
  }
  .after {
    color: var(--color-text-secondary);
  }
  .arrow {
    color: var(--color-text-tertiary);
  }
  tr.same th,
  tr.same .before {
    color: var(--color-text-tertiary);
  }
  .cover {
    display: inline-block;
    width: var(--art-md);
    height: var(--art-md);
    border-radius: var(--radius-sm);
    overflow: hidden;
    vertical-align: middle;
  }
  .pairs li {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    font-size: var(--font-size-sm);
  }
  .num {
    width: var(--space-6);
    color: var(--color-text-tertiary);
    text-align: right;
  }
  .pair-title {
    flex: 1;
    min-width: 0;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1);
    justify-content: flex-end;
  }
  .search {
    height: var(--button-height);
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin: var(--space-4) 0 var(--space-3);
    padding: 0 var(--space-1) 0 var(--space-4);
    border-radius: var(--radius-pill);
    background: var(--color-surface);
    color: var(--color-text-tertiary);
    transition: background var(--duration-fast) var(--ease);
  }
  .search:focus-within {
    background: var(--color-surface-hover);
  }
  .field {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: var(--space-2);
    cursor: text;
  }
  .caption {
    flex: none;
    color: var(--color-text-tertiary);
    font-size: var(--font-size-xs);
  }
  .field input {
    flex: 1;
    min-width: 0;
    padding: 0;
    border: none;
    background: transparent;
    color: var(--color-text);
    font: inherit;
    font-size: var(--font-size-sm);
    outline: none;
    user-select: text;
  }
  .field input::placeholder {
    color: var(--color-text-tertiary);
  }
  .divider {
    flex: none;
    width: var(--border-width);
    align-self: stretch;
    margin: var(--space-2) 0;
    background: var(--color-border-strong);
  }
  .go {
    flex: none;
    height: calc(var(--button-height) - 2 * var(--space-1));
    padding: 0 var(--space-4);
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-surface-active);
    color: var(--color-text);
    font: inherit;
    font-size: var(--font-size-sm);
    cursor: pointer;
  }
  .go:hover:not(:disabled) {
    background: var(--color-surface-hover);
  }
  .go:disabled {
    color: var(--color-text-tertiary);
    cursor: default;
  }
  .typed input {
    height: var(--pill-height);
    padding: 0 var(--space-3);
    border: var(--border-width) solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-surface);
    color: var(--color-text);
    font: inherit;
    font-size: var(--font-size-sm);
    user-select: text;
  }
  .typed input:focus {
    outline: none;
    border-color: var(--color-border-strong);
  }
  .typed input {
    width: 100%;
  }
  .chip {
    padding: var(--space-1) var(--space-3);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: none;
    color: var(--color-text-tertiary);
    font: inherit;
    font-size: var(--font-size-xs);
    cursor: pointer;
  }
  .chip.on {
    background: var(--color-surface-hover);
    color: var(--color-text);
    border-color: var(--color-text-tertiary);
  }
  .left {
    margin: var(--space-3) 0 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .buttons {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-top: var(--space-5);
  }
  .grow {
    flex: 1;
  }
  .buttons button {
    height: var(--button-height);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    font-weight: var(--font-weight-bold);
  }
  .primary {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .primary:hover:not(:disabled) {
    background: var(--color-primary-bg-hover);
  }
  .ghost {
    background: transparent;
    color: var(--color-text-secondary);
  }
  .ghost:hover:not(:disabled) {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  .text-button {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-secondary);
    font: inherit;
    font-size: var(--font-size-sm);
    cursor: pointer;
  }
  .more {
    margin-top: var(--space-3);
    padding-left: var(--space-3);
  }
  .text-button:hover:not(:disabled) {
    color: var(--color-text);
    text-decoration: underline;
  }
  button:disabled {
    opacity: 0.5;
    cursor: default;
  }
</style>
