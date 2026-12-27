<script lang="ts">
  // Picking an artist or a song for a mix: one box, then what YouTube Music
  // and SoundCloud know by that name.
  import Said from "./Said.svelte";
  import { get } from "../lib/api";
  import type { MixSeed } from "../lib/discovery.svelte";
  import type { ArtistRef, SearchResult, Site } from "../lib/types";
  import Cover from "./Cover.svelte";
  import Loading from "./Loading.svelte";
  import SiteIcon from "./SiteIcon.svelte";

  let { onPick }: { onPick: (seed: MixSeed) => void } = $props();

  interface Found {
    key: string;
    name: string;
    sub: string;
    site: Site;
    image: string | null;
    round: boolean;
    seed: MixSeed;
  }

  let words = $state("");
  let busy = $state(false);
  let found = $state<Found[] | null>(null);
  let problem = $state<string | null>(null);
  let asked = 0;

  const artist = (a: ArtistRef): Found => ({
    key: `artist:${a.site}:${a.id}`,
    name: a.name,
    sub: "Artist",
    site: a.site as Site,
    image: a.image,
    round: true,
    seed: { kind: "artist", name: a.name, site: a.site as Site, id: a.id, cover_url: a.image },
  });
  const song = (site: Site) => (r: SearchResult): Found => ({
    key: `song:${r.url}`,
    name: r.title,
    sub: r.artist ? `Song · ${r.artist}` : "Song",
    site,
    image: r.cover_url,
    round: false,
    seed: { kind: "song", url: r.url, title: r.title, artist: r.artist, cover_url: r.cover_url },
  });

  async function look(e: SubmitEvent) {
    e.preventDefault();
    const q = encodeURIComponent(words.trim());
    if (!q) return;
    const mine = ++asked;
    busy = true;
    problem = null;
    const artists = (site: Site) => get<{ results: ArtistRef[] }>(`/api/search/artists?q=${q}&site=${site}`).then((r) => r.results.slice(0, 3).map(artist));
    const songs = (source: "songs" | "soundcloud", site: Site) =>
      get<{ results: SearchResult[] }>(`/api/search?q=${q}&source=${source}`).then((r) => r.results.slice(0, 4).map(song(site)));
    const answers = await Promise.allSettled([artists("youtube"), artists("soundcloud"), songs("songs", "youtube"), songs("soundcloud", "soundcloud")]);
    if (mine !== asked) return;
    busy = false;
    found = answers.flatMap((a) => (a.status === "fulfilled" ? a.value : []));
    const failed = answers.find((a) => a.status === "rejected");
    if (failed && !found.length) {
      problem = failed.reason instanceof Error ? failed.reason.message : String(failed.reason);
      found = null;
    }
  }
</script>

<form onsubmit={look}>
  <input type="text" placeholder="An artist or a song" aria-label="An artist or a song for the mix" bind:value={words} />
  <button class="go" type="submit" disabled={!words.trim() || busy}>Find</button>
</form>
{#if problem}<p class="problem" role="alert"><Said text={problem} /></p>{/if}
{#if busy}
  <Loading label="Searching" />
{:else if found}
  {#if !found.length}
    <p class="quiet">Nothing found by that name.</p>
  {:else}
    <ul>
      {#each found as f (f.key)}
        <li>
          <button class="found" onclick={() => onPick(f.seed)}>
            <span class="art" class:round={f.round}><Cover src={f.image} size="xs" /></span>
            <span class="names">
              <span class="name" title={f.name}>{f.name}</span>
              <span class="quiet">{f.sub}</span>
            </span>
            <SiteIcon site={f.site} size="sm" />
          </button>
        </li>
      {/each}
    </ul>
  {/if}
{/if}

<style>
  form {
    display: flex;
    gap: var(--space-3);
    max-width: var(--description-width);
  }
  input {
    flex: 1;
    min-width: 0;
    height: var(--control-size);
    padding: 0 var(--space-4);
    border: var(--border-width) solid var(--color-border);
    border-radius: var(--radius-pill);
    background: var(--color-surface-raised);
  }
  .go {
    height: var(--control-size);
    padding: 0 var(--space-5);
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-primary-bg);
    color: var(--color-primary-text);
    font-weight: var(--font-weight-medium);
  }
  .go:disabled {
    opacity: 0.5;
  }
  ul {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(calc(var(--card-width) * 2), 1fr));
    gap: var(--space-1) var(--space-3);
    margin: var(--space-3) 0 0;
    padding: 0;
    list-style: none;
  }
  .found {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    width: 100%;
    padding: var(--space-2);
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    text-align: left;
  }
  .found:hover {
    background: var(--color-surface-hover);
  }
  .art {
    display: flex;
    flex: none;
    overflow: hidden;
    border-radius: var(--radius-art);
  }
  .round,
  .round :global(.cover) {
    border-radius: var(--radius-pill);
  }
  .names {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }
  .name,
  .names .quiet {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .quiet {
    color: var(--color-text-tertiary);
    font-size: var(--font-size-sm);
  }
  .problem {
    color: var(--color-warning);
  }
</style>
