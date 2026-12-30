<script lang="ts">
  // "Recommended songs" under one of the user's playlists (discovery):
  // songs that go with it and aren't in it. Asked for only once it's
  // scrolled near, on its own, so the playlist never waits for it.
  import Said from "./Said.svelte";
  import { onDestroy, untrack } from "svelte";
  import { post, songArt } from "../lib/api";
  import { useBattles } from "../lib/battle.svelte";
  import { useArtists } from "../lib/artists.svelte";
  import { asResult, openByName, songSpec, type DiscoverSong } from "../lib/discovery.svelte";
  import { useLater } from "../lib/later.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import { usePlayer } from "../lib/player.svelte";
  import { usePlaylists } from "../lib/playlists.svelte";
  import { usePrivacy } from "../lib/privacy.svelte";
  import { useRatings } from "../lib/ratings.svelte";
  import { resultSong, songMenu } from "../lib/songmenu";
  import type { ItemSpec } from "../lib/types";
  import type { View } from "../lib/view.svelte";
  import Cover from "./Cover.svelte";
  import Fold from "./Fold.svelte";
  import DiscoverArtistLine from "./DiscoverArtistLine.svelte";
  import Icon from "./Icon.svelte";
  import Loading from "./Loading.svelte";
  import ReasonText from "./ReasonText.svelte";
  import RowMenu, { divider, type MenuEntry } from "./RowMenu.svelte";
  import WhyTag from "./WhyTag.svelte";

  let { playlist, trackIds, view }: { playlist: { id: number; name: string; created_at: string }; trackIds: number[]; view: View } = $props();
  const player = usePlayer();
  const artistPages = useArtists();
  const library = useLibrary();
  const playlists = usePlaylists()!;
  const ratings = useRatings();
  const privacy = usePrivacy();
  const battles = useBattles();
  const later = useLater();

  type Song = DiscoverSong & { reason: string; track_id?: number };
  interface Answer {
    songs: Song[];
    refreshing: boolean;
    error: string | null;
  }

  /** Shown until "Show more". */
  const FIRST = 10;
  let all = $state(false);
  // Set once the list has been asked for, so a changed playlist asks again.
  let looking = false;
  let answer = $state<Answer | null>(null);
  let problem = $state<string | null>(null);
  let added = $state<string[]>([]);
  let unwanted = $state<string[]>([]);
  let root: HTMLElement | undefined = $state();
  let width = $state(0);
  // The same rule as a mix's list: a column for the reason, or a tag.
  const narrow = $derived(width > 0 && width < 620);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let watcher: IntersectionObserver | undefined;
  let stopped = false;
  let asked = 0;

  // The backend keeps the list; only Refresh asks it for another.
  async function load(another = false) {
    clearTimeout(timer);
    looking = true;
    const mine = ++asked;
    try {
      const got = await post<Answer>("/api/discovery/recommend", {
        playlist: { id: playlist.id, created_at: playlist.created_at },
        track_ids: [...trackIds],
        refresh: another,
      });
      if (stopped || mine !== asked) return;
      answer = got;
      problem = null;
      // The list already has a spare where each of these was.
      added = [];
      unwanted = [];
      if (got.refreshing) timer = setTimeout(() => void load(), 1500);
    } catch (e) {
      if (!stopped && mine === asked) problem = e instanceof Error ? e.message : String(e);
    }
  }

  function start() {
    if (typeof IntersectionObserver === "undefined") return void load();
    watcher = new IntersectionObserver(
      (seen) => {
        if (!seen.some((s) => s.isIntersecting)) return;
        watcher?.disconnect();
        void load();
      },
      { rootMargin: "50%" },
    );
    watcher.observe(root!);
  }
  /** Folded away or gone: nothing more is asked, and no answer is waited on. */
  function stop() {
    looking = false;
    asked++;
    clearTimeout(timer);
    watcher?.disconnect();
  }
  // Only folding or unfolding starts over, not every look at `view`.
  const folded = $derived(view.recommendedFolded);
  $effect(() => {
    if (folded) return void (looking = false);
    untrack(start);
    return stop;
  });
  // A song added or removed: the same list, less what's in the playlist now.
  // The backend swaps only that one.
  const inIt = $derived([...trackIds].sort((a, b) => a - b).join());
  let asIn = untrack(() => inIt);
  $effect(() => {
    const now = inIt;
    untrack(() => {
      if (now !== asIn && looking) void load();
      asIn = now;
    });
  });
  onDestroy(() => (stopped = true));

  function refresh() {
    answer = null;
    out = null;
    void load(true);
  }

  let menu = $state<{ x: number; y: number; items: MenuEntry[] } | null>(null);
  /** The song just turned down, for Undo. */
  let out = $state<Song | null>(null);

  const offered = $derived(answer?.songs.filter((s) => !added.includes(s.url) && !unwanted.includes(s.url)) ?? []);
  const shown = $derived(all ? offered : offered.slice(0, FIRST));
  const lookUp = (name: string, url: string) => void openByName(view, library, artistPages, name, url);
  const spec = (s: Song): ItemSpec => (s.track_id != null ? { track_id: s.track_id } : songSpec(s));

  async function notForMe(s: Song, on: boolean) {
    const tell = (dismissed: boolean) =>
      post("/api/discovery/recommend/dismiss", { url: s.url, title: s.title, artist: s.artist, duration: s.duration, dismissed });
    unwanted = on ? [...unwanted, s.url] : unwanted.filter((u) => u !== s.url);
    out = on ? s : null;
    try {
      await tell(on);
      // A spare takes its place, or it takes its own back.
      void load();
    } catch (e) {
      unwanted = on ? unwanted.filter((u) => u !== s.url) : [...unwanted, s.url];
      out = on ? null : s;
      library.say(e);
    }
  }

  const play = (i: number) => player?.playItems(shown.map(spec), i, undefined, true);

  function openMenu(e: MouseEvent, s: Song, i: number) {
    e.preventDefault();
    const row = asResult(s);
    if (s.track_id != null) {
      row.local = true;
      row.library = { track_id: s.track_id, downloaded: false };
    }
    const items = songMenu([resultSong(row, library)], {
      player,
      library,
      ratings,
      privacy,
      battles,
      playlists,
      later,
      play: () => void play(i),
      end: [{ label: "Not for me", run: () => void notForMe(s, true) }],
    });
    menu = { x: e.clientX, y: e.clientY, items: [...items, divider] };
  }

  async function add(s: Song) {
    added = [...added, s.url];
    try {
      const id = s.track_id ?? (await library.add(asResult(s)))?.id;
      if (id == null) throw new Error(`${s.title} couldn't be added.`);
      await playlists.addTracks(playlist, [id]);
      void load();
    } catch (e) {
      added = added.filter((u) => u !== s.url);
      library.say(e);
    }
  }
