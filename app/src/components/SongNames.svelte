<script lang="ts">
  // A song's title and artist line in a list row. The title opens the release
  // the song is on (or, with none, its uploader's page), and each credited artist opens their page, when the site
  // says which ones they are. The artist whose page this is stays plain text,
  // so a link never leads back to the page it's on.
  import type { ArtistKey, SearchResult } from "../lib/types";
  import ArtistLine from "./ArtistLine.svelte";
  import { soundcloudAlbum, soundcloudOwner, soundcloudSong } from "../lib/pages";

  let {
    r,
    here = null,
    onArtist,
    onRelease,
    page = null,
    onName,
  }: {
    r: SearchResult;
    /** The artist whose page the list is on. */
    here?: ArtistKey | null;
    onArtist?: (a: ArtistKey, name: string | null) => void;
    onRelease?: (k: ArtistKey, title: string | null) => void;
    /** The release this list is (an album's own page): a title there opens the song's artist, not this album again. */
    page?: ArtistKey | null;
    /** Looks up an artist the site gave no page for. */
    onName?: (name: string) => void;
  } = $props();

  // A SoundCloud song with no album link opens the album SoundCloud lists it
  // on, else its uploader's page (unless that is the page the list is on).
  const own = $derived(onRelease ? soundcloudSong(r.url) : null);
  const owner = $derived.by(() => {
    const k = r.artist_page ?? soundcloudOwner(r.url);
    return k && !(here && here.site === k.site && here.id === k.id) ? k : null;
  });
</script>

<span class="names">
  {#if onRelease && r.release_page && !(own && page && r.release_page.site === page.site && r.release_page.id === page.id)}
    {@const k = r.release_page}
    <button class="title link" title={r.album ? `${r.title} · ${r.album}` : r.title} onclick={() => onRelease(k, r.album)}>{r.title}</button>
  {:else if onRelease && own}
    <button class="title link" title={r.title} onclick={async () => {
      const to = await soundcloudAlbum(own);
      if (to && !(page && to.key.site === page.site && to.key.id === page.id)) onRelease(to.key, to.name);
      else if (owner && onArtist) onArtist(owner, r.artist);
    }}>{r.title}</button>
  {:else if onArtist && owner}
    <button class="title link" title={r.title} onclick={() => onArtist(owner, r.artist)}>{r.title}</button>
  {:else}
    <span class="title" title={r.title}>{r.title}</span>
  {/if}
  {#if r.artist}
    <span class="artist" title={r.artist}>
      <ArtistLine artist={r.artist} page={r.artist_page} credits={r.artists ?? []} {here} {onArtist} {onName} />
    </span>
  {/if}
</span>

<style>
  .names {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    min-width: 0;
    overflow: hidden;
  }
  .names > * {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title {
    font-weight: var(--font-weight-medium);
  }
  :global(.current) .title {
    color: var(--accent, var(--color-accent-fallback));
  }
  .artist {
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
  }
  .title.link {
    font-weight: var(--font-weight-medium);
  }
  .link:hover {
    color: var(--color-text);
    text-decoration: underline;
  }
</style>
