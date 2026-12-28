<script lang="ts">
  // One mix, laid out as a playlist is: banner, Play and Shuffle, then its
  // songs with why each is there. Nothing here is in the library unless it
  // was already, or is put there from a song's row or by saving the mix.
  import { menuAt } from "../lib/menuat";
  import Said from "./Said.svelte";
  import { onDestroy, untrack } from "svelte";
  import { del, post, put, songArt } from "../lib/api";
  import { useArtists } from "../lib/artists.svelte";
  import { asResult, discoverView, Live, openByName, type MixSeed } from "../lib/discovery.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { rowSpec, totalLength } from "../lib/pages";
  import { usePlayer } from "../lib/player.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import { trackArt } from "../lib/track";
  import type { ArtistKey, SearchResult, Site } from "../lib/types";
  import type { View } from "../lib/view.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import FolderCover from "./FolderCover.svelte";
  import Icon from "./Icon.svelte";
  import Loading from "./Loading.svelte";
  import MixPicker from "./MixPicker.svelte";
  import PageHead from "./PageHead.svelte";
  import ReasonText from "./ReasonText.svelte";
  import RowMenu, { type MenuEntry } from "./RowMenu.svelte";
  import Skeleton from "./Skeleton.svelte";
  import TrackList from "./TrackList.svelte";

  let { view }: { view: View } = $props();
  const player = usePlayer();
  const library = useLibrary();
  const playlists = usePlaylists();
  // Null when the artists module is off.
  const artistPages = useArtists();

  interface Seed {
    id: number;
    kind: "artist" | "song";
    name: string;
    artist: string | null;
    url: string | null;
    site: Site | null;
    page_id: string | null;
  }
  interface MixSong {
    key: string;
    url: string | null;
    track_id: number | null;
    title: string;
    artist: string | null;
    duration: number | null;
    cover_url: string | null;
    reason: string;
    pinned: boolean;
    artist_page: { site: Site; id: string } | null;
    downloaded: boolean;
  }
  interface Mix {
    id: number;
    name: string;
    mix_in: number;
    auto: boolean;
    seeds: Seed[];
    songs: MixSong[];
    refreshing: boolean;
    error: string | null;
  }

  /** How much of a mix is the user's own music: a few named amounts. */
  const AMOUNTS = [
    { value: 0, label: "None" },
    { value: 30, label: "Some" },
    { value: 50, label: "Half" },
    { value: 80, label: "Most" },
  ];

  let adding = $state(false);
  let deleting = $state(false);
  let menu = $state<{ x: number; y: number; items: MenuEntry[] } | null>(null);
  /** The song just taken out, for Undo. */
  let out = $state<MixSong | null>(null);
  /** The amount just chosen, shown until the mix says the same. */
  let chosen = $state<number | null>(null);
  let choice = 0;

  const live = new Live<Mix>(() => `/api/discovery/mixes/${discoverView.mix}`);
  const mix = $derived(live.data && live.data.id === discoverView.mix ? live.data : null);
  onDestroy(() => live.stop());

  $effect(() => {
    const id = discoverView.mix;
    untrack(() => {
      adding = false;
      out = null;
      chosen = null;
      if (id != null) void live.load();
    });
  });

  // A mix deleted elsewhere: back to the list.
  $effect(() => {
    if (live.error && !mix) discoverView.mix = null;
  });

  async function act(what: () => Promise<unknown>) {
    try {
      await what();
      await live.load();
    } catch (e) {
      library.say(e);
    }
  }

  const path = (id: number) => `/api/discovery/mixes/${id}`;

  function pick(seed: MixSeed) {
    adding = false;
    const id = mix!.id;
    void act(() => post(`${path(id)}/seeds`, { seed }));
  }

  /** The nearest named amount to what the mix has. */
  const amount = $derived.by(() => {
    const have = chosen ?? mix?.mix_in ?? 0;
    return AMOUNTS.reduce((best, a) => (Math.abs(a.value - have) < Math.abs(best.value - have) ? a : best)).value;
  });

  async function choose(value: number) {
    const id = mix!.id;
    const mine = ++choice;
    chosen = value;
    await act(() => put(path(id), { mix_in: value }));
    if (mine === choice) chosen = null;
  }

  /** A mix's song as a row of a song list. A library song is that song. */
  function row(s: MixSong): SearchResult {
    const r = asResult({ ...s, url: s.url ?? `strata:track/${s.track_id}`, release_page: null });
    if (s.track_id == null) return r;
    const credits = artistPages?.creditsOf({ id: s.track_id, artist: s.artist }) ?? [];
    return {
      ...r,
      local: true,
      library: { track_id: s.track_id, downloaded: s.downloaded },
      cover_url: s.cover_url ?? trackArt({ id: s.track_id }),
      artists: credits,
      artist_page: credits[0]?.page ?? r.artist_page,
    };
  }
  let rows = $state<SearchResult[]>([]);
  $effect(() => {
    rows = (mix?.songs ?? []).map(row);
  });

  /** The mix's song behind a row. */
  const songOf = (r: SearchResult) => mix?.songs.find((s) => (s.url ?? `strata:track/${s.track_id}`) === r.url);

  function play(shuffle: boolean) {
    if (!player || !rows.length) return;
    player.setShuffle(shuffle);
    void player.playItems(
      rows.map((r) => rowSpec(r)),
      shuffle ? Math.floor(Math.random() * rows.length) : 0,
    );
  }

  async function saveAsPlaylist() {
    if (!mix || !playlists) return;
    const songs = rows;
    await playlists.addToNew(async (p) => {
      // Songs from the sites go into the library first, as anywhere else.
      const added = await library.addMany(songs.filter((r) => !r.library));
      let next = 0;
      const ids = songs.map((r) => r.library?.track_id ?? added[next++]?.id).filter((id): id is number => id != null);
      await playlists.addTracks(p, ids);
    });
  }

  function takeOut(songs: MixSong[], removed: boolean) {
    const id = mix!.id;
    out = removed && songs.length === 1 ? songs[0] : null;
    void act(async () => {
      for (const s of songs) await post(`${path(id)}/remove`, { key: s.key, removed });
    });
  }

  function pin(songs: MixSong[], pinned: boolean) {
    const id = mix!.id;
    void act(async () => {
      for (const s of songs) await post(`${path(id)}/pin`, { key: s.key, pinned });
    });
  }

  /** The mix's own items in a song's menu. */
  function extra(rs: SearchResult[]) {
    const songs = rs.map(songOf).filter((s) => s != null);
    const pinned = songs.every((s) => s.pinned);
    return [
      { label: pinned ? "Unpin from this mix" : "Keep in this mix", run: () => pin(songs, !pinned) },
      { label: "Leave out of this mix", run: () => takeOut(songs, true) },
    ];
  }

  function moreMenu(e: MouseEvent) {
    menu = { ...menuAt(e), items: [{ label: "Delete mix", run: () => (deleting = true) }] };
  }

  async function remove() {
    deleting = false;
    if (!mix) return;
    try {
      await del(path(mix.id));
      discoverView.mix = null;
    } catch (e) {
      library.say(e);
    }
  }

  const length = $derived(totalLength(rows));
  /** Up to four different pictures for the cover. */
  const covers = $derived.by(() => {
    const seen = new Set<string>();
    return rows
      .flatMap((r) => {
        const src = songArt(r);
        if (!src || seen.has(src)) return [];
        seen.add(src);
        return [{ track_id: r.library?.track_id ?? 0, src }];
      })
      .slice(0, 4);
  });
  const openArtist = (a: ArtistKey, name: string | null) => view.openArtist({ ...a, name });
  const lookUp = (name: string, url: string) => void openByName(view, library, artistPages, name, url);
  /** A pill's artist: their page where the pick came with one, else by name. */
  function openPick(s: Seed) {
    const name = s.kind === "artist" ? s.name : s.artist!;
    if (s.kind === "artist" && s.site && s.page_id) return view.openArtist({ site: s.site, id: s.page_id, name });
    lookUp(name, s.url ?? "");
  }