</script>

<div class="recommended" class:narrow bind:this={root} bind:clientWidth={width}>
<Fold title="Recommended songs" open={!view.recommendedFolded} onToggle={(open) => view.setRecommendedFolded(!open)}>
  <div class="top">
    <p class="quiet">Based on what's in this playlist.</p>
    {#if answer?.refreshing}
      <Loading label="Looking" />
    {:else if answer}
      <button class="pill" onclick={refresh}><Icon name="retry" size="sm" />Refresh</button>
    {/if}
  </div>
  {#if problem || (answer?.error && !answer.refreshing)}
    <p class="problem" role="alert"><Said text={problem ?? answer?.error} /></p>
  {/if}
  {#if out}
    <p class="undo">Won't suggest “{out.title}” again. <button class="pill" onclick={() => void notForMe(out!, false)}>Undo</button></p>
  {/if}
  <ul>
    {#each shown as s, i (s.url)}
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <li ondblclick={() => play(i)} oncontextmenu={(e) => openMenu(e, s, i)}>
        <button class="cover" title="Play" aria-label={`Play ${s.title}`} onclick={() => play(i)}>
          <Cover trackId={s.track_id ?? null} src={songArt(s)} size="xs" />
          <span class="overlay"><Icon name="play" size="sm" filled /></span>
        </button>
        <span class="names">
          <span class="name" title={s.title}>{s.title}</span>
          <span class="sub" title={s.artist ?? ""}><DiscoverArtistLine song={s} {view} /></span>
          {#if narrow}<WhyTag reason={s.reason} onArtist={(n) => lookUp(n, s.url)} />{/if}
        </span>
        {#if !narrow}<span class="reason" title={s.reason}><ReasonText reason={s.reason} onArtist={(n) => lookUp(n, s.url)} /></span>{/if}
        <button class="pill" aria-label={`Add ${s.title} to ${playlist.name}`} onclick={() => void add(s)}><Icon name="plus" size="sm" />Add</button>
        <button class="icon" title="Not for me" aria-label={`Not for me: ${s.title}`} onclick={() => void notForMe(s, true)}><Icon name="close" size="sm" /></button>
      </li>
    {/each}
  </ul>
  {#if offered.length > FIRST}
    <button class="pill more" onclick={() => (all = !all)}>{all ? "Show less" : "Show more"}</button>
  {/if}
  {#if answer && !answer.refreshing && !shown.length && !answer.error}
    <p class="quiet">Nothing more to suggest right now. Refresh to look again.</p>
  {/if}
</Fold>
</div>

{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
{/if}

<style>
  .recommended {
    padding: 0 var(--space-3) var(--space-6);
  }
  .top {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    margin-bottom: var(--space-3);
  }
  p {
    margin: 0;
  }
  .quiet {
    color: var(--color-text-tertiary);
  }
  .problem {
    color: var(--color-warning);
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: grid;
    grid-template-columns: var(--art-xs) minmax(0, 3fr) minmax(0, 2fr) auto auto;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-2) 0;
    border-radius: var(--radius-sm);
  }
  li:hover {
    background: var(--color-surface-hover);
  }
  .cover {
    position: relative;
    display: flex;
    padding: 0;
    border: none;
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
  li:hover .overlay,
  .cover:focus-visible .overlay {
    opacity: 1;
  }
  .names {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .narrow li {
    grid-template-columns: var(--art-xs) minmax(0, 1fr) auto auto;
  }
  .names > span:not(:global(.why)),
  .reason {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .reason {
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  .sub {
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .undo {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-3);
    margin-bottom: var(--space-3);
  }
  .icon {
    display: inline-flex;
    margin-right: var(--space-2);
    padding: var(--space-2);
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-tertiary);
  }
  .icon:hover {
    color: var(--color-text);
  }
  .pill {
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
  .more {
    margin-top: var(--space-3);
  }
  .pill:hover {
    background: var(--color-surface-raised);
  }
</style>
