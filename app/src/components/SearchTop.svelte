<script lang="ts">
  // The Top pill on Search: the best of each kind on one page,
  // the first songs of the Songs pill (same site filter, same order), then one row each of artists, albums
  // and playlists (online, best match first, saved ones marked), each with
  // "See all" to its pill. Producers are known only from the user's own songs;
  // typing one's name shows the songs they made.
  import SearchSongs from "./SearchSongs.svelte";
  import SearchCards from "./SearchCards.svelte";
  import LyricResults from "./LyricResults.svelte";
  import CreditsLeft from "./CreditsLeft.svelte";
  import TrackList from "./TrackList.svelte";
  import { useArtists } from "../lib/artists.svelte";
  import { trackRow } from "../lib/pages";
  import ProducerCards from "./ProducerCards.svelte";
  import { useSongCredits, type Producer } from "../lib/songcredits.svelte";
  import type { LyricsStore } from "../lib/lyrics.svelte";
  import type { PagedList, SongList } from "../lib/paged.svelte";
  import type { ArtistRef, ReleaseRef, SearchResult, SearchSource, Site, Track, WebPlaylistRef } from "../lib/types";
  import type { View } from "../lib/view.svelte";

  type Item = ArtistRef | ReleaseRef | WebPlaylistRef;

  let {
    view,
    songs,
    songSource = "songs",
    songSite = "YouTube Music",
    songAlbum = true,
    artists,
    albums,
    playlists,
    saved,
    librarySongs,
    canImport = false,
    lyrics = null,
    lyricCount = null,
    producers = [],
    produced = { who: [], tracks: [] },
  }: {
    view: View;
    /** The Songs pill's list, as its site filter has it: Top shows its first few. */
    songs: SongList<SearchResult>;
    songSource?: SearchSource;
    songSite?: string;
    /** YouTube Music is among the sites: the Album column shows. */
    songAlbum?: boolean;
    artists: Record<Site, PagedList<Item>>;
    albums: Record<Site, PagedList<Item>>;
    playlists: Record<Site, PagedList<Item>> | null;
    saved: (item: Item, kind: "artists" | "albums" | "playlists") => boolean;
    /** How many library songs match, once known. */
    librarySongs: number | null;
    canImport?: boolean;
    /** Null when the lyrics module is off. */
    lyrics?: LyricsStore | null;
    /** How many songs' lyrics hold the words, once known. */
    lyricCount?: number | null;
    /** Producers of library songs that match. */
    producers?: Producer[];
    /** The producer whose name was typed (or several with that name), and the library songs they made. */
    produced?: { who: Producer[]; tracks: Track[] };
  } = $props();

  /** A row is shown while it's loading or has something; hidden when every source came back empty. */
  function shown(lists: Record<Site, PagedList<Item>> | null): boolean {
    if (!lists) return false;
    const all = [lists.youtube, lists.soundcloud];
    return all.some((l) => l.state === "loading" || l.items.length > 0);
  }

  const artistPages = useArtists();
  const credits = useSongCredits();
  const producedRows = $derived(produced.tracks.slice(0, 5).map((t) => trackRow(t, artistPages?.creditsOf(t))));

  /** Their page; the Library pill when several people have the name. */
  function allProduced() {
    const [p, more] = produced.who;
    if (more || !artistPages || !credits) go("library");
    else view.openArtist({ ...credits.pageOf(p, artistPages), name: p.name });
  }

  const go = (s: SearchSource) => view.setSource(s);
</script>

{#snippet heading(title: string, to: SearchSource)}
  <div class="row-head">
    <h2>{title}</h2>
    <button class="see-all" onclick={() => go(to)}>See all</button>
  </div>
{/snippet}

<div class="top">
  <section>
    {@render heading("Songs", songSource)}
    <SearchSongs list={songs} {view} label={`${songSite} songs`} site={songSite} showAlbum={songAlbum} limit={5} onLibrary={() => go("library")} />
    {#if librarySongs}
      <p class="quiet small">
        {librarySongs}
        {librarySongs === 1 ? "of your songs matches" : "of your songs match"}.
        <button class="link-button" onclick={() => go("library")}>Show them</button>
      </p>
    {/if}
  </section>
  {#if producedRows.length}
    <section>
      <div class="row-head">
        <h2>Produced by {produced.who[0].name}</h2>
        <button class="see-all" onclick={allProduced}>See all</button>
      </div>
      <TrackList showSite tracks={producedRows} label={`Produced by ${produced.who[0].name}`} onArtist={(a, name) => view.openArtist({ ...a, name })} onPlaylist={(p, at) => view.openPlaylist(p, at)} />
      <CreditsLeft {view} />
    </section>
  {/if}
  {#if lyrics && lyricCount}
    <section>
      {@render heading("Lyrics", "lyrics")}
      <LyricResults query={view.query} {lyrics} limit={3} onOpenPlaylist={(p, at) => view.openPlaylist(p, at)} onArtist={(a, name) => view.openArtist({ ...a, name })} />
    </section>
  {/if}
  {#if shown(artists)}
    <section>
      {@render heading("Artists", "artists")}
      <SearchCards kind="artists" {view} lists={artists} {saved} limit={8} />
    </section>
  {/if}
  {#if producers.length}
    <section>
      {@render heading("Producers", "library")}
      <ProducerCards {view} {producers} oneRow />
    </section>
  {/if}
  {#if shown(albums)}
    <section>
      {@render heading("Albums", "albums")}
      <SearchCards kind="albums" {view} lists={albums} {saved} limit={8} />
    </section>
  {/if}
  {#if playlists && shown(playlists)}
    <section>
      {@render heading("Playlists", "playlists")}
      <SearchCards kind="playlists" {view} lists={playlists} {saved} limit={8} {canImport} />
    </section>
  {/if}
</div>

<style>
  .top {
    display: flex;
    flex-direction: column;
    gap: var(--space-7);
    padding-bottom: var(--space-6);
  }
  .row-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-4);
    margin-bottom: var(--space-3);
  }
  h2 {
    margin: 0;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .see-all {
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-bold);
  }
  .see-all:hover {
    color: var(--color-text);
    text-decoration: underline;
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
  .link-button:hover {
    color: var(--color-text);
  }
</style>
