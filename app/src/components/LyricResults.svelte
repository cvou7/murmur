<script lang="ts">
  // The Lyrics pill on the Search screen: songs whose words hold
  // what was typed, with the line it was found on. Forgiving about case,
  // punctuation and small typos (the backend decides). Covers the library
  // and every song whose lyrics Murmur has fetched. A timed line plays from
  // where it's sung. The Library pill shows the library's own matches too
  // (`libraryOnly`), so they're at hand offline.
  import Said from "./Said.svelte";
  import { untrack } from "svelte";
  import Loading from "./Loading.svelte";
  import Cover from "./Cover.svelte";
  import Icon from "./Icon.svelte";
  import ArtistLine from "./ArtistLine.svelte";
  import RowMenu, { type MenuEntry } from "./RowMenu.svelte";
  import { ApiError, coverUrl, get } from "../lib/api";
  import { usePlayer, formatTime } from "../lib/player.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { useArtists } from "../lib/artists.svelte";
  import { useRatings } from "../lib/ratings.svelte";
  import { usePrivacy } from "../lib/privacy.svelte";
  import { useBattles } from "../lib/battle.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import { useLater } from "../lib/later.svelte";
  import { songMenu, trackSong, type MenuSong } from "../lib/songmenu";
  import type { LyricHit, LyricsStore } from "../lib/lyrics.svelte";
  import type { ArtistKey, ItemSpec, PlaylistRef, SearchResult, Track } from "../lib/types";
  import type { PagedList } from "../lib/paged.svelte";

  let {
    query,
    lyrics,
    online = null,
    onArtist,
    onCount,
    limit = null,
    libraryOnly = false,
    onMine,
    onOpenPlaylist,
  }: {
    query: string;
    lyrics: LyricsStore;
    /** YouTube Music's song search for the same words: its first
     * results are checked for the line, so songs Murmur hasn't fetched yet
     * are found too. Null when search is off. */
    online?: PagedList<SearchResult> | null;
    onArtist?: (a: ArtistKey, name: string | null) => void;
    /** How many songs were found, for the pill. */
    onCount?: (n: number | null) => void;
    /** Show only this many, and nothing at all when there are none (the Top pill). */
    limit?: number | null;
    /** Only songs in the library, under a heading; nothing when there are none. */
    libraryOnly?: boolean;
    /** How many of them are library songs. */
    onMine?: (n: number) => void;
    /** Opens a playlist from a result's "In playlists" menu, at that song. */
    onOpenPlaylist?: (p: PlaylistRef, at?: number) => void;
  } = $props();

  const player = usePlayer();
  const library = useLibrary();
  const artists = useArtists();
  const ratings = useRatings();
  const privacy = usePrivacy();
  const battles = useBattles();
  const playlists = usePlaylists();
  const later = useLater();

  type Slot = { state: "loading" } | { state: "done"; results: LyricHit[] } | { state: "error"; message: string };
  let slot = $state<Slot>({ state: "loading" });
  let seq = 0;

  // Asked again when the query changes, or a lookup found new lyrics.
  // Results already shown stay while the new ones come.
  $effect(() => {
    const q = query;
    void lyrics.version;
    const id = ++seq;
    if (untrack(() => slot.state) !== "done") slot = { state: "loading" };
    lyrics.search(q).then(
      (r) => {
        if (id !== seq) return;
        slot = { state: "done", results: r.results };
        onCount?.(r.results.length);
        onMine?.(r.results.filter((h) => h.track_id != null).length);
      },
      (e) => {
        if (id !== seq) return;
        slot = { state: "error", message: e instanceof ApiError ? e.message : String(e) };
        onCount?.(null);
      },
    );
  });

  // Online: once YouTube Music's search for the words is in,
  // its first songs are checked; only those whose lyrics hold the line come
  // back. Asked once per query.
  type OnlineSlot = { state: "idle" } | { state: "checking" } | { state: "done"; results: LyricHit[] } | { state: "error"; message: string };
  let onlineSlot = $state<OnlineSlot>({ state: "idle" });
  let checkedFor = "";
  $effect(() => {
    const q = query;
    const list = online;
    if (!list || list.state !== "done" || checkedFor === q) return;
    checkedFor = q;
    const songs = list.items
      .slice(0, 10)
      .map((r) => ({ url: r.url, title: r.title, artist: r.artist, duration: r.duration, cover_url: r.cover_url }));
    if (!songs.length) {
      onlineSlot = { state: "done", results: [] };
      return;
    }
    onlineSlot = { state: "checking" };
    lyrics.searchOnline(q, songs).then(
      (r) => {
        if (q === query) onlineSlot = { state: "done", results: r.results };
      },
      (e) => {
        if (q === query) onlineSlot = { state: "error", message: e instanceof ApiError ? e.message : String(e) };
      },
    );
  });
  const known = $derived(
    new Set(slot.state === "done" ? slot.results.map((h) => (h.track_id != null ? `t${h.track_id}` : `u${h.url}`)) : []),
  );
  /** Online finds that the local search doesn't show already. */
  const onlineHits = $derived(
    onlineSlot.state === "done"
      ? onlineSlot.results.filter((h) => !known.has(h.track_id != null ? `t${h.track_id}` : `u${h.url}`) && !known.has(`u${h.url}`))
      : [],
  );

  const spec = (h: LyricHit): ItemSpec | null =>
    h.track_id != null
      ? { track_id: h.track_id }
      : h.url
        ? { url: h.url, title: h.title, artist: h.artist, duration: h.duration, cover_url: h.cover_url }
        : null;

  /** From where the line is sung, when its time is known. */
  function play(h: LyricHit) {
    const s = spec(h);
    if (!s) return;
    if (h.time != null) player?.playItemAt(s, h.time);
    else player?.playItems([s]);
  }

  const mine = $derived(slot.state === "done" ? slot.results.filter((h) => h.track_id != null) : []);

  const art = (h: LyricHit) => (h.track_id != null ? coverUrl(h.track_id) : h.cover_url);

  let menu = $state<{ x: number; y: number; items: MenuEntry[] } | null>(null);
  async function openMenu(e: MouseEvent, h: LyricHit) {
    e.preventDefault();
    const { clientX: x, clientY: y } = e;
    let song: MenuSong;
    if (h.track_id != null) {
      const t = await get<Track>(`/api/tracks/${h.track_id}`).catch(() => null);
      if (!t) return;
      song = trackSong(t, library);
    } else {
      song = {
        title: h.title,
        artist: h.artist,
        duration: h.duration,
        spec: spec(h),
        trackId: null,
        song: null,
        url: h.url,
        cover: h.cover_url,
        hasFile: false,
        canDownload: false,
        save: null,
      };
    }
    const inPlaylists = onOpenPlaylist && playlists ? await playlists.inMenu(h.track_id, onOpenPlaylist) : null;
    const items = songMenu([song], { player, library, ratings, privacy, battles, playlists, later, play: () => play(h), inPlaylists });
    menu = { x, y, items };
  }