</script>

<div class="screen">
  <PageHead onMenu={moreMenu} backdrop={covers[0]?.src ?? null}>
    {#snippet cover()}
      <span class="cover"><FolderCover {covers} icon="playlist" size="fill" /></span>
    {/snippet}
    <button class="back" onclick={() => (discoverView.mix = null)}><Icon name="back" size="sm" />All mixes</button>
    <span class="kind">{mix?.auto ? "Made for you" : "Mix"}</span>
    <h1 title={mix?.name}>{mix?.name ?? ""}</h1>
    {#if mix}
      <p class="meta tabular">
        <span>{mix.songs.length} {mix.songs.length === 1 ? "song" : "songs"}</span>
        {#if length}<span>· {length}</span>{/if}
        {#if mix.auto}<span>· New every Monday</span>{/if}
      </p>
    {/if}
  </PageHead>

  <div class="body">
    {#if !mix}
      <Skeleton count={8} label="Opening the mix" />
    {:else}
      <div class="actions">
        {#if player}
          <button class="page-play" title="Play" aria-label={`Play ${mix.name}`} disabled={!rows.length} onclick={() => play(false)}>
            <Icon name="play" filled />
          </button>
          <button class="page-round" title="Shuffle" aria-label={`Shuffle ${mix.name}`} disabled={!rows.length} onclick={() => play(true)}>
            <Icon name="shuffle" />
          </button>
        {/if}
        {#if playlists}
          <button class="page-round" title="Save as playlist" aria-label="Save as playlist" disabled={!rows.length} onclick={() => void saveAsPlaylist()}>
            <Icon name="playlist-add" />
          </button>
        {/if}
        {#if mix.refreshing}
          <Loading label="Looking" />
        {:else}
          <button class="page-round" title="Refresh: pinned songs stay" aria-label="Refresh" onclick={() => void act(() => post(`${path(mix.id)}/refresh`))}>
            <Icon name="retry" />
          </button>
        {/if}
        {#if !mix.auto}
          <button class="page-round" title="More" aria-label={`More for ${mix.name}`} aria-haspopup="menu" onclick={moreMenu}>
            <Icon name="more" />
          </button>
        {/if}
        <div class="amounts" role="radiogroup" aria-label="How much from your library">
          <span class="quiet">From your library</span>
          <span class="steps">
            {#each AMOUNTS as a (a.value)}
              <button role="radio" aria-checked={amount === a.value} class:on={amount === a.value} onclick={() => void choose(a.value)}>{a.label}</button>
            {/each}
          </span>
        </div>
      </div>

      <div class="seeds" aria-label="Built from">
        <span class="quiet">Built from</span>
        {#each mix.seeds as s (s.id)}
          <span class="chip">
            <span class="chip-name">
              {#if s.kind === "artist"}
                <button class="name-link" onclick={() => openPick(s)}>{s.name}</button>
              {:else}
                {s.name}{#if s.artist}{" · "}<button class="name-link" onclick={() => openPick(s)}>{s.artist}</button>{/if}
              {/if}
            </span>
            {#if mix.seeds.length > 1 && !mix.auto}
              <button class="chip-x" title="Remove" aria-label={`Remove ${s.name} from the mix's picks`} onclick={() => void act(() => del(`${path(mix.id)}/seeds/${s.id}`))}>
                <Icon name="close" size="sm" />
              </button>
            {/if}
          </span>
        {/each}
        {#if !mix.auto}
          <button class="quiet-button" aria-expanded={adding} onclick={() => (adding = !adding)}><Icon name="plus" size="sm" />Add</button>
        {/if}
      </div>
      {#if adding}<div class="adding"><MixPicker onPick={pick} /></div>{/if}

      {#if mix.error && !mix.refreshing}
        <p class="problem" role="alert"><Said text={mix.error} /></p>
      {/if}
      {#if out}
        <p class="undo">Left “{out.title}” out of this mix. <button class="quiet-button" onclick={() => takeOut([out!], false)}>Undo</button></p>
      {/if}

      {#if !mix.songs.length && mix.refreshing}
        <Skeleton count={8} label="Filling the mix" />
      {:else}
        <TrackList
          tracks={rows}
          label={mix.name}
          headed
          showSite={false}
          note={{ heading: "Relation", of: (r) => songOf(r)?.reason ?? "" }}
          {extra}
          onArtist={openArtist}
          onName={(n, r) => lookUp(n, r.url)}
          onDelete={(rs) => takeOut(rs.map(songOf).filter((s) => s != null), true)}
          onPlaylist={(p, at) => view.openPlaylist(p, at)}
        >
          {#snippet noteCell(r)}
            <ReasonText reason={songOf(r)?.reason ?? ""} onArtist={(n) => lookUp(n, r.url)} />
          {/snippet}
          {#snippet rowActions(r)}
            {@const s = songOf(r)}
            {#if s}
              <button class="icon" class:on={s.pinned} aria-pressed={s.pinned} title={s.pinned ? "Unpin" : "Keep when refreshing"} aria-label={`Keep ${s.title} when refreshing`} onclick={() => pin([s], !s.pinned)}>
                <Icon name="pin" size="sm" />
              </button>
              <button class="icon" title="Leave out of this mix" aria-label={`Leave ${s.title} out of this mix`} onclick={() => takeOut([s], true)}>
                <Icon name="close" size="sm" />
              </button>
            {/if}
          {/snippet}
        </TrackList>
      {/if}
    {/if}
  </div>
</div>

{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
{/if}
{#if deleting && mix}
  <ConfirmDialog
    title={`Delete “${mix.name}”?`}
    note="Only the mix goes. Songs in your library and playlists stay."
    confirm="Delete mix"
    onAnswer={(yes) => (yes ? void remove() : (deleting = false))}
  />
{/if}

<style>
  .screen {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    /* A list that grows or shrinks mustn't move everything sideways. */
    scrollbar-gutter: stable;
    overflow-x: hidden;
  }
  .cover {
    position: relative;
    flex: none;
    width: var(--release-cover);
  }
  .back {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-bottom: var(--space-4);
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .back:hover {
    color: var(--color-text);
  }
  .body {
    padding: 0 var(--space-6) var(--space-8);
  }
  .actions,
  .seeds {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-5);
    padding: var(--space-4) 0;
  }
  .seeds {
    gap: var(--space-3);
    padding-top: 0;
  }
  button:disabled {
    opacity: 0.5;
  }
  .amounts {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-3);
    margin-left: auto;
    font-size: var(--font-size-sm);
  }
  .steps {
    display: inline-flex;
    padding: var(--space-1);
    border-radius: var(--radius-pill);
    background: var(--color-surface-raised);
  }
  .steps button {
    height: var(--pill-height);
    padding: 0 var(--space-4);
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-secondary);
  }
  .steps button:hover:not(.on) {
    color: var(--color-text);
  }
  .steps button.on {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .adding {
    margin-bottom: var(--space-5);
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    max-width: 100%;
    height: var(--pill-height);
    padding: 0 var(--space-4);
    border-radius: var(--radius-pill);
    background: var(--color-surface-raised);
  }
  .chip-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .name-link {
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
  }
  .name-link:hover {
    text-decoration: underline;
  }
  .chip-x {
    display: inline-flex;
    padding: 0;
    border: none;
    background: transparent;
    color: var(--color-text-tertiary);
  }
  .chip-x:hover {
    color: var(--color-text);
  }
  .problem {
    margin: 0 0 var(--space-3);
    color: var(--color-warning);
  }
  .quiet {
    color: var(--color-text-tertiary);
  }
  .quiet-button {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    height: var(--pill-height);
    padding: 0 var(--space-4);
    border: var(--border-width) solid var(--color-border);
    border-radius: var(--radius-pill);
    background: transparent;
    white-space: nowrap;
  }
  .quiet-button:hover {
    background: var(--color-surface-hover);
  }
  .undo {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-3);
    margin: 0 0 var(--space-3);
  }
  .icon {
    display: grid;
    place-items: center;
    width: var(--control-size);
    height: var(--control-size);
    padding: 0;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-tertiary);
    opacity: 0;
  }
  :global(.row:hover) .icon,
  .icon:focus-visible,
  .icon.on {
    opacity: 1;
  }
  .icon:hover {
    color: var(--color-text);
    background: var(--color-surface-active);
  }
  .icon.on {
    color: var(--accent, var(--color-accent-fallback));
  }
</style>
