<script lang="ts">
  // A community playlist from YouTube Music or SoundCloud: like
  // an album page, cover, title and who made it, then its songs in the
  // playlist's order, more as you scroll. Play, Shuffle, Save (kept in the
  // library as the site has it, synced and read-only) and Make a Murmur copy
  // (the user's own playlist, made at once: these songs are native, so no
  // review). The ⋯ menu has Add all to library (the download
  // question once), Add all to playlist and Open on the site. The cover and
  // title drag onto the library panel to save it.
  import { menuAt } from "../lib/menuat";
  import { untrack } from "svelte";
  import { keep, kept } from "../lib/keep";
  import { hasFile } from "../lib/track";
  import Loading from "../components/Loading.svelte";
  import Skeleton from "../components/Skeleton.svelte";
  import { openPage, siteOf } from "../lib/open";
  import { ApiError, get } from "../lib/api";
  import { usePlayer } from "../lib/player.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import { songSpec, totalLength } from "../lib/pages";
  import { copySitePlaylist, detailsOf, playThrough } from "../lib/sitecopy";
  import { endSitePlaylistDrag, startSitePlaylistDrag } from "../lib/drag.svelte";
  import { nearEnd } from "../lib/paged.svelte";
  import { plainSearchError } from "../lib/search";
  import type { ArtistKey, PlaylistRef, SearchResult, WebPlaylist } from "../lib/types";
  import type { View } from "../lib/view.svelte";
  import TrackList from "../components/TrackList.svelte";
  import Cover from "../components/Cover.svelte";
  import Icon from "../components/Icon.svelte";
  import RowMenu, { divider, type MenuEntry } from "../components/RowMenu.svelte";

  let { view, canImport = false }: { view: View; canImport?: boolean } = $props();
  const player = usePlayer();
  const library = useLibrary();
  const playlists = usePlaylists();
  let menu = $state<{ x: number; y: number; items: MenuEntry[] } | null>(null);

  type Slot = { state: "loading" } | { state: "done"; data: WebPlaylist } | { state: "error"; message: string };
  let slot = $state<Slot>({ state: "loading" });
  let tracks = $state<SearchResult[]>([]);
  let more = $state(false);
  let loadingMore = $state(false);
  let moreError = $state<string | null>(null);
  let adding = $state(false);

  const page = $derived(view.page);
  const q = $derived(page ? `site=${page.site}&id=${encodeURIComponent(page.id)}` : "");
  const siteName = $derived(page?.site === "soundcloud" ? "SoundCloud" : "YouTube Music");

  /** Gives grayed-out songs with no link a key of their own (by place), so
   * the list can show them. */
  function keyed(list: SearchResult[], from: number): SearchResult[] {
    return list.map((t, i) => (t.unavailable && !t.url ? { ...t, url: `unavailable:${from + i}` } : t));
  }

  async function load(key: string, quiet: boolean) {
    if (!quiet) {
      // As it was left, with every page of songs that had been read.
      const had = kept<{ data: WebPlaylist; tracks: typeof tracks; more: boolean }>(`web:${key}`);
      slot = had ? { state: "done", data: had.data } : { state: "loading" };
      tracks = had?.tracks ?? [];
      more = had?.more ?? false;
      if (had) void refreshMarks();
      quiet = had != null;
    }
    try {
      const data = await get<WebPlaylist>(`/api/search/playlist?${key}&offset=0`);
      if (key !== q) return;
      slot = { state: "done", data };
      // Saved: the library follows what the site says now.
      const saved = playlists?.savedSite(data.site, data.id);
      if (saved) void playlists?.refreshSite(saved.id, data);
      if (!quiet || tracks.length <= data.tracks.length) {
        tracks = keyed(data.tracks, 0);
        more = data.more;
      }
      moreError = null;
    } catch (e) {
      if (key === q && !quiet) slot = { state: "error", message: e instanceof ApiError ? e.message : String(e) };
    }
  }

  // load() reads what was kept, which mustn't run it again.
  $effect(() => {
    const key = q;
    if (key) untrack(() => load(key, false));
  });

  $effect(() => {
    if (slot.state === "done" && q === `site=${slot.data.site}&id=${encodeURIComponent(slot.data.id)}`) {
      keep(`web:${q}`, { data: slot.data, tracks, more });
    }
  });

  /** The next songs, as the list nears its end. */
  async function loadMore() {
    if (!more || loadingMore || slot.state !== "done") return;
    const key = q;
    loadingMore = true;
    moreError = null;
    try {
      const data = await get<WebPlaylist>(`/api/search/playlist?${key}&offset=${tracks.length}`);
      if (key !== q) return;
      tracks = [...tracks, ...keyed(data.tracks, tracks.length)];
      more = data.more && data.tracks.length > 0;
    } catch (e) {
      if (key === q) moreError = e instanceof ApiError ? e.message : String(e);
    } finally {
      loadingMore = false;
    }
  }

  // Fresh library marks when a song is added or downloaded: the songs shown
  // so far are asked for again, page by page, from the backend's memory.
  let seenVersion = library.version;
  $effect(() => {
    const v = library.version;
    if (v === seenVersion) return;
    seenVersion = v;
    void refreshMarks();
  });

  async function refreshMarks() {
    const key = q;
    const want = tracks.length;
    const all: SearchResult[] = [];
    try {
      while (all.length < want) {
        const data = await get<WebPlaylist>(`/api/search/playlist?${key}&offset=${all.length}`);
        if (key !== q || !data.tracks.length) break;
        all.push(...keyed(data.tracks, all.length));
        if (!data.more) break;
      }
      if (key === q && all.length >= want) tracks = all;
    } catch {
      // Keep what's shown.
    }
  }

  const p = $derived(slot.state === "done" ? slot.data : null);
  const title = $derived(p?.title ?? page?.name ?? "");
  /** The songs that can play (grayed-out ones are only shown). */
  const playable = $derived(tracks.filter((t) => !t.unavailable));
  const missing = $derived(playable.filter((t) => !t.library));
  const length = $derived(totalLength(playable));
  const count = $derived(p?.track_count ?? null);

  /** Every song of the playlist, read to the end first. */
  async function everything(): Promise<SearchResult[]> {
    while (more && !moreError) {
      const before = tracks.length;
      await loadMore();
      if (tracks.length === before) break;
    }
    return tracks.filter((t) => !t.unavailable);
  }

  async function playAll(shuffle: boolean) {
    if (!player || !playable.length || !p) return;
    // Starts at once with what's shown; the rest joins as it's read.
    player.setShuffle(shuffle);
    try {
      await playThrough(player, { site: p.site, id: p.id }, { have: { tracks, more }, shuffle });
    } catch (e) {
      library.say(e);
    }
  }

  async function addAll() {
    if (adding) return;
    adding = true;
    const list = (await everything()).filter((t) => !t.library);
    const added = await library.addMany(list);
    list.forEach((t, i) => {
      const a = added[i];
      if (a) t.library = { track_id: a.id, downloaded: hasFile(a) };
    });
    adding = false;
  }

  async function addAllTo(to: PlaylistRef) {
    if (!playlists || adding) return;
    adding = true;
    const list = await everything();
    const added = await playlists.addSongs(to, list);
    list.forEach((t, i) => {
      const a = added[i];
      if (a) t.library = { track_id: a.id, downloaded: hasFile(a) };
    });
    adding = false;
    return added.flatMap((a) => (a ? [a.id] : []));
  }

  /** Saved in the library as the site has it, or null. */
  const saved = $derived(p && playlists ? (playlists.savedSite(p.site, p.id) ?? null) : null);
  let copying = $state(false);

  async function toggleSave() {
    if (!p || !playlists) return;
    if (saved) await playlists.removeSite(saved.id);
    else await playlists.saveSite(detailsOf(p));
  }

  /** The user's own copy, made at once and opened. */
  async function makeCopy() {
    if (!p || !playlists || copying) return;
    copying = true;
    const made = await copySitePlaylist(
      playlists,
      { site: p.site, id: p.id, title: p.title },
      { have: { playlist: p, tracks, more }, recordImport: canImport },
    );
    copying = false;
    if (made) view.openPlaylist({ id: made.id, name: made.name });
  }

  function moreMenu(e: MouseEvent) {
    if (!p) return;
    const at = menuAt(e);
    const items: MenuEntry[] = [];
    if (playable.length && (missing.length || more)) items.push({ label: "Add all to library", run: () => void addAll() });
    if (playlists && playable.length) items.push({ ...playlists.addMenu(addAllTo, more ? [] : playable.map((t) => t.library?.track_id)), label: "Add all to playlist" });
    const site = siteOf(p.link);
    if (site) {
      if (items.length) items.push(divider);
      items.push({ label: `Open on ${site}`, run: () => openPage(p.link) });
    }
    menu = { ...at, items };
  }

  function dragStart(e: DragEvent) {
    if (!p || !playlists) {
      e.preventDefault();
      return;
    }
    startSitePlaylistDrag(e, detailsOf(p));
  }

  function openArtist(k: ArtistKey, n: string | null) {
    view.openArtist({ site: k.site, id: k.id, name: n });
  }
