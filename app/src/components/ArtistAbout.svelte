<script lang="ts">
  // "About the artist" in the Now Playing panel, one card per
  // artist on the song, as in Spotify. What's shown comes from what Murmur
  // already knows: the artist's YouTube Music or SoundCloud page (picture,
  // audience, description; with the search module) and who they are on
  // MusicBrainz (genres, links; with the artists module). A card with
  // nothing to show isn't shown at all.
  import { useMenus } from "../lib/entitymenu.svelte";
  import { onDestroy, untrack } from "svelte";
  import { get } from "../lib/api";
  import { Asking } from "../lib/asking";
  import { openLink } from "../lib/open";
  import { nameKey, useArtists, type Identity } from "../lib/artists.svelte";
  import { useLibrary } from "../lib/library.svelte";
  import Cover from "./Cover.svelte";
  import LinkName from "./LinkName.svelte";
  import type { Artist, ArtistKey, Site } from "../lib/types";

  let {
    name,
    page,
    names,
    searchOn,
    onArtist,
  }: {
    name: string;
    page: ArtistKey;
    /** The page is only the song's uploader: a card is shown when it goes by
     *  one of these names, the song's artists. A label's channel gets none. */
    names?: string[];
    searchOn: boolean;
    onArtist?: (a: ArtistKey, name: string | null) => void;
  } = $props();

  const artists = useArtists();
  const library = useLibrary();

  /** What's known so far, the same as the artist's page shows. */
  const identity = $derived(artists?.who(page.site, page.id) ?? null);
  let profile = $state<Artist | null>(null);
  let expanded = $state(false);

  /** A site that didn't answer is asked again after these waits. */
  const RETRY_MS = [4_000, 20_000];

  // The artist, not the object naming them: every pause hands over a fresh
  // queue item, and that must not empty the card and fold its text again.
  const key = $derived(`${page.site}:${page.id}`);
  type Run = { gone: boolean; leave: AbortSignal };
  let shown = "";
  // For the slow lookups about the artist on show.
  let leave = new AbortController();
  onDestroy(() => leave.abort());
  $effect(() => {
    const k = key;
    void artists?.changed;
    const on = searchOn;
    return untrack(() => {
      if (k !== shown) {
        shown = k;
        leave.abort();
        leave = new AbortController();
        profile = null;
        expanded = false;
      }
      const run = { gone: false, leave: leave.signal };
      void load(run, { site: page.site, id: page.id }, name, on);
      return () => (run.gone = true);
    });
  });

  async function load(run: Run, p: ArtistKey, n: string, on: boolean) {
    if (p.site === "youtube" || p.site === "soundcloud") {
      // What's saved first, as on the artist's page; the whole answer after it.
      if (artists && !artists.knows(p.site, p.id)) artists.identity(p.site, p.id, n, false, true).catch(() => {});
      artists?.identity(p.site, p.id, n, false, false, run.leave).catch(() => {});
      if (on) await readProfile(run, [{ site: p.site, id: p.id }]);
      return;
    }
    if (!artists) return;
    // What's saved about them first: asking the sites who they are can take a
    // while, and the picture and description needn't wait for it.
    let read = "";
    let whole: Identity | null = null;
    const use = async (i: Identity) => {
      if (run.gone) return;
      const sites = accounts(i);
      const want = sites.map((s) => `${s.site}:${s.id}`).join(" ");
      if (!on || !want || want === read) return;
      read = want;
      await readProfile(run, sites);
    };
    if (!artists.knows(p.site, p.id)) artists.identity(p.site, p.id, n, false, true).then(
        (i) => void (whole ?? use(i)),
        () => {},
      );
    whole = await artists.identity(p.site, p.id, n, false, false, run.leave).catch(() => null);
    if (run.gone || !whole) return;
    // Not waited for: a picture that's slow to come would hold up the look below.
    void use(whole);
    // An account nothing names: look on that site, as the artist's page does,
    // so it's here from the start and not only once that page was opened.
    // A find is saved, and `changed` brings it here.
    const sources = whole.sources;
    const missing = (["youtube", "soundcloud"] as const).filter((s) => !sources[s]);
    if (run.gone || !on || p.site !== "local" || !missing.length) return;
    const local = await artists.local(whole.local_names.length ? whole.local_names : [p.id]).catch(() => null);
    const titles = local?.tracks.map((t) => t.title) ?? [];
    if (run.gone) return;
    for (const site of missing) void artists.findAccount(site, p.id, whole.name, titles, run.leave);
  }

  /** The site pages to take the picture and description from (YouTube first). */
  function accounts(i: Identity): { site: Site; id: string }[] {
    return (["youtube", "soundcloud"] as const).flatMap((site) => {
      const id = i.sources[site];
      return id ? [{ site, id }] : [];
    });
  }

  /** Shows the first of these pages that opens. */
  async function readProfile(run: Run, sites: { site: Site; id: string }[]) {
    for (let tries = 0; ; tries++) {
      for (const s of sites) {
        const a = await profileOf(s.site, s.id, run.leave).catch(() => null);
        if (run.gone) return;
        if (a) return void (profile = a);
      }
      if (tries >= RETRY_MS.length) return;
      await new Promise((r) => setTimeout(r, RETRY_MS[tries]));
      if (run.gone) return;
    }
  }

  const description = $derived(profile?.description?.trim() || null);
  const genres = $derived(identity?.genres ?? []);
  const links = $derived(identity?.links ?? []);
  /** What the card calls them: for an uploader, the song's artist their page is named after. */
  const called = $derived(names ? names.find((n) => profile && nameKey(n) === nameKey(profile.name)) : name);
  const show = $derived(
    called != null && !!(profile?.image || profile?.audience || description || genres.length || links.length),
  );

  // Null outside the shell; the right-click then does nothing.
  const menus = useMenus();
