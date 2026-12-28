<script lang="ts">
  // New releases by artists you already have, newest first.
  import { useMenus } from "../lib/entitymenu.svelte";
  import Said from "./Said.svelte";
  import { onDestroy, onMount } from "svelte";
  import { getRelease } from "../lib/albumsongs";
  import { get, post, songArt } from "../lib/api";
  import { formatRelease } from "../lib/dates";
  import { Live } from "../lib/discovery.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { songSpec } from "../lib/pages";
  import { usePlayer } from "../lib/player.svelte";
  import type { ItemSpec, Site } from "../lib/types";
  import type { View } from "../lib/view.svelte";
  import Cover from "./Cover.svelte";
  import DiscoverStatus from "./DiscoverStatus.svelte";
  import Icon from "./Icon.svelte";
  import SavedMark from "./SavedMark.svelte";
  import SiteIcon from "./SiteIcon.svelte";
  import Skeleton from "./Skeleton.svelte";

  let { view }: { view: View } = $props();
  const player = usePlayer();
  const library = useLibrary();

  interface Item {
    key: string;
    site: Site;
    /** The release page's ID; empty for a loose upload. */
    id: string;
    url: string | null;
    title: string;
    kind: "album" | "ep" | "single" | "track";
    year: number | null;
    date: string | null;
    cover_url: string | null;
    artist: string;
    artist_page: { site: Site; id: string };
    reason: string;
    have: boolean;
    just_found: boolean;
  }
  interface Answer {
    items: Item[];
    artists: number;
    made_at: number | null;
    refreshing: boolean;
    error: string | null;
  }

  const KIND = { album: "Album", ep: "EP", single: "Single", track: "Track" };

  const live = new Live<Answer>(() => "/api/discovery/releases");
  onMount(() => void live.load());
  onDestroy(() => live.stop());

  /** The release just hidden, for Undo. */
  let hidden = $state<Item | null>(null);
  let starting = $state<string | null>(null);

  const when = (i: Item) => (i.date ? formatRelease(i.date) : String(i.year ?? ""));
  const art = (i: Item) => (i.url ? songArt({ url: i.url, cover_url: i.cover_url }) : i.cover_url);

  async function play(i: Item) {
    const wanted = player?.picking();
    starting = i.key;
    try {
      let items: ItemSpec[];
      if (i.url) {
        items = [{ url: i.url, title: i.title, artist: i.artist, cover_url: i.cover_url, pages: { artist: i.artist_page, release: null, artists: [] } }];
      } else {
        const r = await getRelease(get, `site=${i.site}&id=${encodeURIComponent(i.id)}`, true);
        items = r.tracks.filter((t) => !t.unavailable).map((t) => songSpec(t, { site: i.site, id: i.id }));
      }
      if (!wanted?.()) return;
      if (items.length) await player?.playItems(items, 0, undefined, i.url != null);
      else library.say(new Error(`No songs could be read from ${i.title}.`));
    } catch (e) {
      library.say(e);
    } finally {
      starting = null;
    }
  }

  /** A single song gets the song menu; a release, the album's. */
  function menu(e: MouseEvent, i: Item) {
    if (i.url) void menus?.song(e, { url: i.url, title: i.title, artist: i.artist, cover_url: i.cover_url, pages: { artist: i.artist_page, release: null, artists: [] } });
    else
      menus?.album(e, () => open(i), {
        site: i.site,
        id: i.id,
        title: i.title,
        artist: i.artist,
        cover_url: i.cover_url,
        release_kind: i.kind === "track" ? null : i.kind,
        year: i.year,
        artist_page: i.artist_page,
      });
  }

  function open(i: Item) {
    if (i.url) view.openArtist({ ...i.artist_page, name: i.artist });
    else view.openRelease({ site: i.site, id: i.id, name: i.title, cover_url: i.cover_url, year: i.year, kind: i.kind === "track" ? null : i.kind });
  }

  async function hide(i: Item, yes: boolean) {
    try {
      await post("/api/discovery/releases/hide", { key: i.key, hidden: yes });
      hidden = yes ? i : null;
      await live.load();
    } catch (e) {
      library.say(e);
    }
  }

  async function refresh() {
    await post("/api/discovery/releases/refresh");
    hidden = null;
    await live.load();
  }

  const about = $derived(
    live.data?.artists ? `From the ${live.data.artists} artists you have and play most, newest first.` : "From the artists you have and play most.",
  );

  // Null outside the shell; the right-click then does nothing.
  const menus = useMenus();
