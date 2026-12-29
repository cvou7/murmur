<script lang="ts">
  // A song's credits, in Now Playing and in Song info: each role,
  // the people, and who says so. A name is a link only when it surely names
  // that person: one of the song's own artists, or someone MusicBrainz
  // identifies. Otherwise it's plain text. Producers of library songs have pages
  // too, by name alone where nothing more is known; producers the credits miss
  // can be added here.
  import Said from "./Said.svelte";
  import { onDestroy, untrack } from "svelte";
  import Icon from "./Icon.svelte";
  import Loading from "./Loading.svelte";
  import { ApiError } from "../lib/api";
  import { nameKey, useArtists } from "../lib/artists.svelte";
  import { creditsKey, type CreditedPerson, type CreditsSong, type SongCreditsAnswer, type SongCreditsStore } from "../lib/songcredits.svelte";
  import type { ArtistKey, Credit } from "../lib/types";

  let {
    store,
    song,
    artists = [],
    onArtist,
    card = false,
  }: {
    store: SongCreditsStore;
    song: CreditsSong;
    /** The song's own artists, with their pages. */
    artists?: Credit[];
    onArtist?: (a: ArtistKey, name: string | null) => void;
    /** A card in the Now Playing panel: hidden when there's nothing to show. */
    card?: boolean;
  } = $props();

  const library = useArtists();
  let answer = $state<SongCreditsAnswer | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(false);
  let asking = 0;

  let leave = new AbortController();
  onDestroy(() => leave.abort());

  function load(fresh = false) {
    const mine = ++asking;
    loading = true;
    error = null;
    // The last song's lookup is left only after this one has joined, so asking
    // again for the same song doesn't drop it.
    const before = leave;
    leave = new AbortController();
    const asked = store.credits(song, fresh, leave.signal);
    before.abort();
    asked.then(
      (a) => {
        if (mine !== asking) return;
        answer = a;
        loading = false;
      },
      (e) => {
        if (mine !== asking) return;
        error = e instanceof ApiError ? e.message : String(e);
        loading = false;
      },
    );
  }

  // Only a different song asks again, not every player update.
  const key = $derived(creditsKey(song));
  $effect(() => {
    void key;
    answer = null;
    untrack(() => load());
  });

  // The user added or took back a producer: what's shown is asked again.
  let seenEdits = untrack(() => store.edits);
  $effect(() => {
    if (store.edits === seenEdits) return;
    seenEdits = store.edits;
    untrack(() => load());
  });

  function page(p: CreditedPerson, role: string): ArtistKey | null {
    const own = artists.find((a) => a.page && nameKey(a.text) === nameKey(p.name));
    if (own?.page) return own.page;
    if (!library) return null;
    const producer = role === "Producer" ? store.producer(p.name, p.mbid) : null;
    if (producer) return store.pageOf(producer, library);
    if (p.mbid) return { site: "musicbrainz", id: p.mbid };
    // A library song's producer has a page by name; a stream's has nothing on it.
    return role === "Producer" && song.kind === "track" ? { site: "local", id: p.name } : null;
  }

  const found = $derived((answer?.roles.length ?? 0) > 0);
  // Said once under the list when everyone has the same source; else a tag by
  // each name, so it's still clear who says what.
  const oneSource = $derived.by(() => {
    const all = new Set((answer?.roles ?? []).flatMap((g) => g.people.map((p) => p.sources.join(", "))));
    return all.size === 1 ? [...all][0] : null;
  });
  const missing = $derived(answer?.unreachable ?? []);
</script>

{#if !card || loading || found}
  <section class:card aria-label="Credits">
    <h3>Credits</h3>
    {#if loading}
      <Loading label="Looking for credits" />
    {:else if error}
      <p class="quiet" role="alert"><Said text={error} /> <button class="link" onclick={() => load(true)}>Try again</button></p>
    {:else if answer}
      {#if !found}
        <p class="quiet">No credits found for this song.</p>
      {/if}
      <dl>
        {#each answer.roles as group (group.role)}
          <dt>{group.role}</dt>
          {#each group.people as p (p.name)}
            {@const to = onArtist ? page(p, group.role) : null}
            <dd>
              <span class="name">
                {#if to}
                  <button class="person" onclick={() => onArtist?.(to, p.name)}>{p.name}</button>
                {:else}{p.name}{/if}
                {#if p.detail}<span class="detail">{p.detail}</span>{/if}
              </span>
              {#if p.own != null && song.kind === "track"}
                {@const id = song.track_id}
                <button class="remove" title="Remove" aria-label={`Remove ${p.name} as a producer`} onclick={() => void store.removeProducer(id, p)}>
                  <Icon name="close" size="sm" />
                </button>
              {/if}
              {#if !oneSource}
                {#each p.sources as source (source)}
                  <span class="tag" title={`Source: ${source}`}>{source}</span>
                {/each}
              {/if}
            </dd>
          {/each}
        {/each}
      </dl>
      {#if oneSource}
        <p class="from">{oneSource.includes(", ") ? "Sources" : "Source"}: {oneSource}</p>
      {/if}
      {#if missing.length}
        <p class="quiet">Couldn't reach {missing.join(" or ")}. <button class="link" onclick={() => load(true)}>Try again</button></p>
      {/if}
      {#if song.kind === "track"}
        {@const id = song.track_id}
        <button class="add" onclick={() => store.askProducer([id])}><Icon name="plus" size="sm" />Add a producer</button>
      {/if}
    {/if}
  </section>
{/if}

<style>
  .card {
    margin-bottom: var(--space-6);
    padding: var(--space-4);
    border-radius: var(--radius-md);
    background: var(--color-surface-raised);
  }
  h3 {
    margin: 0 0 var(--space-3);
    font-size: var(--font-size-md);
    font-weight: var(--font-weight-bold);
  }
  dl {
    margin: 0;
  }
  /* A role is a small heading over its names; the source is set apart from
     both, under a line or in a tag. */
  dt {
    margin-top: var(--space-5);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-bold);
    text-transform: uppercase;
    color: var(--color-text-tertiary);
  }
  dt:first-child {
    margin-top: 0;
  }
  dd {
    margin: var(--space-2) 0 0;
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: var(--space-2);
    overflow-wrap: anywhere;
    user-select: text;
  }
  .name {
    margin-right: auto;
  }
  .detail {
    margin-left: var(--space-2);
  }
  .detail,
  .quiet,
  .from {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .detail,
  .from {
    color: var(--color-text-tertiary);
  }
  .tag {
    padding: 0 var(--space-3);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    font-size: var(--font-size-xs);
    color: var(--color-text-tertiary);
    white-space: nowrap;
  }
  .from {
    margin: var(--space-5) 0 0;
    padding-top: var(--space-3);
    border-top: var(--border-width) solid var(--color-border-strong);
  }
  .quiet {
    margin: var(--space-3) 0 0;
  }
  .remove,
  .add {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-tertiary);
    font: inherit;
    font-size: var(--font-size-sm);
  }
  .remove {
    align-self: center;
  }
  .add {
    margin-top: var(--space-4);
  }
  .remove:hover,
  .add:hover {
    color: var(--color-text);
  }
  .person,
  .link {
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
  }
  .person:hover,
  .link:hover {
    text-decoration: underline;
  }
  .link {
    color: var(--color-text);
    font-weight: var(--font-weight-medium);
  }
</style>