</script>

<script module lang="ts">
  // Site pages asked for while the app runs, so changing songs is quick.
  const profiles = new Map<string, Asking<Artist>>();
  function profileOf(site: Site, id: string, leave: AbortSignal): Promise<Artist> {
    const key = `${site}:${id}`;
    let asking = profiles.get(key);
    if (!asking || asking.dropped) {
      const made = new Asking((stop) => get<Artist>(`/api/search/artist?site=${site}&id=${encodeURIComponent(id)}`, stop), leave);
      profiles.set(key, made);
      made.answer.catch(() => profiles.get(key) === made && profiles.delete(key));
      asking = made;
    }
    return asking.join(leave);
  }
</script>

{#if show}
  <section class="card" aria-label={`About ${called}`}>
    <h3>About the artist</h3>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="who" oncontextmenu={(e) => menus?.artist(e, page, () => onArtist?.(page, called ?? null))}>
      {#if profile?.image}
        <span class="art"><Cover src={profile.image} size="fill" /></span>
      {/if}
      <div class="names">
        {#if onArtist}
          <button class="name link" onclick={() => onArtist(page, called ?? null)}>{called}</button>
        {:else}<span class="name">{called}</span>{/if}
        {#if profile?.audience}<span class="dim">{profile.audience}</span>{/if}
      </div>
    </div>
    {#if genres.length}
      <p class="genres" aria-label="Genres">
        {#each genres as g (g)}<span class="genre">{g}</span>{/each}
      </p>
    {/if}
    {#if description}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
      <p class="about" class:open={expanded} onclick={() => (expanded = !expanded)} title={expanded ? "" : "Show all"}>
        {description}
      </p>
    {/if}
    {#if links.length}
      <p class="links">
        {#each links as l (l.url)}
          <button class="chip" title={l.url} onclick={() => void openLink(l.url).catch((e) => library.say(e))}><LinkName label={l.label} /></button>
        {/each}
      </p>
    {/if}
  </section>
{/if}

<style>
  .card {
    padding: var(--space-4);
    border-radius: var(--radius-md);
    background: var(--color-surface-raised);
    margin-bottom: var(--space-5);
  }
  h3 {
    margin: 0 0 var(--space-4);
    font-size: var(--font-size-md);
    font-weight: var(--font-weight-bold);
  }
  .who {
    display: flex;
    align-items: center;
    gap: var(--space-4);
  }
  .art {
    width: var(--lyrics-about-art);
    height: var(--lyrics-about-art);
    flex: none;
    border-radius: var(--radius-pill);
    overflow: hidden;
  }
  .names {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }
  .name {
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
    overflow-wrap: anywhere;
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    text-align: left;
  }
  .link:hover {
    text-decoration: underline;
  }
  .dim {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .genres,
  .links {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin: var(--space-4) 0 0;
  }
  .genre {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .genre + .genre::before {
    content: "· ";
    color: var(--color-text-tertiary);
  }
  .about {
    user-select: text;
    margin: var(--space-4) 0 0;
    font-size: var(--font-size-sm);
    line-height: var(--line-height-normal);
    color: var(--color-text-secondary);
    white-space: pre-line;
    display: -webkit-box;
    -webkit-line-clamp: 4;
    line-clamp: 4;
    -webkit-box-orient: vertical;
    overflow: hidden;
    cursor: pointer;
  }
  .about.open {
    display: block;
    cursor: auto;
  }
  .chip {
    height: var(--pill-height);
    padding: 0 var(--space-4);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-pill);
    background: transparent;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .chip:hover {
    color: var(--color-text);
    background: var(--color-surface-hover);
  }
</style>
