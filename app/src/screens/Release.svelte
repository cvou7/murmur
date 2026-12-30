<script lang="ts">
  import { menuAt } from "../lib/menuat";
  import { useMenus } from "../lib/entitymenu.svelte";
  import Said from "../components/Said.svelte";
  import { keep, kept } from "../lib/keep";
  import { hasFile } from "../lib/track";
  import Skeleton from "../components/Skeleton.svelte";
  // An album, EP or single: big cover, title, the artist, then the track
  // list in album order with numbers and no per-row art. Play,
  // Shuffle and "Add all to library", which asks the download question once.
  import { openPage, siteOf } from "../lib/open";
  import { ApiError, get } from "../lib/api";
  import { getRelease } from "../lib/albumsongs";
  import { usePlayer } from "../lib/player.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import { useLater } from "../lib/later.svelte";
  import { inLibraryLine, KIND_LABEL, localAlbum, rowSpec, totalLength, withWholeRelease } from "../lib/pages";
  import { nameKey, useArtists } from "../lib/artists.svelte";
  import type { ArtistKey, ItemSpec, PlaylistRef, Release, SearchResult } from "../lib/types";
  import type { View } from "../lib/view.svelte";
  import TrackList from "../components/TrackList.svelte";
  import { scoreText, useRatings, type Score } from "../lib/ratings.svelte";
  import Cover from "../components/Cover.svelte";
  import Icon from "../components/Icon.svelte";
  import RowMenu, { type MenuEntry } from "../components/RowMenu.svelte";
  import { useBattles } from "../lib/battle.svelte";
  import { useMetadata } from "../lib/metadata.svelte";

  let { view }: { view: View } = $props();
  const player = usePlayer();
  const library = useLibrary();
  const playlists = usePlaylists();
  // Null when the listen-later module is off: no bookmark then.
  const later = useLater();
  let menu = $state<{ x: number; y: number; items: MenuEntry[] } | null>(null);
  // Null when the battle module is off: no Battle button then.
  const battles = useBattles();
  // Null when the metadata module is off: no "Look up metadata…" then.
  const metadata = useMetadata();

  type Slot = { state: "loading" } | { state: "done"; data: Release } | { state: "error"; message: string };
  let slot = $state<Slot>({ state: "loading" });
  let adding = $state(false);
  /** The page whose other songs are still on the way. */
  let rest = $state<string | null>(null);

  const page = $derived(view.page);
  const q = $derived(page ? `site=${page.site}&id=${encodeURIComponent(page.id)}` : "");

  // Null when the artists module is off: no library albums then.
  const artists = useArtists();

  function show(key: string, data: Release) {
    slot = { state: "done", data };
    keep(`release:${key}`, data);
  }

  async function load(key: string, quiet: boolean) {
    if (!quiet) {
      const had = kept<Release>(`release:${key}`);
      slot = had ? { state: "done", data: had } : { state: "loading" };
      // Left before the songs replaced their videos: finish that this time.
      quiet = had != null && !had.videos_pending;
    }
    try {
      const local = page?.site === "local" && artists;
      const data = local ? await localAlbum(artists, page!.id) : await getRelease(get, key, !quiet);
      if (key !== q) return;
      // A library album shows your songs at once, then the whole release
      // from its site when that arrives (kept a while, so it's instant next time).
      if (local && !quiet && data.partial) void whoIs(key, data);
      if (local && data.whole?.length) {
        if (!quiet || slot.state !== "done") {
          show(key, data);
          rest = key;
        }
        const whole = await withWholeRelease(data, quiet, !quiet);
        if (key !== q) return;
        rest = null;
        show(key, whole);
        if (!quiet && whole.videos_pending) await finish(key, () => withWholeRelease(data));
        return;
      }
      show(key, data);
      if (!quiet && data.videos_pending) await finish(key, () => getRelease(get, key));
    } catch (e) {
      if (key === q && !quiet) slot = { state: "error", message: e instanceof ApiError ? e.message : String(e) };
    }
  }

  /** Asks who the artist is behind the page that's already up, and reads it
   * again only if they've gone by other names. */
  async function whoIs(key: string, shown: Release) {
    const artist = page!.id.split("\u001f")[0];
    const who = await artists?.identity("local", artist).catch(() => null);
    if (key !== q || !who?.local_names.some((n) => nameKey(n) !== nameKey(artist))) return;
    const again = await localAlbum(artists!, page!.id);
    if (key === q && again.tracks.length !== shown.tracks.length) await load(key, true);
  }

  /** The page is up; now with songs in place of their music videos. If that
   * can't be read, the page stays as it is. */
  async function finish(key: string, read: () => Promise<Release>) {
    const data = await read().catch(() => null);
    if (data && key === q) show(key, data);
  }

  $effect(() => {
    if (q) load(q, false);
  });

  let seenVersion = library.version;
  $effect(() => {
    const v = library.version;
    if (v === seenVersion) return;
    seenVersion = v;
    if (slot.state === "done") load(q, true);
  });

  const r = $derived(slot.state === "done" ? slot.data : null);
  const title = $derived(r?.title ?? page?.name ?? "");
  // Until the answer is in, the header shows what the clicked card did.
  const cover = $derived(r ? r.cover_url : (page?.cover_url ?? null));
  const kind = $derived(r ? r.kind : (page?.kind ?? null));
  const tracks = $derived(r?.tracks ?? []);
  const missing = $derived(tracks.filter((t) => !t.library));
  const length = $derived(totalLength(tracks));

  // The album's score from the user's ratings: the
  // length-weighted average of the rated songs, partial until all are rated.
  // Null when the ratings module is off or nothing here is rated.
  const ratings = useRatings();
  let score = $state<Score | null>(null);
  $effect(() => {
    if (!ratings) return;
    void ratings.version;
    const songs = tracks.map((t) => ({ track_id: t.library?.track_id ?? null, duration: t.duration }));
    let stale = false;
    ratings.releaseScore(songs).then((s) => {
      if (!stale) score = s;
    });
    return () => (stale = true);
  });
  const scoreLine = $derived(scoreText(score));
  const libraryLine = $derived(r ? inLibraryLine(tracks, tracks.length) : null);

  const saved = $derived(later && r ? later.page("release", r) : null);

  function toggleSaved() {
    if (!later || !r) return;
    if (saved) void later.remove(saved.id);
    else
      void later.savePage({
        kind: "release",
        site: r.site,
        id: r.id,
        title: r.title,
        artist: r.artist,
        cover_url: r.cover_url,
        release_kind: r.kind,
        year: r.year,
        artist_page: r.artist_page,
      });
  }

  // A library album is played and saved as library songs.
  const fromLibrary = $derived(page?.site === "local");
  const spec = (t: SearchResult): ItemSpec => rowSpec(t, r && !fromLibrary ? { site: r.site, id: r.id } : undefined);

  function playAll(shuffle: boolean) {
    const list = tracks.filter((t) => !library.isGone({ source_gone: t.gone }));
    if (!player || !list.length) return;
    player.setShuffle(shuffle);
    player.playItems(list.map(spec), shuffle ? Math.floor(Math.random() * list.length) : 0);
  }

  async function addAll() {
    if (!missing.length || adding) return;
    adding = true;
    const list = missing;
    const added = await library.addMany(list);
    list.forEach((t, i) => {
      const a = added[i];
      if (a) t.library = { track_id: a.id, downloaded: hasFile(a) };
    });
    adding = false;
  }

  /** Every song on the release into a playlist; songs new to the library
   * are added there first, with the download question asked once. */
  async function addAllTo(p: PlaylistRef) {
    if (!playlists || adding) return;
    adding = true;
    const list = tracks;
    const added = await playlists.addSongs(p, list);
    list.forEach((t, i) => {
      const a = added[i];
      if (a) t.library = { track_id: a.id, downloaded: hasFile(a) };
    });
    adding = false;
    return added.flatMap((a) => (a ? [a.id] : []));
  }

  function playlistMenu(e: MouseEvent) {
    if (!playlists) return;
    const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: box.left, y: box.bottom, items: playlists.addMenu(addAllTo, tracks.map((t) => t.library?.track_id)).items ?? [] };
  }

  /** A library album's own songs, for Look up metadata. */
  const ownIds = $derived(
    fromLibrary ? tracks.map((t) => t.library?.track_id).filter((id): id is number => id != null) : [],
  );

  /** A right-click on the header: the album's menu, for one that isn't the
   *  library's own; that one has its "More". */
  function headMenu(e: MouseEvent) {
    if (metadata && ownIds.length) return moreMenu(e);
    if (r) menus?.album(e, null, { site: r.site, id: r.id, title: r.title, artist: r.artist, cover_url: r.cover_url, release_kind: r.kind, year: r.year, artist_page: r.artist_page });
  }

  function moreMenu(e: MouseEvent) {
    if (!metadata || !ownIds.length) return;
    const ids = ownIds;
    menu = { ...menuAt(e), items: [{ label: "Look up metadata…", run: () => metadata.open(ids, true) }] };
  }

  /** A song's title opens the album it's on; never the page that's already open. */
  function openRel(k: ArtistKey, n: string | null) {
    if (r && k.site === r.site && k.id === r.id) return;
    view.openRelease({ site: k.site, id: k.id, name: n });
  }

  function openArtist(k: ArtistKey, n: string | null) {
    view.openArtist({ site: k.site, id: k.id, name: n });
  }

  // Null outside the shell; the right-click then does nothing.
  const menus = useMenus();