</script>

{#snippet hitRow(h: LyricHit)}
  {@const current = player?.isCurrentSong(h.track_id != null ? { id: h.track_id, source_url: h.url ?? "" } : { source_url: h.url ?? "" }) ?? false}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <li class="row" class:current aria-current={current ? "true" : undefined} ondblclick={() => play(h)} oncontextmenu={(e) => openMenu(e, h)}>
    {#if player}
      <button class="cover-play" title={h.time != null ? `Play from ${formatTime(h.time)}` : "Play"} aria-label={`Play ${h.title}`} onclick={() => play(h)}>
        <Cover src={art(h)} size="xs" />
        <span class="overlay"><Icon name="play" size="sm" filled /></span>
      </button>
    {:else}
      <Cover src={art(h)} size="xs" />
    {/if}
    <span class="names">
      <span class="title">{h.title}</span>
      <span class="dim"><ArtistLine artist={h.artist} credits={h.track_id != null && artists ? artists.creditsOf({ id: h.track_id, artist: h.artist }) : []} {onArtist} /></span>
    </span>
    <span class="found">
      {#if h.time != null && player}
        <button class="at tabular" title={`Play from ${formatTime(h.time)}`} aria-label={`Play ${h.title} from ${formatTime(h.time)}`} onclick={() => play(h)} ondblclick={(e) => e.stopPropagation()}>{formatTime(h.time)}</button>
      {:else}
        <span class="at"></span>
      {/if}
      <span class="line" title={h.next_line ? `${h.line}\n${h.next_line}` : h.line}>“{h.line}{#if h.next_line} / {h.next_line}{/if}”</span>
    </span>
    <span class="dim tabular right">{h.duration != null ? formatTime(h.duration) : ""}</span>
    <button class="icon-button" title="More" aria-label={`More for ${h.title}`} onclick={(e) => openMenu(e, h)}>
      <Icon name="more" size="sm" />
    </button>
  </li>
{/snippet}

{#if libraryOnly}
  {#if mine.length}
    <section class="mine">
      <h2>In the lyrics</h2>
      <ul class="list" aria-label="Library lyrics results">
        {#each mine as h, i (`${h.track_id}-${i}`)}
          {@render hitRow(h)}
        {/each}
      </ul>
    </section>
  {/if}
{:else if limit != null}
  {#if slot.state === "done" && slot.results.length}
    <ul class="list" aria-label="Lyrics results">
      {#each slot.results.slice(0, limit) as h, i (`${h.track_id ?? h.url}-${i}`)}
        {@render hitRow(h)}
      {/each}
    </ul>
  {/if}
{:else if slot.state === "loading"}
  <Loading label="Searching lyrics" />
{:else if slot.state === "error"}
  <p class="error" role="alert"><Said text={slot.message} /></p>
{:else if slot.results.length === 0}
  <p class="quiet">
    Nothing in your library or the lyrics Murmur has looked up has “{query}”.
  </p>
{:else}
  <ul class="list" aria-label="Lyrics results">
    {#each slot.results as h, i (`${h.track_id ?? h.url}-${i}`)}
      {@render hitRow(h)}
    {/each}
  </ul>
{/if}

{#if online && limit == null}
  <section class="online">
    <h2>From YouTube Music</h2>
    {#if online.state === "loading" || onlineSlot.state === "checking" || (online.state === "done" && onlineSlot.state === "idle")}
      <Loading label="Checking YouTube Music songs for these words" />
    {:else if online.state === "error"}
      <p class="quiet small"><Said text={online.error ?? "YouTube Music couldn't be searched for these words."} /></p>
    {:else if onlineSlot.state === "error"}
      <p class="error small">The songs' lyrics couldn't be checked: <Said text={onlineSlot.message} /></p>
    {:else if onlineHits.length === 0}
      <p class="quiet small">No other songs found whose lyrics have these words. Only songs whose lyrics really hold the line are listed.</p>
    {:else}
      <ul class="list" aria-label="Lyrics results from YouTube Music">
        {#each onlineHits as h, i (`${h.url}-${i}`)}
          {@render hitRow(h)}
        {/each}
      </ul>
    {/if}
  </section>
{/if}

{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
{/if}

<style>
  .online,
  .mine {
    margin-top: var(--space-6);
  }
  .online h2,
  .mine h2 {
    margin: 0 0 var(--space-3);
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .small {
    font-size: var(--font-size-sm);
  }
  .quiet {
    color: var(--color-text-tertiary);
  }
  .error {
    color: var(--color-danger);
    user-select: text;
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    list-style: none;
    margin: 0;
    padding: 0 0 var(--space-6);
  }
  .row {
    display: grid;
    grid-template-columns: var(--art-xs) minmax(0, 2fr) minmax(0, 3fr) var(--space-8) var(--control-size);
    align-items: center;
    gap: var(--space-4);
    height: var(--row-height);
    padding: 0 var(--space-4);
    border-radius: var(--radius-md);
  }
  .row:hover {
    background: var(--color-surface-hover);
  }
  .row.current .title {
    color: var(--color-text);
    font-weight: var(--font-weight-bold);
  }
  .names {
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .title,
  .dim,
  .line {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title {
    font-weight: var(--font-weight-medium);
  }
  .dim {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .found {
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: var(--space-3);
  }
  /* The time's room is kept without one, so the lines stay in a column. */
  .at {
    flex: none;
    min-width: var(--space-8);
    padding: 0;
    border: none;
    background: none;
    text-align: right;
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  button.at:hover {
    color: var(--color-text);
    text-decoration: underline;
  }
  .line {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
    font-style: italic;
  }
  .right {
    text-align: right;
  }
  .cover-play {
    position: relative;
    padding: 0;
    border: none;
    background: none;
    display: grid;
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
  .row:hover .overlay {
    opacity: 1;
  }
  .icon-button {
    width: var(--control-size);
    height: var(--control-size);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-secondary);
  }
  .icon-button:hover {
    background: var(--color-surface-active);
    color: var(--color-text);
  }
</style>
