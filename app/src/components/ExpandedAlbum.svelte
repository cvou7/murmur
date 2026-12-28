<script lang="ts">
  // One album in the expanded library: its picture and facts, and every song
  // on it, the ones you don't have shown quietly with their add button. The
  // whole release is read from its site only once the block comes near view.
  import { useMenus } from "../lib/entitymenu.svelte";
  import { SHOW_OF_COUNTS } from "../lib/albumcounts.svelte";
  import { useArtists } from "../lib/artists.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { usePlayer } from "../lib/player.svelte";
  import { albumPageId, type LibraryAlbum } from "../lib/librarylists";
  import { localAlbum, rowSpec, trackRow, withWholeRelease } from "../lib/pages";
  import { hasFile } from "../lib/track";
  import { usePlaylists } from "../lib/playlists.svelte";
  import type { ArtistKey, Release, SearchResult } from "../lib/types";
  import type { View } from "../lib/view.svelte";
  import Cover from "./Cover.svelte";
  import Icon from "./Icon.svelte";
  import Skeleton from "./Skeleton.svelte";
  import TrackList from "./TrackList.svelte";

  let {
    view,
    album,
  }: {
    view: View;
    album: LibraryAlbum;
  } = $props();

  const library = useLibrary();
  const artists = useArtists();
  const playlists = usePlaylists();
  // Null when the playback module is off: no play button then.
  const player = usePlayer();
  let adding = $state(false);

  let release = $state<Release | null>(null);
  let rows = $state<SearchResult[] | null>(null);
  let failed = $state(false);
  let near = $state(false);
  let asked = 0;
  let read: number | null = null;

  /** Marks the block as near once it is, or at once where that can't be told. */
  function watch(node: HTMLElement) {
    if (typeof IntersectionObserver === "undefined") {
      near = true;
      return;
    }
    const seen = new IntersectionObserver((e) => {
      if (e.some((x) => x.isIntersecting)) near = true;
    }, { rootMargin: "400px" });
    seen.observe(node);
    return { destroy: () => seen.disconnect() };
  }

  async function load(again: boolean) {
    const n = ++asked;
    if (!artists) return;
    try {
      const local = await localAlbum(artists, albumPageId(album));
      if (n !== asked) return;
      // Your songs first; the rest of the release when its site answers.
      if (!release) release = local;
      const whole = await withWholeRelease(local, again);
      if (n !== asked) return;
      release = whole;
      rows = whole.tracks;
      failed = false;
    } catch {
      if (n === asked) failed = true;
    }
  }

  // Read when first near, and again when the library's songs change.
  $effect(() => {
    const v = library.version;
    if (!near || read === v) return;
    const again = read !== null;
    read = v;
    void load(again);
  });

  const title = $derived(album.title);
  const tracks = $derived(rows ?? release?.tracks ?? []);
  const have = $derived(tracks.filter((t) => t.library).length);
  // "All" is only said once a site's full track list is in.
  const full = $derived(release != null && !!release.link);
  const facts = $derived(
    [album.loose ? "Single" : album.artist, release?.year, full ? `${tracks.length} ${tracks.length === 1 ? "song" : "songs"}` : `${tracks.length} in your library`].filter(Boolean).join(" · "),
  );

  const missing = $derived(tracks.filter((t) => !t.library));
  const playable = $derived(tracks.filter((t) => !t.unavailable && !library.isGone({ source_gone: t.gone })));

  // Play and "Add all" do what they do on the album's own page.
  function playAll() {
    if (!player || !playable.length) return;
    player.setShuffle(false);
    player.playItems(
      playable.map((t) => rowSpec(t)),
      0,
    );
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

  function openPage() {
    view.openRelease({ site: "local", id: albumPageId(album), name: album.title });
  }

  const openArtist = (k: ArtistKey, n: string | null) => view.openArtist({ site: k.site, id: k.id, name: n });

  // Null outside the shell; the right-click then does nothing.
  const menus = useMenus();
</script>

<article aria-label={title} use:watch>
  <div class="side">
    <button class="art" title="Open" aria-label={`Open ${title}`} onclick={openPage} oncontextmenu={(e) => menus?.album(e, openPage)}>
      <Cover src={release?.cover_url ?? null} trackId={release?.cover_url ? undefined : album.tracks[0]} size="fill" />
    </button>
    <span class="title">{title}</span>
    <span class="sub tabular">{facts}</span>
    {#if SHOW_OF_COUNTS && full}
      <span class="have tabular">
        {have === tracks.length ? "All in your library" : `${have} of ${tracks.length} in your library. The rest are shown dimmed.`}
      </span>
    {/if}
    {#if (player && playable.length) || missing.length}
      <div class="actions">
        {#if player && playable.length}
          <button class="play" title="Play" aria-label={`Play ${title}`} onclick={playAll}>
            <Icon name="play" filled />
          </button>
        {/if}
        {#if missing.length}
          <button class="add" onclick={addAll} disabled={adding}>
            <Icon name="plus" size="sm" />{tracks.length === 1 ? "Add to library" : "Add all to library"}
          </button>
        {/if}
      </div>
    {/if}
  </div>
  <div class="songs">
    {#if failed}
      <p class="sub" role="alert">Couldn't read these songs.</p>
    {:else if rows === null && !release}
      <Skeleton count={3} label={`Loading ${title}`} />
    {:else}
      <TrackList
        {tracks}
        numbered
        dimMissing
        showSite={false}
        label={`${title} songs`}
        onArtist={openArtist}
        onPlaylist={playlists ? (p, at) => view.openPlaylist(p, at) : undefined}
      />
    {/if}
  </div>
</article>

<style>
  article {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    gap: var(--space-5);
  }
  .side {
    flex: none;
    width: var(--library-cover);
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
  .art {
    display: flex;
    flex-direction: column;
    width: 100%;
    aspect-ratio: 1;
    padding: 0;
    border: none;
    border-radius: var(--radius-art);
    background: none;
    overflow: hidden;
  }
  /* A name with no spaces breaks rather than run into the songs. */
  .side {
    overflow-wrap: anywhere;
  }
  .title {
    font-weight: var(--font-weight-bold);
  }
  .sub {
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  .have {
    font-size: var(--font-size-sm);
  }
  .actions {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin-top: var(--space-3);
  }
  .play {
    flex: none;
    width: var(--button-height);
    height: var(--button-height);
    display: grid;
    place-items: center;
    padding: 0;
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .play:hover {
    background: var(--color-primary-bg-hover);
  }
  .add {
    height: var(--button-height);
    display: inline-flex;
    align-items: center;
    gap: var(--space-3);
    padding: 0 var(--space-4);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-bold);
    white-space: nowrap;
  }
  .add:hover:not(:disabled) {
    background: var(--color-surface-hover);
  }
  /* The list goes under the picture where there isn't room beside it. */
  .songs {
    flex: 1 1 calc(var(--library-cover) * 2);
    min-width: 0;
  }
</style>