</script>

<div data-scroll class="screen">
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <header class="head" oncontextmenu={moreMenu}>
    {#if p?.cover_url}
      <img class="backdrop" src={p.cover_url} alt="" draggable="false" />
    {/if}
    <div class="fade cover-shade"></div>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="cover" draggable={p != null && playlists != null} ondragstart={dragStart} ondragend={endSitePlaylistDrag}>
      <Cover src={p?.cover_url ?? null} size="fill" />
    </div>
    <div class="info on-art">
      <span class="kind">{page?.site === "soundcloud" ? "SoundCloud playlist" : "YouTube Music playlist"}</span>
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <h1 {title} draggable={p != null && playlists != null} ondragstart={dragStart} ondragend={endSitePlaylistDrag}>{title}</h1>
      {#if p}
        <p class="meta tabular">
          {#if p.owner}
            {#if p.owner_page}
              {@const k = p.owner_page}
              <button class="artist" onclick={() => openArtist(k, p.owner)}>{p.owner}</button>
            {:else}
              <span class="artist plain">{p.owner}</span>
            {/if}
          {/if}
          {#if count != null}<span>· {count} {count === 1 ? "song" : "songs"}</span>{/if}
          {#if length && !more}<span>· {length}</span>{/if}
        </p>
        {#if p.description}<p class="description" title={p.description}>{p.description}</p>{/if}
      {/if}
    </div>
  </header>

  <div class="body">
    {#if slot.state === "loading"}
      <Skeleton label={`Loading ${title || "the playlist"}`} />
    {:else if slot.state === "error"}
      <p class="error" role="alert" title={slot.message}>{plainSearchError(slot.message, siteName)}</p>
    {:else if p}
      <div class="actions">
        {#if player && playable.length}
          <button class="play" title="Play" aria-label={`Play ${title}`} onclick={() => playAll(false)}>
            <Icon name="play" filled />
          </button>
          <button class="round" title="Shuffle" aria-label={`Shuffle ${title}`} onclick={() => playAll(true)}>
            <Icon name="shuffle" />
          </button>
        {/if}
        {#if playlists}
          <button
            class="round"
            class:on={saved != null}
            title={saved ? "Saved in your library. Click to remove it" : "Save to your library, synced with the site"}
            aria-label={saved ? `Remove ${title} from your library` : `Save ${title} to your library`}
            aria-pressed={saved != null}
            onclick={toggleSave}
          >
            <Icon name={saved ? "check" : "plus"} />
          </button>
          {#if playable.length}
            <button class="add" title="Make it one of your own playlists, to change as you like" onclick={makeCopy} disabled={copying}>
              <Icon name="playlist-add" size="sm" />Make a Murmur copy
            </button>
          {/if}
        {:else if playable.length && (missing.length || more)}
          <button class="add" onclick={addAll} disabled={adding}>
            <Icon name="plus" size="sm" />Add all to library
          </button>
        {/if}
        {#if adding || copying}<Loading label="Reading the whole playlist" />{/if}
        <button class="round" title="More" aria-label={`More for ${title}`} aria-haspopup="menu" onclick={moreMenu}>
          <Icon name="more" />
        </button>
      </div>
      {#if tracks.length === 0 && !more && !count}
        <p class="quiet">This playlist has no songs that can be played.</p>
      {:else}
        <TrackList {tracks} showSite={false} label={`${title} songs`} onArtist={openArtist} onPlaylist={(pl, at) => view.openPlaylist(pl, at)} />
      {/if}
      <div class="end">
        {#if loadingMore}
          <Loading label="Loading more songs" />
        {:else if moreError}
          <p class="error" title={moreError}>
            {plainSearchError(moreError, siteName)}
            <button class="link-button" onclick={loadMore}>Try again</button>
          </p>
        {:else if more}
          <span class="marker" use:nearEnd={loadMore}></span>
        {:else if count != null && tracks.length < count}
          <p class="quiet small">
            {count - tracks.length} more {count - tracks.length === 1 ? "was" : "were"} removed from {siteName}, which no longer lists {count - tracks.length === 1 ? "it" : "them"} by name.
          </p>
        {/if}
      </div>
    {/if}
  </div>
</div>

{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
{/if}

<style>
  .screen {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
  }
  .head {
    container-type: inline-size;
    position: relative;
    display: flex;
    align-items: flex-end;
    gap: var(--space-6);
    padding: var(--space-7) var(--space-6) var(--space-6);
    overflow: hidden;
  }
  .backdrop {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
    filter: blur(var(--page-blur));
    transform: scale(1.3);
    opacity: 0.45;
    mask-image: var(--page-mask);
  }
  .fade {
    position: absolute;
    inset: 0;
    background: var(--page-fade);
    mask-image: var(--page-mask);
  }
  .cover {
    position: relative;
    flex: none;
    width: var(--release-cover);
  }
  .info {
    position: relative;
    min-width: 0;
  }
  .kind {
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    color: var(--color-text-secondary);
  }
  h1 {
    overflow-wrap: anywhere;
    margin: var(--space-2) 0 var(--space-4);
    font-size: min(calc(var(--font-size-xxl) * 1.5), 9cqi);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
    overflow: hidden;
    text-overflow: ellipsis;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    text-shadow: var(--text-shadow-on-art);
  }
  .meta {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin: 0;
    color: var(--color-text-secondary);
  }
  .description {
    margin: var(--space-3) 0 0;
    max-width: 60ch;
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .artist {
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text);
    font-weight: var(--font-weight-bold);
  }
  button.artist:hover {
    text-decoration: underline;
  }
  .body {
    padding: 0 var(--space-6) var(--space-8);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-5);
    margin: var(--space-5) 0;
  }
  .play {
    width: var(--page-play);
    height: var(--page-play);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .play:hover {
    background: var(--color-primary-bg-hover);
  }
  .round {
    width: var(--control-main);
    height: var(--control-main);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-secondary);
  }
  .round:hover {
    color: var(--color-text);
    background: var(--color-surface-hover);
  }
  .round.on {
    color: var(--color-text);
  }
  [draggable="true"] {
    cursor: grab;
  }
  .add {
    height: var(--button-height);
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
    padding: 0 var(--space-5);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text);
    font-weight: var(--font-weight-bold);
  }
  .add:hover:not(:disabled) {
    background: var(--color-surface-hover);
  }
  .end {
    display: flex;
    justify-content: center;
    min-height: var(--row-height);
    align-items: center;
  }
  .marker {
    display: block;
    width: 100%;
    height: var(--border-width);
  }
  .quiet {
    color: var(--color-text-tertiary);
  }
  .small {
    font-size: var(--font-size-sm);
  }
  .link-button {
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-secondary);
    font: inherit;
    text-decoration: underline;
  }
  .error {
    color: var(--color-danger);
    user-select: text;
  }
</style>
