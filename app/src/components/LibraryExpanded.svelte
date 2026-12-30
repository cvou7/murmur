<script lang="ts">
  // The expanded library, laid out as an explorer: the panel's
  // collapsed bar, then the lists down one side and what's picked beside them.
  // Everything about this layout is here and in ExpandedAlbum, so another one
  // can take its place without touching the panel or the pages.
  import type { Snippet } from "svelte";
  import { carriesSongs } from "../lib/drag.svelte";
  import { libraryLists } from "../lib/librarylists.svelte";
  import { albumKey, type LibraryTab } from "../lib/librarylists";
  import type { View } from "../lib/view.svelte";
  import ExpandedAlbum from "./ExpandedAlbum.svelte";
  import Icon from "./Icon.svelte";
  import LibraryBrowse from "./LibraryBrowse.svelte";

  let {
    view,
    bar,
    playlistList,
    playlistPage,
    artistPage,
    adder,
  }: {
    view: View;
    /** The library panel, collapsed. */
    bar?: Snippet;
    /** The panel's playlists, at full or icon width; absent with none. */
    playlistList?: Snippet<[boolean]>;
    /** The open playlist's page; absent while none is open. */
    playlistPage?: Snippet;
    /** The open artist's page; absent while none is open. */
    artistPage?: Snippet;
    /** The panel's "+", there on every tab. */
    adder?: Snippet;
  } = $props();

  const tabs = $derived<{ id: LibraryTab; label: string }[]>([
    ...(playlistList ? [{ id: "playlists" as const, label: "Playlists" }] : []),
    { id: "albums", label: "Albums" },
    { id: "artists", label: "Artists" },
  ]);
  const tab = $derived(tabs.find((t) => t.id === view.libraryTab)?.id ?? tabs[0].id);

  /** In a narrow window the list shrinks to pictures, so song titles fit. */
  let width = $state(0);
  const narrow = $derived(width > 0 && width < 720);

  // On the view, so Back from an album or artist page finds the same pick.
  const picked = $derived(view.expandedPick);
  const data = $derived(libraryLists.data);
  const album = $derived(tab === "albums" ? data?.albums.find((a) => albumKey(a) === picked.albums) : undefined);

  /** An artist shows as their own page, so it's the page that says who is picked. */
  const openArtist = $derived(view.screen === "artist" ? (view.page?.name ?? null) : null);
  const showArtist = (name: string) => view.stayExpanded(() => view.openArtist({ site: "local", id: name, name }));
</script>

<div class="wrap">
{@render bar?.()}
<section class="expanded sheet" aria-label="Your library" bind:clientWidth={width}>
  <div class="main">
    <header>
      <h2>Your library</h2>
      <div class="tabs" role="group" aria-label="Library lists">
        {#each tabs as t (t.id)}
          <button class="tab" class:on={tab === t.id} aria-pressed={tab === t.id} onclick={() => view.setLibraryTab(t.id)}
            ondragenter={(e) => {
              if (t.id === "playlists" && carriesSongs(e)) view.setLibraryTab(t.id);
            }}
          >
            {t.label}
          </button>
        {/each}
      </div>
      {@render adder?.()}
      <button class="shrink" title="Shrink library" aria-label="Shrink library" onclick={() => view.setLibraryExpanded(false)}>
        <Icon name="shrink" size="sm" />
      </button>
    </header>

    {#if tab === "playlists"}
      <div class="split">
        <div class="list" class:narrow>{@render playlistList?.(narrow)}</div>
        {#if playlistPage}
          <div class="detail page">{@render playlistPage()}</div>
        {:else}
          <p class="detail sub">Pick a playlist to see its songs.</p>
        {/if}
      </div>
    {:else}
      <div class="split">
        <div class="list" class:narrow>
          {#key tab}
            <LibraryBrowse
              kind={tab}
              {view}
              compact={narrow}
              selected={tab === "albums" ? picked.albums : openArtist}
              autoPick={tab === "albums"}
              onPick={(key) => (tab === "albums" ? (picked.albums = key) : showArtist(key))}
            />
          {/key}
        </div>
        {#if tab === "artists"}
          {#if artistPage}
            <div class="detail page">{@render artistPage()}</div>
          {:else}
            <p class="detail sub">Pick an artist to see their page.</p>
          {/if}
        {:else}
          <div class="detail">
            {#if album}
              {#key albumKey(album)}
                <ExpandedAlbum {view} {album} />
              {/key}
            {/if}
          </div>
        {/if}
      </div>
    {/if}
  </div>
</section>
</div>

<style>
  .wrap {
    flex: 1;
    min-width: 0;
    display: flex;
    gap: var(--panel-gap);
  }
  .expanded {
    flex: 1;
    min-width: 0;
    display: flex;
    overflow: hidden;
  }
  .shrink {
    flex: none;
    width: var(--control-size);
    height: var(--control-size);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-secondary);
  }
  .shrink:hover {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  .main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-5);
    padding: var(--space-5) var(--space-5) var(--space-4);
  }
  h2 {
    margin: 0;
    font-size: var(--font-size-xl);
    font-weight: var(--font-weight-heavy);
  }
  .tabs {
    flex: 1;
    display: flex;
    gap: var(--space-2);
  }
  .tab {
    padding: var(--space-2) var(--space-4);
    border: none;
    border-radius: var(--radius-pill);
    background: var(--color-surface-raised);
    color: var(--color-text);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
  }
  .tab.on {
    background: var(--color-text);
    color: var(--color-primary-text);
  }
  .split {
    flex: 1;
    min-height: 0;
    display: flex;
    gap: var(--space-4);
  }
  .list {
    flex: none;
    width: clamp(var(--library-panel-min), 28%, var(--library-panel-width));
    --list-inset: var(--space-2);
    display: flex;
    flex-direction: column;
    /* Its search and sort stay put; the rows inside scroll. */
    overflow: hidden;
    padding: 0 var(--space-2);
    border-right: var(--border-width) solid var(--color-border);
  }
  .list > :global(.panel) {
    flex: 1;
    min-height: 0;
  }
  .list.narrow {
    width: var(--library-rail-width);
  }
  .detail {
    flex: 1;
    min-width: 0;
    overflow-y: auto;
    padding: 0 var(--space-5) var(--space-6);
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
  }
  /* A playlist's page brings its own padding and scrolling. */
  .detail.page {
    padding: 0;
    gap: 0;
    overflow: clip;
  }
  .detail.sub {
    margin: 0;
  }
  .sub {
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
</style>
