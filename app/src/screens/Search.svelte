<script lang="ts">
  // Search (24, 25, 28): the Top pill, songs from YouTube Music
  // (songs, videos) and SoundCloud, the library, artists, albums and
  // playlists (online, best match first, with a saved mark on what's in the
  // library; the library's own are under the Library pill), and lyrics. Every source is
  // asked on its own as soon as the query changes, so switching pills is
  // instant and a slow site never holds up the others. Every list keeps
  // loading as you scroll.
  import { keep, kept } from "../lib/keep";
  import { tick, untrack } from "svelte";
  import { get } from "../lib/api";
  import { useLibrary } from "../lib/library.svelte";
  import { useArtists } from "../lib/artists.svelte";
  import { useSongCredits } from "../lib/songcredits.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import { useLyrics } from "../lib/lyrics.svelte";
  import { isSongSource, OFF_PILL, PILLS, SOURCES, type SongSource } from "../lib/search";
  import RowMenu from "../components/RowMenu.svelte";
  import Icon from "../components/Icon.svelte";
  import { MergedList, PagedList, sumCount, type Page, type SongList } from "../lib/paged.svelte";
  import { mergeRanked } from "../lib/rank";
  import { findInLibrary, findOwnAlbums, findOwnArtists, findOwnPlaylists, findOwnProducers, meantProducers, inLibrary, libraryKeys, loadAllTracks } from "../lib/libraryfind";
  import { recent as recentImports } from "../lib/playlistimport";
  import LyricResults from "../components/LyricResults.svelte";
  import LibraryResults from "../components/LibraryResults.svelte";
  import OwnCards from "../components/OwnCards.svelte";
  import SearchSongs from "../components/SearchSongs.svelte";
  import SearchCards from "../components/SearchCards.svelte";
  import SearchTop from "../components/SearchTop.svelte";
  import SpecificSearch from "../components/SpecificSearch.svelte";
  import type { ArtistRef, ReleaseRef, SearchResult, SearchSource, Site, Track, WebPlaylistRef } from "../lib/types";
  import type { View } from "../lib/view.svelte";

  let { view, canImport = false }: { view: View; canImport?: boolean } = $props();

  type Item = ArtistRef | ReleaseRef | WebPlaylistRef;
  const SITES: readonly Site[] = ["youtube", "soundcloud"];

  const library = useLibrary();
  // Null when the artists module is off: no library artists or albums then.
  const artistPages = useArtists();
  // Null when the song credits module is off: no producers then.
  const songCredits = useSongCredits();
  // Null when the playlists module is off: no own playlists, no "Show playlists".
  const playlists = usePlaylists();
  // Null when the lyrics module is off: no Lyrics pill then.
  const lyrics = useLyrics();
  const pills = PILLS;
  // The Songs pill shows any mix of sites, picked with a small filter
  // ; Top's songs are its first few.
  let siteMenu = $state<{ x: number; y: number } | null>(null);
  // The Artists, Albums and Playlists pills get the same filter for their two sites.
  let cardMenu = $state<{ x: number; y: number } | null>(null);
  const isCards = (s: SearchSource) => s === "artists" || s === "albums" || s === "playlists";
  const CARD_SITES: readonly { id: Site; label: string }[] = [
    { id: "youtube", label: "YouTube Music" },
    { id: "soundcloud", label: "SoundCloud" },
  ];
  const cardSites = $derived(view.cardSites);
  const cardLabel = $derived(
    cardSites.length === CARD_SITES.length ? "All sites" : (CARD_SITES.find((x) => x.id === cardSites[0])?.label ?? ""),
  );
  const isActive = (id: SearchSource) => (id === "songs" ? isSongSource(view.source) : view.source === id);
  let lyricCount = $state<number | null>(null);
  /** How many library songs have the words in their lyrics (the Library pill). */
  let lyricMine = $state(0);
  let libraryCount = $state<number | null>(null);
  // A pill remembered from when its module was on isn't there now.
  $effect(() => {
    const s = view.source;
    const ok = pills.some((p) => p.id === s) || (OFF_PILL.includes(s) && (s !== "lyrics" || lyrics != null));
    if (!ok) view.setSource("top");
  });

  const enc = encodeURIComponent;
  const songList = (q: string, s: SongSource) =>
    new PagedList<SearchResult>(
      (o) => get<Page<SearchResult>>(`/api/search?q=${enc(q)}&source=${s}&offset=${o}`),
      (r) => r.source_id || r.url,
    );
  const cardList = (q: string, what: "artists" | "albums" | "playlists", site: Site) =>
    new PagedList<Item>((o) => get<Page<Item>>(`/api/search/${what}?q=${enc(q)}&site=${site}&offset=${o}`), (r) => r.id);
  const bySite = (q: string, what: "artists" | "albums" | "playlists") =>
    Object.fromEntries(SITES.map((s) => [s, cardList(q, what, s)])) as Record<Site, PagedList<Item>>;

  interface Lists {
    songs: Record<SongSource, PagedList<SearchResult>>;
    artists: Record<Site, PagedList<Item>>;
    albums: Record<Site, PagedList<Item>>;
    playlists: Record<Site, PagedList<Item>>;
  }
  let lists = $state<Lists | null>(null);

  // A new query asks every source.
  $effect(() => {
    const q = view.query;
    if (!q) return;
    untrack(() => {
      scrolls.clear();
      // Back on a search: the results and every page of them that was read.
      const had = kept<{ lists: Lists; lyricCount: number | null }>(`search:${q}`);
      const answered = (l: Lists) => Object.values(l).every((g) => Object.values(g as Record<string, PagedList<unknown>>).every((x) => x.state !== "error"));
      if (had && answered(had.lists)) {
        lists = had.lists;
        lyricCount = had.lyricCount;
        for (const s of SOURCES) void had.lists.songs[s.id].refresh();
        return;
      }
      const l: Lists = {
        songs: Object.fromEntries(SOURCES.map((s) => [s.id, songList(q, s.id)])) as Lists["songs"],
        artists: bySite(q, "artists"),
        albums: bySite(q, "albums"),
        playlists: bySite(q, "playlists"),
      };
      lists = l;
      libraryCount = null;
      for (const s of SOURCES) void l.songs[s.id].start();
      for (const s of SITES) {
        void l.artists[s].start();
        void l.albums[s].start();
        void l.playlists[s].start();
      }
      if (lyrics) {
        lyricCount = null;
        lyrics.search(q).then(
          (r) => view.query === q && (lyricCount = r.results.length),
          () => {},
        );
      }
    });
  });

  $effect(() => {
    const q = untrack(() => view.query);
    if (q && lists) keep(`search:${q}`, { lists, lyricCount });
  });

  // When the library changes (a song added or downloaded), the songs shown
  // are asked again quietly: the backend answers from memory with fresh marks.
  let seenVersion = library.version;
  $effect(() => {
    const v = library.version;
    if (v === seenVersion) return;
    seenVersion = v;
    untrack(() => {
      for (const s of SOURCES) void lists?.songs[s.id].refresh();
      void loadTracks();
      void loadImports();
    });
  });

  // The user's own songs, for library albums and the Top pill's count.
  let tracks = $state<Track[]>(kept<Track[]>("search:library") ?? []);
  async function loadTracks() {
    try {
      tracks = await loadAllTracks(get);
      keep("search:library", tracks);
    } catch {
      tracks = [];
    }
  }
  void loadTracks();

  // Playlists saved from a link, for the saved mark on online playlists.
  let imported = $state<string[]>([]);
  async function loadImports() {
    if (!canImport) return;
    try {
      imported = (await recentImports()).filter((i) => !i.undone_at).map((i) => i.record.link);
    } catch {
      imported = [];
    }
  }
  // Again whenever the playlists change (one saved or deleted).
  $effect(() => {
    void playlists?.list;
    untrack(() => void loadImports());
  });

  // Saved site playlists, and the user's playlists copied from one (the
  // link is in their description), carry the saved mark too.
  const savedLinks = $derived([
    ...imported,
    ...(playlists?.sites.map((p) => p.link) ?? []),
    ...(playlists?.list.map((p) => p.description?.match(/https?:\/\/\S+/)?.[0] ?? null).filter((l): l is string => l != null) ?? []),
  ]);
  const keys = $derived(
    libraryKeys(artistPages?.credits ?? null, tracks, artistPages ? (t) => artistPages.firstPage(t)?.id ?? null : null, savedLinks),
  );
  const saved = (item: Item, kind: "artists" | "albums" | "playlists") =>
    inLibrary(item as Parameters<typeof inLibrary>[0], keys, kind);

  const ownArtists = $derived(artistPages ? findOwnArtists(artistPages.credits, view.query) : []);
  const ownProducers = $derived(artistPages && songCredits ? findOwnProducers(songCredits.producers, view.query) : []);
  /** The library songs made by the producer whose name was typed. */
  const producedSongs = $derived.by(() => {
    const who = meantProducers(ownProducers, view.query);
    const ids = new Set(who.flatMap((p) => p.tracks));
    return { who, tracks: ids.size ? tracks.filter((t) => ids.has(t.id)) : [] };
  });
  const ownAlbums = $derived(
    artistPages ? findOwnAlbums(tracks, view.query, (t) => artistPages.firstPage(t)?.id ?? null) : [],
  );
  const ownPlaylists = $derived(playlists ? findOwnPlaylists(playlists.list, view.query) : []);
  const librarySongs = $derived(tracks.length ? findInLibrary(tracks, view.query, songCredits?.names).total : null);

  function count(s: SearchSource): string | null {
    if (!lists) return null;
    if (s === "top") return null;
    if (s === "library") return libraryCount != null ? String(libraryCount) : librarySongs != null ? String(librarySongs) : null;
    if (s === "lyrics") return lyricCount != null ? String(lyricCount) : null;
    if (s === "artists") return sumCount(SITES.filter((x) => cardSites.includes(x)).map((x) => lists!.artists[x]), 0);
    if (s === "albums") return sumCount(SITES.filter((x) => cardSites.includes(x)).map((x) => lists!.albums[x]), 0);
    if (s === "playlists") return sumCount(SITES.filter((x) => cardSites.includes(x)).map((x) => lists!.playlists[x]), 0);
    if (isSongSource(s)) return songs?.count ?? null;
    return null;
  }

  /** The site a song search asks, for an error that says it couldn't be reached. */
  const SITE_NAMES: Record<SongSource, string> = { songs: "YouTube Music", videos: "YouTube", soundcloud: "SoundCloud" };
  const sites = $derived(view.songSites);
  const sourceLabel = $derived(
    sites.length === SOURCES.length
      ? "All sites"
      : sites.map((s) => SOURCES.find((x) => x.id === s)?.label ?? s).join(" + "),
  );
  const siteNames = $derived(sites.map((s) => SITE_NAMES[s]).join(" and "));
  /** The Songs pill's list: one site's, or the picked sites merged (best
   *  title match first, then the sites taking turns). */
  const songs = $derived.by((): SongList<SearchResult> | null => {
    const l = lists;
    if (!l) return null;
    if (sites.length === 1) return l.songs[sites[0]];
    const q = view.query;
    return new MergedList(
      sites.map((s) => ({ name: SITE_NAMES[s], list: l.songs[s] })),
      (items) => mergeRanked(q, items, (r: SearchResult) => [r.title]),
    );
  });

  // Each pill keeps its own scroll position while the query stays.
  let body = $state<HTMLElement | null>(null);
  const scrolls = new Map<SearchSource, number>();
  let shownSource = untrack(() => view.source);
  $effect(() => {
    const s = view.source;
    if (s === shownSource) return;
    untrack(() => {
      if (body) scrolls.set(shownSource, body.scrollTop);
      shownSource = s;
      void tick().then(() => {
        if (body) body.scrollTop = scrolls.get(s) ?? 0;
      });
    });
  });
