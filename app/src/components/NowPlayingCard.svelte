<script lang="ts">
  // One part of Now Playing: the cover, the names, the lyrics (lyrics module),
  // about the artists (artists and search modules), what's up next. It sits in
  // the Now Playing panel or in a panel of its own. A part whose
  // module is off, or that has nothing to show, draws nothing at all.
  import { useMenus } from "../lib/entitymenu.svelte";
  import Loading from "./Loading.svelte";
  import { itemCover, type Player } from "../lib/player.svelte";
  import Cover from "./Cover.svelte";
  import { artistNames, findSource, useArtists } from "../lib/artists.svelte";
  import { soundcloudOwner } from "../lib/pages";
  import { useLyrics } from "../lib/lyrics.svelte";
  import { creditsSong, useSongCredits } from "../lib/songcredits.svelte";
  import SongCredits from "./SongCredits.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import { endSongDrag, selectText, startItemDrag } from "../lib/drag.svelte";
  import LyricsCard from "./LyricsCard.svelte";
  import ArtistAbout from "./ArtistAbout.svelte";
  import SongCards from "./SongCards.svelte";
  import ArtistLine from "./ArtistLine.svelte";
  import AddToPlaylist from "./AddToPlaylist.svelte";
  import type { CardId } from "../lib/layout";
  import type { View } from "../lib/view.svelte";
  import type { ArtistKey, QueueItem } from "../lib/types";

  let {
    id,
    cur,
    player,
    view,
    searchOn = false,
    mini = false,
    own = false,
    onOpenQueue,
    onArtist,
    onTitle,
    onFullScreen,
  }: {
    id: CardId;
    /** The song playing. */
    cur: QueueItem;
    player: Player;
    view: View;
    /** The search module is on: artists' site pages can be read for their picture. */
    searchOn?: boolean;
    /** The mini full view is open beside the panel: it has the lyrics. */
    mini?: boolean;
    /** In a panel of its own, which has its own way to close. */
    own?: boolean;
    onOpenQueue?: () => void;
    /** Opens an artist's page; absent when search is off. */
    onArtist?: (a: ArtistKey, name: string | null) => void;
    /** The playing song's title opens its album, or its own page (any song kind). */
    onTitle?: (item: QueueItem) => void;
    /** Opens the full-screen view (double-click the cover). */
    onFullScreen?: () => void;
  } = $props();

  const UP_NEXT = 12;
  // Null when the artists module is off: a library song's artists aren't links then.
  const artistPages = useArtists();
  const libraryCredits = $derived(artistPages?.queueCredits(cur) ?? []);
  // Null when the playlists module is off: nothing to drag the song onto then.
  const playlists = usePlaylists();
  // Null when the lyrics module is off.
  const lyrics = useLyrics();
  // Null when the song credits module is off.
  const songCredits = useSongCredits();
  /** The song's artists as named pieces, with their pages. */
  const songArtists = $derived(
    cur.artist
      ? artistNames(
          libraryCredits.length ? libraryCredits : cur.pages?.artists?.length ? cur.pages.artists : [{ text: cur.artist, page: cur.pages?.artist ?? null }],
          artistPages,
        )
      : [],
  );
  /** Each artist on the song with a page, once: an "About" card each (at most three). */
  const linked = $derived.by(() => {
    const seen = new Set<string>();
    return songArtists
      .filter((p): p is { text: string; page: ArtistKey } => p.page != null)
      .filter((p) => {
        const k = `${p.page.site}:${p.page.id.toLowerCase()}`;
        if (seen.has(k)) return false;
        seen.add(k);
        return true;
      })
      .slice(0, 3);
  });
  // A stream that came with only names (played again from History, found by
  // its lyrics): its artist is looked for on the site, by name and this song.
  const nameless = $derived(
    id === "card.artists" && searchOn && cur.kind === "stream" && cur.title && songArtists.length && !linked.length && !uploaderOf(cur)
      ? JSON.stringify([songArtists[0].text, cur.title])
      : null,
  );
  let found = $state<{ for: string; page: ArtistKey } | null>(null);
  $effect(() => {
    const want = nameless;
    if (!want) return;
    const [artist, title] = JSON.parse(want) as [string, string];
    const leave = new AbortController();
    void findSource("youtube", artist, [title], leave.signal).then(
      (f) => f && want === nameless && (found = { for: want, page: { site: f.site, id: f.id } }),
      () => {},
    );
    return () => leave.abort();
  });
  /** The page the song is on when its names link nowhere: whoever uploaded it. */
  function uploaderOf(item: QueueItem): ArtistKey | null {
    return item.pages?.artist ?? (item.kind === "stream" ? soundcloudOwner(item.url) : null);
  }
  const about = $derived.by((): { text: string; page: ArtistKey; names?: string[] }[] => {
    if (linked.length || !cur.artist) return linked;
    const up = uploaderOf(cur);
    if (up) return [{ text: cur.artist, page: up, names: [...songArtists.map((a) => a.text), cur.artist] }];
    return found && found.for === nameless ? [{ text: songArtists[0].text, page: found.page }] : [];
  });
  const next = $derived(player.upNext.slice(0, UP_NEXT));
  const more = $derived(Math.max(0, player.upNext.length - UP_NEXT));

  // Null outside the shell; the right-click then does nothing.
  const menus = useMenus();
</script>

