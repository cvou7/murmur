<script lang="ts">
  // A song's artist line with each credited artist as a link to their page,
  // when the site says which pages they are. The artist whose page is open
  // stays plain text, so a link never leads back to the page it's on. Takes
  // the look of whatever it sits in.
  import type { ArtistKey, Credit } from "../lib/types";
  import { artistNames, nameKey, useArtists } from "../lib/artists.svelte";

  let {
    artist,
    page = null,
    credits = [],
    here = null,
    onArtist,
    onName,
  }: {
    artist: string | null;
    page?: ArtistKey | null;
    credits?: Credit[];
    here?: ArtistKey | null;
    onArtist?: (a: ArtistKey, name: string | null) => void;
    /** Where given, a name with no known page is a link too: it's looked up. */
    onName?: (name: string) => void;
  } = $props();

  // Library names match without case or punctuation ("Otuka" is "otuka").
  const same = (k: ArtistKey, h: ArtistKey) =>
    k.site === h.site && (k.site === "local" ? nameKey(k.id) === nameKey(h.id) : k.id === h.id);
  const linkable = (k: ArtistKey | null | undefined): k is ArtistKey => !!k && !!onArtist && !(here && same(k, here));

  // Every list shows artists the same way: one name per artist, each its own
  // link where a page is known, joined by ", ".
  const artists = useArtists();
  const pieces = $derived(artistNames(credits.length ? credits : artist ? [{ text: artist, page }] : [], artists));
</script>

{#each pieces as p, i (i)}{#if i > 0}{", "}{/if}{#if linkable(p.page)}{@const k = p.page}<button class="link" onclick={() => onArtist?.(k, p.text)}>{p.text}</button
    >{:else if onName && !p.page}<button class="link" onclick={() => onName(p.text)}>{p.text}</button
    >{:else}{p.text}{/if}{/each}

<style>
  .link {
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
  }
  .link:hover {
    color: var(--color-text);
    text-decoration: underline;
  }
</style>
