<script lang="ts">
  // The Artists, Albums and Playlists pills on Search: YouTube
  // Music and SoundCloud in one list, best match first (lib/rank). Anything
  // already in the library carries the saved mark; the library's own
  // artists, albums and playlists are under the Library pill
  // . On the Top pill (`limit`), one row, without paging.
  import Loading from "./Loading.svelte";
  import Skeleton from "./Skeleton.svelte";
  import ArtistCard from "./ArtistCard.svelte";
  import ReleaseCard from "./ReleaseCard.svelte";
  import Card from "./Card.svelte";
  import Icon from "./Icon.svelte";
  import { nearEnd, type PagedList } from "../lib/paged.svelte";
  import { plainSearchError } from "../lib/search";
  import { albumKey, mergeRanked, sameOnce } from "../lib/rank";
  import { openPage } from "../lib/open";
  import { usePlaylists } from "../lib/playlists.svelte";
  import { copySitePlaylist, siteLink } from "../lib/sitecopy";
  import { endSitePlaylistDrag, startSitePlaylistDrag } from "../lib/drag.svelte";
  import type { MenuEntry } from "./RowMenu.svelte";
  import type { ArtistRef, ReleaseRef, Site, WebPlaylistRef } from "../lib/types";
  import type { View } from "../lib/view.svelte";

  type Kind = "artists" | "albums" | "playlists";
  type Item = ArtistRef | ReleaseRef | WebPlaylistRef;

  let {
    kind,
    view,
    lists,
    saved = () => false,
    limit = null,
    canImport = false,
    sites = ["youtube", "soundcloud"],
  }: {
    kind: Kind;
    view: View;
    lists: Record<Site, PagedList<Item>>;
    /** Whether a result is already in the library. */
    saved?: (item: Item, kind: Kind) => boolean;
    /** Show only this many, without paging (the Top pill). */
    limit?: number | null;
    canImport?: boolean;
    /** Which sites' results show (the site filter beside the pills). */
    sites?: readonly Site[];
  } = $props();

  const ALL_SITES: readonly { id: Site; label: string }[] = [
    { id: "youtube", label: "YouTube Music" },
    { id: "soundcloud", label: "SoundCloud" },
  ];
  const SITES = $derived(ALL_SITES.filter((s) => sites.includes(s.id)));
  const WORD: Record<Kind, string> = { artists: "artists", albums: "albums", playlists: "playlists" };

  /** The site mark under a card: only the two sites search asks. */
  const fromSite = (s: string): Site | null => (s === "youtube" || s === "soundcloud" ? s : null);
  const names = (i: Item): (string | null | undefined)[] =>
    "name" in i ? [i.name] : "kind" in i ? [i.title, i.artist] : [i.title];
  // Albums and EPs before singles, among equally good matches.
  const group = (i: Item) => ("kind" in i && i.kind === "single" ? 1 : 0);
  // Both sites' first pages are in before anything shows, so the order
  // doesn't change under the pointer when the slower one answers.
  const loading = $derived(SITES.some((s) => lists[s.id].state === "loading"));
  const merged = $derived(
    loading
      ? []
      : sameOnce(mergeRanked(view.query, SITES.map((s) => lists[s.id].items), names, group), (i) =>
          kind === "albums" && "kind" in i ? albumKey(i.title, i.artist) : null,
        ),
  );
  const shown = $derived(limit != null ? merged.slice(0, limit) : merged);
  const failed = $derived(SITES.filter((s) => lists[s.id].state === "error"));
  const loadingMore = $derived(SITES.some((s) => lists[s.id].loadingMore));
  const moreFailed = $derived(SITES.filter((s) => lists[s.id].moreError));
  const more = $derived(SITES.some((s) => lists[s.id].more));

  function loadMore() {
    for (const s of SITES) {
      const l = lists[s.id];
      if (l.more && !l.loadingMore) void l.loadMore();
    }
  }

  // Null with the playlists module off: no Save, copy or drag then.
  const playlists = usePlaylists();

  /** Saving needs the title and cover the card already has; the count is
   * filled in when the playlist is first opened. */
  const details = (p: WebPlaylistRef) => ({
    site: p.site,
    site_id: p.id,
    title: p.title,
    owner: p.featured ? null : p.owner,
    cover_url: p.cover_url,
  });

  function webPlaylistMenu(p: WebPlaylistRef): MenuEntry[] {
    const link = siteLink(p.site, p.id);
    const items: MenuEntry[] = [{ label: "Open", run: () => view.openWebPlaylist({ site: p.site, id: p.id, name: p.title }) }];
    if (playlists) {
      const pl = playlists;
      const kept = pl.savedSite(p.site, p.id);
      items.push(
        kept
          ? { label: "Remove from library", run: () => void pl.removeSite(kept.id) }
          : { label: "Save to library", run: () => void pl.saveSite(details(p)) },
      );
      items.push({
        label: "Make a Murmur copy",
        run: async () => {
          const made = await copySitePlaylist(pl, { site: p.site, id: p.id, title: p.title }, { recordImport: canImport });
          if (made) view.openPlaylist({ id: made.id, name: made.name });
        },
      });
    }
    items.push({ label: p.site === "youtube" ? "Open on YouTube Music" : "Open on SoundCloud", run: () => openPage(link) });
    return items;
  }