{#if id === "card.cover"}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="art" oncontextmenu={(e) => void menus?.playing(e, cur)} draggable={playlists ? "true" : undefined} ondragstart={(e) => startItemDrag(e, cur)} ondragend={endSongDrag} ondblclick={onFullScreen} title={onFullScreen ? "Double-click for full screen" : undefined}>
    <Cover src={itemCover(cur)} size="fill" pulse blend={player.fade} look={player.coverLook()} />
  </div>
{:else if id === "card.title"}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="info" oncontextmenu={(e) => void menus?.playing(e, cur)}>
    {#key cur.uid}
      <div class="names" class:blend-in={player.fade > 0} style:--blend={`${player.fade / 2}s`}>
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="title" title={cur.title ?? ""} draggable={playlists ? "true" : undefined} ondragstart={(e) => startItemDrag(e, cur)} ondragend={endSongDrag} ondblclick={selectText}>
          {#if onTitle && cur.title}
            <button class="title-link" onclick={() => onTitle(cur)}>{cur.title}</button>
          {:else}{#if cur.title}{cur.title}{:else}<Loading label="Loading the song" />{/if}{/if}
        </div>
        {#if cur.artist}
          <div class="artist" title={cur.artist}>
            <ArtistLine artist={cur.artist} page={cur.pages?.artist} credits={libraryCredits.length ? libraryCredits : (cur.pages?.artists ?? [])} {onArtist} />
          </div>
        {/if}
      </div>
    {/key}

    <AddToPlaylist item={cur} />
  </div>
{:else if id === "card.lyrics"}
  {#if lyrics && !mini}
    <LyricsCard {player} item={cur} {lyrics} folded={!own && view.lyricsHidden} onFold={own ? undefined : (f) => view.setLyricsHidden(f)} />
  {/if}
{:else if id === "card.soundcloud"}
  {#if searchOn}
    <SongCards part="about" {view} {player} item={cur} {onArtist} />
  {/if}
{:else if id === "card.comments"}
  {#if searchOn}
    <SongCards part="comments" {view} {player} item={cur} {onArtist} />
  {/if}
{:else if id === "card.credits"}
  {#if songCredits?.enabled}
    <SongCredits store={songCredits} song={creditsSong(cur)} artists={songArtists} {onArtist} card />
  {/if}
{:else if id === "card.artists"}
  {#each about as a (`${a.page.site}:${a.page.id}`)}
    <ArtistAbout name={a.text} page={a.page} names={a.names} {searchOn} {onArtist} />
  {/each}
{:else if id === "card.next"}
  {#if next.length}
    <section class="next">
      <div class="next-head">
        <h3>Up next</h3>
        <button class="link" onclick={onOpenQueue}>Open queue</button>
      </div>
      <ul>
        {#each next as item, i (item.uid)}
          {#if item.autoplay && !next[i - 1]?.autoplay}
            <li class="auto">Autoplay</li>
          {/if}
          <li>
            <button class="row" oncontextmenu={(e) => void menus?.song(e, item)} onclick={() => player.jump(item.uid)} title={`Play ${item.title ?? ""}`}>
              <Cover src={itemCover(item)} size="xs" />
              <span class="text">
                <span class="t">{#if item.title}{item.title}{:else}<Loading label="Loading the song" />{/if}</span>
                <span class="a">{#if item.suggested}<span class="similar" title="Not in the playlist">Similar</span>{/if}<ArtistLine artist={item.artist} /></span>
              </span>
            </button>
          </li>
        {/each}
      </ul>
      {#if more > 0}
        <p class="more tabular">and {more.toLocaleString()} more</p>
      {/if}
    </section>
  {/if}
{/if}

<style>
  .similar {
    margin-right: var(--space-2);
    padding: 0 var(--space-2);
    border: var(--border-width) solid var(--color-border);
    border-radius: var(--radius-pill);
    color: var(--color-text-secondary);
  }
  .auto {
    margin: var(--space-3) 0 var(--space-1);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-bold);
    color: var(--color-text-secondary);
  }
  .next-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: var(--space-4);
  }
  h3 {
    margin: 0;
    font-size: var(--font-size-md);
    font-weight: var(--font-weight-bold);
  }
  .art {
    margin-bottom: var(--space-5);
    /* A little air at the sides, so the cover never looks like it touches the panel edge when it swells. */
    padding-inline: var(--space-2);
  }
  /* Names can be selected and copied. */
  .title,
  .artist {
    user-select: text;
  }
  .info {
    display: flex;
    align-items: flex-start;
    gap: var(--space-3);
    margin-bottom: var(--space-6);
  }
  .names {
    flex: 1;
    min-width: 0;
  }
  .title {
    font-size: var(--font-size-xl);
    font-weight: var(--font-weight-heavy);
    line-height: var(--line-height-tight);
    overflow-wrap: anywhere;
  }
  .artist {
    margin-top: var(--space-2);
    color: var(--color-text-secondary);
  }
  .title-link {
    max-width: 100%;
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    overflow-wrap: anywhere;
  }
  .title-link:hover {
    text-decoration: underline;
  }
  .next:not(:last-child) {
    margin-bottom: var(--space-5);
  }
  .next {
    padding: var(--space-4);
    border-radius: var(--radius-md);
    background: var(--color-surface-raised);
    box-shadow: var(--card-ring);
  }
  .link {
    border: none;
    background: transparent;
    padding: 0;
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    color: var(--color-text-secondary);
  }
  .link:hover {
    color: var(--color-text);
    text-decoration: underline;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-2);
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    text-align: left;
  }
  .row:hover {
    background: var(--color-surface-hover);
  }
  .text {
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .t,
  .a {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .t {
    font-weight: var(--font-weight-medium);
  }
  .a {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .more {
    margin: var(--space-3) 0 0 var(--space-2);
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
</style>
