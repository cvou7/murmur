<script lang="ts">
  // Artists you might like: the ones the sites put beside the artists you
  // listen to, minus everyone you already have.
  import Said from "./Said.svelte";
  import { onDestroy, onMount } from "svelte";
  import { get, post } from "../lib/api";
  import { Live, songSpec, type DiscoverSong } from "../lib/discovery.svelte";
  import { usePlayer } from "../lib/player.svelte";
  import type { ArtistRef, Site } from "../lib/types";
  import type { View } from "../lib/view.svelte";
  import ArtistCard from "./ArtistCard.svelte";
  import DiscoverStatus from "./DiscoverStatus.svelte";
  import Icon from "./Icon.svelte";
  import Skeleton from "./Skeleton.svelte";

  let { view }: { view: View } = $props();
  const player = usePlayer();

  interface Suggestion extends Omit<ArtistRef, "subtitle" | "site"> {
    site: Site;
    audience: string | null;
    because: string[];
  }
  interface Answer {
    items: Suggestion[];
    based_on: number;
    made_at: number | null;
    refreshing: boolean;
    error: string | null;
  }

  const live = new Live<Answer>(() => "/api/discovery/artists");
  onMount(() => void live.load());
  onDestroy(() => live.stop());

  const key = (a: Suggestion) => `${a.site}:${a.id}`;
  /** Turned down just now: shown with Undo until the page is left. */
  let hidden = $state<string[]>([]);
  let starting = $state<string | null>(null);
  let playProblem = $state<string | null>(null);

  function why(a: Suggestion): string {
    const names = a.because.slice(0, 2).join(" and ");
    const more = a.because.length > 2 ? ` and ${a.because.length - 2} more` : "";
    return a.site === "soundcloud" ? `SoundCloud puts them next to ${names}${more}` : `Fans of ${names}${more} listen to them`;
  }

  async function play(a: Suggestion) {
    const wanted = player?.picking();
    starting = key(a);
    playProblem = null;
    try {
      const r = await get<{ songs: DiscoverSong[] }>(`/api/discovery/artists/songs?site=${a.site}&id=${encodeURIComponent(a.id)}`);
      if (!wanted?.()) return;
      if (r.songs.length) await player?.playItems(r.songs.map(songSpec));
      else playProblem = `No songs found for ${a.name}.`;
    } catch (e) {
      playProblem = e instanceof Error ? e.message : String(e);
    } finally {
      starting = null;
    }
  }

  async function dismiss(a: Suggestion, dismissed: boolean) {
    await post("/api/discovery/artists/dismiss", { name: a.name, dismissed });
    hidden = dismissed ? [...hidden, key(a)] : hidden.filter((k) => k !== key(a));
  }

  async function refresh() {
    await post("/api/discovery/artists/refresh");
    hidden = [];
    await live.load();
  }

  const about = $derived(
    live.data?.based_on ? `Based on ${live.data.based_on} of the artists you listen to most.` : "Based on the artists you listen to most.",
  );
</script>

{#if live.data}
  <DiscoverStatus {about} refreshing={live.data.refreshing} error={live.data.error} onRefresh={() => void refresh()} />
  {#if playProblem}<p class="problem" role="alert"><Said text={playProblem} /></p>{/if}
  {#if live.data.items.length}
    <div class="grid">
      {#each live.data.items as a (key(a))}
        <div class="item">
          {#if hidden.includes(key(a))}
            <div class="gone">
              <p>You won't be shown {a.name}.</p>
              <button class="quiet" onclick={() => void dismiss(a, false)}>Undo</button>
            </div>
          {:else}
            <ArtistCard artist={{ ...a, subtitle: a.audience }} site={a.site} onOpen={() => view.openArtist({ site: a.site, id: a.id, name: a.name })} />
            <p class="why" title={why(a)}>{why(a)}</p>
            <div class="actions">
              {#if player}
                <button class="quiet" disabled={starting === key(a)} onclick={() => void play(a)} aria-label={`Play ${a.name}`}>
                  <Icon name="play" size="sm" filled />Play
                </button>
              {/if}
              <button class="quiet" onclick={() => void dismiss(a, true)} aria-label={`Not interested in ${a.name}`}>Not for me</button>
            </div>
          {/if}
        </div>
      {/each}
    </div>
  {:else if !live.data.refreshing}
    <p class="empty">Nothing to suggest yet. Add or play a few songs, then press Refresh.</p>
  {:else}
    <Skeleton count={6} label="Looking for artists" />
  {/if}
{:else if live.error}
  <p class="problem" role="alert"><Said text={live.error} /></p>
{:else}
  <Skeleton count={6} label="Looking for artists" />
{/if}

<style>
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(var(--card-width), 1fr));
    gap: var(--card-gap) var(--space-3);
  }
  .item {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .why {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    margin: 0;
    padding: 0 var(--space-3);
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin-top: var(--space-2);
    padding: 0 var(--space-3);
  }
  .quiet {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    height: var(--pill-height);
    padding: 0 var(--space-4);
    border: var(--border-width) solid var(--color-border);
    border-radius: var(--radius-pill);
    background: transparent;
    font-size: var(--font-size-sm);
    white-space: nowrap;
  }
  .quiet:hover {
    background: var(--color-surface-hover);
  }
  .gone {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--space-3);
    padding: var(--space-3);
    color: var(--color-text-tertiary);
  }
  .gone p {
    margin: 0;
  }
  .empty {
    padding: 0 var(--space-3);
    color: var(--color-text-tertiary);
  }
  .problem {
    padding: 0 var(--space-3);
    color: var(--color-warning);
  }
</style>