</script>

{#snippet card(item: Item, also: Item[])}
  {#if kind === "artists"}
    {@const a = item as ArtistRef}
    <ArtistCard artist={a} site={fromSite(a.site)} saved={saved(a, kind)} onOpen={() => view.openArtist({ site: a.site, id: a.id, name: a.name })} />
  {:else if kind === "albums"}
    {@const r = item as ReleaseRef}
    <ReleaseCard
      release={r}
      site={fromSite(r.site)}
      saved={saved(r, kind)}
      onOpen={() => view.openRelease({ site: r.site, id: r.id, name: r.title, cover_url: r.cover_url, kind: r.kind, year: r.year })}
      extra={also.map((o) => ({
        label: o.site === "soundcloud" ? "Open the SoundCloud one" : "Open the YouTube Music one",
        run: () => view.openRelease({ site: o.site, id: o.id, name: (o as ReleaseRef).title }),
      }))}
    />
  {:else}
    {@const p = item as WebPlaylistRef}
    <Card
      title={p.title}
      sub={[p.featured ? null : p.owner, p.subtitle].filter(Boolean).join(" · ") || null}
      cover={{ src: p.cover_url }}
      site={p.site}
      saved={saved(p, kind)}
      onOpen={() => view.openWebPlaylist({ site: p.site, id: p.id, name: p.title })}
      menu={() => webPlaylistMenu(p)}
      drag={playlists ? { start: (e) => startSitePlaylistDrag(e, details(p)), end: endSitePlaylistDrag } : null}
    />
  {/if}
{/snippet}

{#snippet failures(sites: readonly { id: Site; label: string }[], more: boolean)}
  {#each sites as site (site.id)}
    {@const l = lists[site.id]}
    {@const e = (more ? l.moreError : l.error) ?? ""}
    <p class="error small" title={e}>
      {plainSearchError(e, site.label)}
      <button class="link-button" onclick={() => (more ? l.loadMore() : l.refresh())}>Try again</button>
    </p>
  {/each}
{/snippet}

{#if limit != null}
  <div class="grid one-row" aria-label={`Top ${WORD[kind]}`}>
    {#each shown as e (`${e.item.site}:${e.item.id}`)}
      {@render card(e.item, e.also)}
    {/each}
  </div>
{:else}
  <div class="cards">
    {#if loading}
      <Skeleton kind="cards" label={`Searching ${WORD[kind]}`} />
    {:else}
      {#if merged.length === 0 && failed.length < SITES.length}
        <p class="quiet">No {WORD[kind]} on YouTube Music or SoundCloud for “{view.query}”.</p>
      {/if}
      {@render failures(failed, false)}
      {#if merged.length}
        <div class="grid" aria-label={`Online ${WORD[kind]}`}>
          {#each shown as e (`${e.item.site}:${e.item.id}`)}
            {@render card(e.item, e.also)}
          {/each}
        </div>
        <div class="end">
          {#if loadingMore}
            <Loading label="Loading more" />
          {:else if moreFailed.length}
            <div>{@render failures(moreFailed, true)}</div>
          {:else if more}
            <span class="marker" use:nearEnd={loadMore}></span>
          {/if}
        </div>
      {/if}
      {#if kind === "playlists" && canImport && merged.length}
        <p class="quiet small hint">
          <Icon name="playlist" size="sm" />Right-click a playlist to save it as one of yours.
        </p>
      {/if}
    {/if}
  </div>
{/if}

<style>
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(var(--card-width), 1fr));
    gap: var(--space-2) var(--card-gap);
    margin: 0 calc(var(--space-3) * -1);
  }
  /* The Top pill shows one row of each: the rest wrap out of sight. */
  .grid.one-row {
    grid-template-rows: auto;
    grid-auto-rows: 0;
    row-gap: 0;
    overflow: hidden;
  }
  .end {
    display: flex;
    justify-content: center;
    min-height: var(--row-height);
    align-items: center;
  }
  .marker {
    display: block;
    width: 100%;
    height: var(--border-width);
  }
  .quiet {
    color: var(--color-text-tertiary);
  }
  .small {
    font-size: var(--font-size-sm);
  }
  .hint {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-top: var(--space-6);
  }
  .error {
    color: var(--color-danger);
    user-select: text;
  }
  .link-button {
    padding: 0;
    border: none;
    background: none;
    color: var(--color-text-secondary);
    font: inherit;
    text-decoration: underline;
  }
</style>