</script>

<div class="screen" data-scroll>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <header class="head" oncontextmenu={headMenu}>
    {#if cover}
      <img class="backdrop" src={cover} alt="" draggable="false" />
    {/if}
    <div class="fade cover-shade"></div>
    <div class="cover"><Cover src={cover} size="fill" /></div>
    <div class="info on-art">
      <span class="kind"
        >{fromLibrary
          ? kind
            ? `${KIND_LABEL[kind]} in your library`
            : "In your library"
          : kind
            ? KIND_LABEL[kind]
            : page?.site === "soundcloud"
              ? "SoundCloud"
              : ""}</span
      >
      <h1 title={title}>{title}</h1>
      {#if !r && page?.year}<p class="meta tabular"><span>{page.year}</span></p>{/if}
      {#if r}
        <p class="meta tabular">
          {#if r.artist}
            {#if r.artist_page}
              {@const k = r.artist_page}
              <button class="artist" onclick={() => openArtist(k, r.artist)}>{r.artist}</button>
            {:else}
              <span class="artist plain">{r.artist}</span>
            {/if}
          {/if}
          {#if r.year}<span>· {r.year}</span>{/if}
          <!-- A library album's full count shows once its site's track list is in. -->
          <span
            >· {r.track_count}
            {fromLibrary && !r.link ? "in your library" : r.track_count === 1 ? "song" : "songs"}</span
          >
          {#if length}<span>· {length}</span>{/if}
          {#if scoreLine}
            <span
              class="score"
              title="Your score: the average of your ratings here, longer songs counting for more. Songs set not to count are left out."
              >· Your score {scoreLine}</span
            >
          {/if}
        </p>
      {/if}
    </div>
  </header>

  <div class="body">
    {#if slot.state === "loading"}
      <Skeleton label={`Loading ${title || "the release"}`} />
    {:else if slot.state === "error"}
      <p class="error" role="alert"><Said text={slot.message} /></p>
    {:else if r}
      <div class="actions">
        {#if player && tracks.length}
          <button class="play" title="Play" aria-label={`Play ${title}`} onclick={() => playAll(false)}>
            <Icon name="play" filled />
          </button>
          <button class="round" title="Shuffle" aria-label={`Shuffle ${title}`} onclick={() => playAll(true)}>
            <Icon name="shuffle" />
          </button>
        {/if}
        {#if missing.length}
          <button class="add" onclick={addAll} disabled={adding}>
            <Icon name="plus" size="sm" />{tracks.length === 1 ? "Add to library" : "Add all to library"}
          </button>
        {:else if tracks.length}
          <span class="in"><Icon name="check" size="sm" />In your library</span>
        {/if}
        {#if playlists && tracks.length}
          <button class="add" onclick={playlistMenu} disabled={adding} aria-haspopup="menu">
            <Icon name="playlist-add" size="sm" />{tracks.length === 1 ? "Add to playlist" : "Add all to playlist"}
          </button>
        {/if}
        {#if battles && tracks.length > 1}
          <button
            class="add"
            title="Pick between its songs, two at a time"
            onclick={() => battles.askRelease({ site: r.site, id: r.id }, r.title, tracks)}
          >
            <Icon name="battle" size="sm" />Battle
          </button>
        {/if}
        {#if libraryLine && missing.length && !fromLibrary}<span class="count tabular">{libraryLine}</span>{/if}
        {#if later && !fromLibrary}
          <button
            class="round"
            class:saved
            title={saved ? "Saved for later" : "Save for later"}
            aria-label={saved ? `Remove ${title} from listen later` : `Save ${title} for later`}
            aria-pressed={saved != null}
            onclick={toggleSaved}
          >
            <Icon name="later" size="sm" filled={saved != null} />
          </button>
        {/if}
        {#if metadata && ownIds.length}
          <button class="round" title="More" aria-label={`More for ${title}`} aria-haspopup="menu" onclick={moreMenu}>
            <Icon name="more" size="sm" />
          </button>
        {/if}
        {#if siteOf(r.link)}
          {@const site = siteOf(r.link)}
          <button class="round" title={`Open on ${site}`} aria-label={`Open ${title} on ${site}`} onclick={() => openPage(r.link)}>
            <Icon name="external" size="sm" />
          </button>
        {/if}
      </div>
      {#if fromLibrary && libraryLine && missing.length}
        <p class="quiet small tabular">{tracks.length - missing.length} of {tracks.length} in your library. The rest are shown dimmed.</p>
      {/if}
      {#if tracks.length < r.track_count}
        <p class="quiet small">
          {r.track_count - tracks.length} of the {r.track_count} songs couldn't be read from {(r.whole?.[0]?.site ?? r.site) === "soundcloud" ? "SoundCloud" : "YouTube Music"} and aren't shown.
        </p>
      {/if}
      <TrackList {tracks} numbered dimMissing={fromLibrary} showSite={fromLibrary} label={`${title} songs`} onArtist={openArtist} onRelease={openRel} release={r && !fromLibrary ? { site: r.site, id: r.id } : undefined} onPlaylist={(p, at) => view.openPlaylist(p, at)} />
      {#if rest === q}
        <Skeleton count={3} label={`Loading the rest of ${title}`} />
      {/if}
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
    gap: var(--space-3) var(--space-5);
    margin: var(--space-5) 0;
  }
  .play {
    flex: none;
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
  .round.saved {
    color: var(--color-text);
  }
  .round:hover {
    color: var(--color-text);
    background: var(--color-surface-hover);
  }
  .add {
    white-space: nowrap;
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
  .in,
  .count {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .quiet {
    color: var(--color-text-tertiary);
  }
  .small {
    font-size: var(--font-size-sm);
  }
  .error {
    color: var(--color-danger);
    user-select: text;
  }
</style>
