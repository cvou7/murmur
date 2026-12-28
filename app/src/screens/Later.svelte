<script lang="ts">
  import Skeleton from "../components/Skeleton.svelte";
  // Listen later: one pick at a time from what was saved, the
  // oldest first, then the rest of the list. "Done" takes a thing off the
  // list, "Not now" sends the pick to the back of the line. Nothing here
  // downloads a song or adds it to the library unless asked from its menu.
  // Rows in the list can be picked with Ctrl and Shift.
  import { ApiError, get, songArt } from "../lib/api";
  import { openItem, openPage } from "../lib/open";
  import { Selection, onRowItself, selectionKeys, selectionTitle } from "../lib/selection.svelte";
  import { resultSong, songMenu } from "../lib/songmenu";
  import { usePlayer } from "../lib/player.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { useRatings } from "../lib/ratings.svelte";
  import { usePrivacy } from "../lib/privacy.svelte";
  import { useBattles } from "../lib/battle.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import { artistPicture, asResult, KIND_NAME, savedAgo, type Later } from "../lib/later.svelte";
  import { KIND_LABEL, songSpec } from "../lib/pages";
  import type { Artist, LaterItem, LaterKind, Release } from "../lib/types";
  import type { View } from "../lib/view.svelte";
  import Cover from "../components/Cover.svelte";
  import Icon from "../components/Icon.svelte";
  import RowMenu, { divider, type MenuEntry, type MenuItem } from "../components/RowMenu.svelte";
  import TrackList from "../components/TrackList.svelte";
  import { endSongDrag, startSongDrag } from "../lib/drag.svelte";
  import SiteIcon from "../components/SiteIcon.svelte";

  let { view, later, searchOn = false }: { view: View; later: Later; searchOn?: boolean } = $props();

  // Null when the playback module is off: no play actions then.
  const player = usePlayer();
  const library = useLibrary();
  // Null when the ratings module is off: no rating column or menu items then.
  const ratings = useRatings();
  // Null when neither Last.fm nor ListenBrainz is on: no \"Don't scrobble\" then.
  const privacy = usePrivacy();
  // Null when the battle module is off: no "Battle" in the song menu.
  const battles = useBattles();
  // Null when the playlists module is off: no playlist items then.
  const playlists = usePlaylists();

  type Filter = "all" | LaterKind;
  const FILTERS: readonly { id: Filter; label: string }[] = [
    { id: "all", label: "All" },
    { id: "song", label: "Songs" },
    { id: "artist", label: "Artists" },
    { id: "release", label: "Albums" },
  ];
  let filter = $state<Filter>("all");
  let menu = $state<{ x: number; y: number; items: MenuEntry[]; title?: string | null } | null>(null);
  let starting = $state(false);


  const pick = $derived(later.pick);
  const kinds = $derived(new Set(later.items.map((i) => i.kind)));
  // Pills only help when there's more than one kind to tell apart.
  const showPills = $derived(kinds.size > 1);
  $effect(() => {
    if (filter !== "all" && !kinds.has(filter)) filter = "all";
  });
  const rest = $derived(later.items.filter((i) => i.id !== pick?.id && (filter === "all" || i.kind === filter)));

  function art(i: LaterItem): string | null {
    return i.kind === "song" ? songArt(i) : i.cover_url;
  }

  function subtitle(i: LaterItem): string {
    if (i.kind === "artist") return "";
    if (i.kind === "release") {
      const what = i.release_kind ? KIND_LABEL[i.release_kind] : "Album";
      return [what, i.artist, i.year].filter(Boolean).join(" · ");
    }
    return i.artist ?? "";
  }

  /** The artist's or album's page in Murmur, or its page on the site without search. */
  function open(i: LaterItem) {
    if (i.kind === "song") return;
    const k = i.kind === "artist" ? i.artist_page : i.release_page;
    if (searchOn && k) {
      if (i.kind === "artist") view.openArtist({ ...k, name: i.title });
      else view.openRelease({ ...k, name: i.title });
    } else {
      void openPage(i.url).catch((e) => library.say(e));
    }
  }

  /** Plays a song, or a whole album from the search module. */
  async function play(i: LaterItem) {
    if (!player) return;
    if (i.kind === "song") return player.playItems([songSpec(asResult(i))]);
    if (i.kind !== "release" || !searchOn || !i.release_page) return;
    const wanted = player.picking();
    starting = true;
    try {
      const k = i.release_page;
      const r = await get<Release>(`/api/search/release?site=${k.site}&id=${encodeURIComponent(k.id)}`);
      if (!wanted()) return;
      if (r.tracks.length) player.playItems(r.tracks.map((t) => songSpec(t, k)));
      else library.notice = "No songs could be read from this album";
    } catch (e) {
      library.say(e);
    } finally {
      starting = false;
    }
  }

  const canPlay = (i: LaterItem) => player != null && (i.kind === "song" || (i.kind === "release" && searchOn));

  /** A name opens what it names: an artist or album page, a song's album,
   * or, for a song with no album known, plays it. */
  function titleClick(i: LaterItem) {
    if (i.kind !== "song") return open(i);
    if (searchOn && i.release_page) return view.openRelease({ ...i.release_page, name: i.album });
    if (player) return void play(i);
    void openPage(i.url).catch((e) => library.say(e));
  }

  /** The artist named under a song or album. */
  function artistClick(i: LaterItem) {
    const k = i.artist_page;
    if (searchOn && k) view.openArtist({ ...k, name: i.artist });
  }

  function activate(i: LaterItem) {
    if (i.kind === "song") void play(i);
    else open(i);
  }

  // An artist pick shows their most popular songs, ready to play.
  type Popular = { state: "loading" } | { state: "done"; key: string; tracks: Artist["popular"] } | { state: "error"; message: string };
  let popular = $state<Popular | null>(null);
  const artistKey = $derived(pick?.kind === "artist" && searchOn && pick.artist_page ? `${pick.artist_page.site}:${pick.artist_page.id}` : null);
  /** The artist whose songs are shown or loading; plain, so the effect doesn't follow it. */
  let shownFor: string | null = null;
  $effect(() => {
    const key = artistKey;
    if (key === shownFor) return;
    shownFor = key;
    if (!key) {
      popular = null;
      return;
    }
    const [site, id] = [key.slice(0, key.indexOf(":")), key.slice(key.indexOf(":") + 1)];
    popular = { state: "loading" };
    get<Artist>(`/api/search/artist?site=${site}&id=${encodeURIComponent(id)}`).then(
      (a) => {
        if (shownFor !== key) return;
        popular = { state: "done", key, tracks: a.popular.slice(0, 3) };
        // Saved before its picture was known (big YouTube Music artists): fill it in.
        const pic = artistPicture(a);
        if (pick && !pick.cover_url && pic) void later.fillArt(pick, pic);
      },
      (e) => {
        if (shownFor === key) popular = { state: "error", message: e instanceof ApiError ? e.message : String(e) };
      },
    );
  });

  const order = $derived(rest.map((i) => i.id));
  const selection = new Selection<number>();
  $effect(() => selection.keep(order));

  /** What a menu or drag on `i` acts on: the selection when `i` is in it. The pick is on its own. */
  function picked(i: LaterItem): LaterItem[] {
    if (i.id === pick?.id) return [i];
    const byId = new Map(rest.map((x) => [x.id, x]));
    return selection
      .target(i.id, order)
      .map((id) => byId.get(id))
      .filter((x) => x != null);
  }

  function rowDragStart(e: DragEvent, i: LaterItem) {
    const songs = picked(i).filter((x) => x.kind === "song");
    if (!songs.length) return e.preventDefault();
    startSongDrag(e, {
      kind: "songs",
      songs: songs.map(asResult),
      label: songs.length === 1 ? songs[0].title : `${songs.length} songs`,
    });
  }

  function openMenu(e: MouseEvent, i: LaterItem) {
    e.preventDefault();
    const { clientX: x, clientY: y } = e;
    const all = picked(i);
    const one = all.length === 1 ? all[0] : null;
    const end: MenuItem[] = [
      { label: "Done", run: () => void Promise.all(all.map((x) => later.done(x.id))) },
      {
        label: "Remove from listen later",
        run: () => {
          selection.clear();
          void Promise.all(all.map((x) => later.remove(x.id)));
        },
      },
    ];
    let items: MenuEntry[];
    if (all.every((x) => x.kind === "song")) {
      const rs = all.map(asResult);
      items = songMenu(
        rs.map((r) => resultSong(r, library)),
        {
          player,
          library,
          ratings,
          privacy,
          battles,
          playlists,
          // Everything here is saved already.
          later: null,
          play: one ? () => void play(one) : () => player?.playItems(rs.map((r) => songSpec(r))),
          artist: searchOn && one?.artist_page ? () => view.openArtist({ ...one.artist_page!, name: one.artist }) : null,
          album: searchOn && one?.release_page ? () => view.openRelease({ ...one.release_page!, name: one.album }) : null,
          end,
        },
      );
    } else if (one) {
      // An artist or album.
      const site = openItem(one.url, (err) => library.say(err));
      items = [
        ...(canPlay(one) ? [{ label: "Play", run: () => void play(one) }] : []),
        divider,
        ...(searchOn ? [{ label: one.kind === "artist" ? "Go to artist" : "Go to album", run: () => open(one) }] : []),
        divider,
        ...(site ? [site] : []),
        divider,
        ...end,
      ];
    } else {
      // Songs with artists or albums: what they all share.
      items = end;
    }
    menu = { x, y, items, title: selectionTitle(all.length, all.every((x) => x.kind === "song") ? "song" : "item") };
  }