</script>

<div class="screen">
  <header>
    {#if view.source === "specific"}<h1>Advanced search</h1>{:else}<h1 title={view.query}>{view.query}</h1>{/if}
    <div class="pills" role="tablist" aria-label="Where to search">
      {#each pills as s (s.id)}
        {@const n = count(s.id)}
        <button
          role="tab"
          class="pill"
          class:active={isActive(s.id)}
          class:empty={n === "0"}
          aria-selected={isActive(s.id)}
          onclick={() => view.setSource(s.id)}
        >
          <!-- The count's room is kept while searching, so the pills don't shift when it arrives. -->
          {s.label}{#if s.id !== "top"}<span class="n tabular">{n ?? ""}</span>{/if}
        </button>
      {/each}
      {#if isCards(view.source)}
        <button
          class="filter"
          aria-haspopup="menu"
          title="Which site's results"
          onclick={(e) => {
            const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
            cardMenu = { x: r.left, y: r.bottom + 4 };
          }}
        >
          {cardLabel}<Icon name="chevron" size="sm" />
        </button>
      {/if}
      {#if isSongSource(view.source)}
        <button
          class="filter"
          aria-haspopup="menu"
          title="Which site's songs"
          onclick={(e) => {
            const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
            siteMenu = { x: r.left, y: r.bottom + 4 };
          }}
        >
          {sourceLabel}<Icon name="chevron" size="sm" />
        </button>
      {/if}
    </div>
  </header>

  {#if siteMenu}
    <RowMenu
      x={siteMenu.x}
      y={siteMenu.y}
      items={SOURCES.map((s) => ({
        label: s.label,
        on: sites.includes(s.id),
        stay: true,
        run: () => view.toggleSongSite(s.id),
      }))}
      onClose={() => (siteMenu = null)}
    />
  {/if}

  {#if cardMenu}
    <RowMenu
      x={cardMenu.x}
      y={cardMenu.y}
      items={CARD_SITES.map((s) => ({
        label: s.label,
        on: cardSites.includes(s.id),
        stay: true,
        run: () => view.toggleCardSite(s.id),
      }))}
      onClose={() => (cardMenu = null)}
    />
  {/if}

  <div class="body" data-scroll bind:this={body}>
    {#if view.source === "specific"}
      <SpecificSearch {view} {tracks} credits={artistPages?.credits ?? null} {lyrics} />
    {:else if !lists}
      <!-- Nothing searched yet. -->
    {:else if view.source === "top"}
      <SearchTop
        {view}
        songs={songs ?? lists.songs.songs}
        songSource="songs"
        songSite={siteNames}
        songAlbum={sites.includes("songs")}
        artists={lists.artists}
        albums={lists.albums}
        playlists={lists.playlists}
        {saved}
        {librarySongs}
        {canImport}
        {lyrics}
        {lyricCount}
        producers={ownProducers}
        produced={producedSongs}
      />
    {:else if isSongSource(view.source)}
      {#key sites.join()}
        <SearchSongs
          list={songs ?? lists.songs.songs}
          {view}
          label={sourceLabel}
          site={siteNames}
          showAlbum={sites.includes("songs")}
          onLibrary={() => view.setSource("library")}
        />
      {/key}
    {:else if view.source === "library"}
      <OwnCards {view} artists={ownArtists} albums={ownAlbums} playlists={ownPlaylists} producers={ownProducers} />
      <LibraryResults query={view.query} {view} producers={ownProducers.length > 0} inLyrics={!!lyrics && !!lyricMine} onCount={(n) => (libraryCount = n)} />
      {#if lyrics}
        <LyricResults query={view.query} {lyrics} libraryOnly onMine={(n) => (lyricMine = n)} onOpenPlaylist={(p, at) => view.openPlaylist(p, at)} onArtist={(a, name) => view.openArtist({ ...a, name })} />
      {/if}
    {:else if view.source === "lyrics" && lyrics}
      <LyricResults query={view.query} {lyrics} online={lists.songs.songs} onOpenPlaylist={(p, at) => view.openPlaylist(p, at)} onArtist={(a, name) => view.openArtist({ ...a, name })} onCount={(n) => (lyricCount = n)} />
    {:else if view.source === "artists"}
      <SearchCards kind="artists" {view} lists={lists.artists} {saved} sites={cardSites} />
    {:else if view.source === "albums"}
      <SearchCards kind="albums" {view} lists={lists.albums} {saved} sites={cardSites} />
    {:else if view.source === "playlists"}
      <SearchCards kind="playlists" {view} lists={lists.playlists} {saved} {canImport} sites={cardSites} />
    {/if}
  </div>
</div>

<style>
  .screen {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  header {
    flex: none;
    padding: var(--space-6) var(--space-6) var(--space-5);
  }
  h1 {
    margin: 0 0 var(--space-4);
    font-size: var(--font-size-xxl);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .pills {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-3);
  }
  .pill {
    flex: none;
    white-space: nowrap;
    height: var(--pill-height);
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-surface-raised);
    color: var(--color-text);
    font-weight: var(--font-weight-medium);
    transition: background var(--duration-fast) var(--ease);
  }
  .pill:hover:not(.active) {
    background: var(--color-surface-hover);
  }
  /* Found nothing: still there to click, but stepped back. */
  .pill.empty:not(.active) {
    color: var(--color-text-tertiary);
  }
  .pill.active {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .n {
    min-width: var(--pill-count);
    font-size: var(--font-size-sm);
    opacity: 0.6;
  }
  .filter {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    height: var(--pill-height);
    padding: 0 var(--space-3);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .filter:hover {
    color: var(--color-text);
    background: var(--color-surface-hover);
  }
  /* The header and pills stay put; only the results scroll. */
  .body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0 var(--space-6) var(--space-6);
  }
</style>