</script>

{#if live.data}
  <DiscoverStatus {about} refreshing={live.data.refreshing} error={live.data.error} onRefresh={() => void refresh()} />
  {#if hidden}
    <p class="undo">Hid “{hidden.title}”. <button class="quiet-button" onclick={() => void hide(hidden!, false)}>Undo</button></p>
  {/if}
  {#if live.data.items.length}
    <ul aria-label="New releases">
      {#each live.data.items as i (i.key)}
        <li class="row" oncontextmenu={(e) => menu(e, i)}>
          <button class="cover" title="Play" aria-label={`Play ${i.title}`} disabled={!player || starting === i.key} onclick={() => void play(i)}>
            <Cover src={art(i)} size="fill" />
            <span class="overlay"><Icon name="play" filled /></span>
          </button>
          <span class="names">
            <span class="line">
              <button class="link title" title={i.title} onclick={() => open(i)}>{i.title}</button>
              {#if i.just_found}<span class="new">New</span>{/if}
            </span>
            <span class="line sub">
              <SiteIcon site={i.site} size="sm" />
              <button class="link" onclick={() => view.openArtist({ ...i.artist_page, name: i.artist })}>{i.artist}</button>
              <span class="tabular">· {KIND[i.kind]} · {when(i)}</span>
              {#if i.have}<SavedMark />{/if}
            </span>
            <span class="why" title={i.reason}>{i.reason}</span>
          </span>
          <button class="icon" title="Hide" aria-label={`Hide ${i.title}`} onclick={() => void hide(i, true)}>
            <Icon name="close" size="sm" />
          </button>
        </li>
      {/each}
    </ul>
  {:else if !live.data.refreshing}
    <p class="empty">Nothing new in the last few months from the artists you listen to.</p>
  {:else}
    <Skeleton count={6} label="Looking for new releases" />
  {/if}
{:else if live.error}
  <p class="problem" role="alert"><Said text={live.error} /></p>
{:else}
  <Skeleton count={6} label="Looking for new releases" />
{/if}

<style>
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-3);
    border-radius: var(--radius-md);
  }
  .row:hover {
    background: var(--color-surface-hover);
  }
  .cover {
    position: relative;
    flex: none;
    display: flex;
    width: var(--art-md);
    height: var(--art-md);
    padding: 0;
    overflow: hidden;
    border: none;
    border-radius: var(--radius-art);
    background: transparent;
  }
  .overlay {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background: var(--color-art-overlay);
    color: var(--color-on-overlay);
    opacity: 0;
  }
  .row:hover .overlay,
  .cover:focus-visible .overlay {
    opacity: 1;
  }
  .names {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }
  .line {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
  }
  .link {
    min-width: 0;
    overflow: hidden;
    padding: 0;
    border: none;
    background: transparent;
    text-align: left;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .link:hover {
    text-decoration: underline;
  }
  .title {
    font-weight: var(--font-weight-medium);
  }
  .new {
    flex: none;
    padding: 0 var(--space-3);
    border-radius: var(--radius-pill);
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
    font-size: var(--font-size-sm);
  }
  .sub {
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .why {
    overflow: hidden;
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .icon {
    flex: none;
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
  .row:hover .icon,
  .icon:focus-visible {
    opacity: 1;
  }
  .undo {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-3);
    padding: 0 var(--space-3);
  }
  .quiet-button {
    height: var(--pill-height);
    padding: 0 var(--space-4);
    border: var(--border-width) solid var(--color-border);
    border-radius: var(--radius-pill);
    background: transparent;
  }
  .empty {
    padding: 0 var(--space-3);
    color: var(--color-text-tertiary);
  }
  .problem {
    color: var(--color-warning);
  }
</style>