</script>

{#snippet byline(i: LaterItem)}
  {#if i.kind !== "artist"}
    {#if i.kind === "release"}{i.release_kind ? KIND_LABEL[i.release_kind] : "Album"}{#if i.artist}{" · "}{/if}{/if}
    {#if i.artist && searchOn && i.artist_page}
      <button class="link" onclick={() => artistClick(i)}>{i.artist}</button>
    {:else if i.artist}
      {i.artist}
    {/if}
    {#if i.kind === "release" && i.year}<span class="tabular">{" · "}{i.year}</span>{/if}
  {/if}
{/snippet}

<div class="screen">
  <header>
    <h1>Listen later</h1>
    {#if later.items.length}
      <p class="quiet tabular">{later.items.length} waiting</p>
    {/if}
  </header>

  {#if !later.items.length}
    <p class="empty quiet">
      Nothing saved for later. Save songs from their menu, or artists and albums with the bookmark on their page, and they come back here one at a time.
    </p>
  {:else}
    <div class="scroll" data-scroll>
      {#if pick}
        {@const i = pick}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <section class="pick" aria-label="Pick for now" oncontextmenu={(e) => openMenu(e, i)}>
          <div class="pick-art" class:round-art={i.kind === "artist"}>
            <Cover src={art(i)} size="fill" />
          </div>
          <div class="pick-body">
            <p class="eyebrow">
              <SiteIcon site={i.site} size="sm" />{KIND_NAME[i.kind]}
            </p>
            <button class="title link" onclick={() => titleClick(i)} title={i.title}>{i.title}</button>
            {#if i.kind !== "artist"}<p class="sub">{@render byline(i)}</p>{/if}
            <p class="saved">Saved {savedAgo(i.added_at)}</p>
            <div class="actions">
              {#if canPlay(i)}
                <button class="play" title="Play" aria-label={`Play ${i.title}`} disabled={starting} onclick={() => void play(i)}>
                  <Icon name="play" filled />
                </button>
              {/if}
              <button class="action" onclick={() => void later.done(i.id)}><Icon name="check" size="sm" />Done</button>
              <button class="action" onclick={() => void later.notNow(i.id)}>Not now</button>
              <button class="round" title="More" aria-label={`More for ${i.title}`} aria-haspopup="menu" onclick={(e) => openMenu(e, i)}>
                <Icon name="more" size="sm" />
              </button>
            </div>
          </div>
        </section>
        {#if popular}
          <section class="popular" aria-label={`Popular songs by ${i.title}`}>
            {#if popular.state === "loading"}
              <Skeleton count={3} label="Loading their popular songs" />
            {:else if popular.state === "done" && popular.tracks.length}
              <h3>Start with</h3>
              <TrackList
                tracks={popular.tracks}
                label={`Popular songs by ${i.title}`}
                onArtist={(a, n) => view.openArtist({ ...a, name: n })}
                onRelease={(k, t) => view.openRelease({ ...k, name: t })}
                onPlaylist={(p, at) => view.openPlaylist(p, at)}
              />
            {/if}
          </section>
        {/if}
      {/if}

      {#if rest.length || filter !== "all"}
        <section class="rest">
          <div class="rest-head">
            <h3>Also waiting</h3>
            {#if showPills}
              <div class="pills" role="tablist" aria-label="What to show">
                {#each FILTERS.filter((f) => f.id === "all" || kinds.has(f.id)) as f (f.id)}
                  <button role="tab" class="pill" class:active={filter === f.id} aria-selected={filter === f.id} onclick={() => (filter = f.id)}>
                    {f.label}
                  </button>
                {/each}
              </div>
            {/if}
          </div>
          <ul class="list" aria-label="Saved for later">
            {#each rest as i, n (i.id)}
              {@const current = i.kind === "song" && !!player?.isCurrentSong({ source_url: i.url })}
              <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
              <li
                class="row"
                class:current
                class:selected={selection.has(i.id)}
                aria-current={current ? "true" : undefined}
                draggable={playlists && i.kind === "song" ? "true" : undefined}
                ondragstart={(ev) => rowDragStart(ev, i)}
                ondragend={endSongDrag}
                data-row={n}
                onmousedown={(ev) => selection.sweep(ev, n, order)}
                onclick={(ev) => onRowItself(ev) && selection.click(ev, i.id, order)}
                ondblclick={(ev) => onRowItself(ev) && activate(i)}
                oncontextmenu={(e) => openMenu(e, i)}
              >
                {#if canPlay(i)}
                  <button class="art cover-play" class:round-art={i.kind === "artist"} title="Play" aria-label={`Play ${i.title}`} onclick={() => void play(i)}>
                    <Cover src={art(i)} size="xs" />
                    <span class="overlay"><Icon name="play" size="sm" filled /></span>
                  </button>
                {:else}
                  <span class="art" class:round-art={i.kind === "artist"}><Cover src={art(i)} size="xs" /></span>
                {/if}
                <span class="names">
                  <button class="name link" title={i.title} onclick={() => titleClick(i)}>{i.title}</button>
                  {#if i.kind !== "artist"}<span class="sub" title={subtitle(i)}>{@render byline(i)}</span>{/if}
                </span>
                <span class="kind"><SiteIcon site={i.site} size="sm" />{KIND_NAME[i.kind]}</span>
                <span class="ago tabular">{savedAgo(i.added_at)}</span>
                <span class="row-actions">
                  <button class="icon" title="Done" aria-label={`Done with ${i.title}`} onclick={() => void later.done(i.id)}>
                    <Icon name="check" size="sm" />
                  </button>
                  <button class="icon" title="More" aria-label={`More for ${i.title}`} aria-haspopup="menu" onclick={(e) => openMenu(e, i)}>
                    <Icon name="more" size="sm" />
                  </button>
                </span>
              </li>
            {/each}
          </ul>
        </section>
      {/if}
    </div>
  {/if}
</div>

<svelte:window onkeydown={(e) => selectionKeys(e, selection, order)} />

{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} title={menu.title} onClose={() => (menu = null)} />
{/if}

<style>
  .screen {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    padding: var(--space-6) var(--space-6) 0;
  }
  header {
    display: flex;
    align-items: baseline;
    gap: var(--space-4);
    margin-bottom: var(--space-5);
  }
  h1 {
    margin: 0;
    font-size: var(--font-size-xxl);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
  }
  h3 {
    margin: 0;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .quiet {
    margin: 0;
    color: var(--color-text-tertiary);
  }
  .empty {
    max-width: var(--description-width);
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding-bottom: var(--space-6);
  }
  .pick {
    display: flex;
    align-items: center;
    gap: var(--space-5);
    padding: var(--space-4);
    border: var(--border-width) solid var(--color-border);
    border-radius: var(--radius-lg);
  }
  .pick-art {
    flex: none;
    width: var(--pick-art);
    height: var(--pick-art);
    display: flex;
    box-shadow: var(--shadow-art);
    border-radius: var(--radius-art);
    overflow: hidden;
  }
  .round-art,
  .round-art :global(.cover) {
    border-radius: var(--radius-pill);
  }
  .pick-body {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }
  .eyebrow {
    margin: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  .title {
    margin: 0;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    text-align: left;
  }
  .link {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font: inherit;
  }
  .link:hover {
    text-decoration: underline;
  }
  .title.link {
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-heavy);
  }
  .sub {
    margin: 0;
    color: var(--color-text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin-top: var(--space-2);
  }
  .play {
    width: var(--control-main);
    height: var(--control-main);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
    transition: background var(--duration-fast) var(--ease);
  }
  .play:hover:not(:disabled) {
    background: var(--color-primary-bg-hover);
  }
  .action {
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
  .action:hover {
    background: var(--color-surface-hover);
  }
  .round,
  .icon {
    width: var(--control-size);
    height: var(--control-size);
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
  .row-actions .icon {
    color: var(--color-text-tertiary);
  }
  .icon:hover,
  .row-actions .icon:hover {
    color: var(--color-text);
    background: var(--color-surface-active);
  }
  .popular {
    margin-top: var(--space-5);
  }
  .popular h3 {
    margin-bottom: var(--space-3);
  }
  .rest {
    margin-top: var(--space-7);
  }
  .rest-head {
    display: flex;
    align-items: center;
    gap: var(--space-5);
    margin-bottom: var(--space-4);
  }
  .pills {
    display: flex;
    gap: var(--space-3);
  }
  .pill {
    height: var(--pill-height);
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
  .pill.active {
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .row {
    display: grid;
    grid-template-columns: var(--art-xs) minmax(0, 1fr) var(--status-width-sm) var(--status-width-sm) calc(var(--control-size) * 2);
    align-items: center;
    gap: var(--space-4);
    height: var(--row-height);
    padding: 0 var(--space-4);
    border-radius: var(--radius-md);
  }
  .row:hover {
    background: var(--color-surface-hover);
  }
  .row.selected {
    background: var(--color-surface-active);
  }
  .art {
    display: flex;
  }
  .names {
    min-width: 0;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
  }
  /* Rows look and act like the song rows on other screens (TrackList). */
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: var(--font-weight-medium);
  }
  .row.current .name {
    color: var(--accent, var(--color-accent-fallback));
  }
  .names .sub {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .cover-play {
    position: relative;
    padding: 0;
    border: none;
    background: none;
    border-radius: var(--radius-art);
    overflow: hidden;
  }
  .overlay {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background: var(--color-art-overlay);
    color: var(--color-on-overlay);
    opacity: 0;
    transition: opacity var(--duration-fast) var(--ease);
  }
  .row:hover .overlay,
  .cover-play:focus-visible .overlay {
    opacity: 1;
  }
  .kind {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .saved {
    margin: 0;
    font-size: var(--font-size-xs);
    color: var(--color-text-tertiary);
  }
  .eyebrow {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .kind,
  .ago {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
    white-space: nowrap;
  }
  .row-actions {
    display: flex;
    justify-content: flex-end;
    opacity: 0;
  }
  .row:hover .row-actions,
  .row:focus-within .row-actions {
    opacity: 1;
  }
</style>
