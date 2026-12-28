<script lang="ts">
  // The right-hand now-playing panel, as in Spotify: large cover, title and
  // artists, the lyrics, about each artist and what's up next, each a
  // NowPlayingCard. The user orders them, hides them, and can give any of
  // them a panel of its own.
  import type { Player } from "../lib/player.svelte";
  import Icon from "./Icon.svelte";
  import { useArtists } from "../lib/artists.svelte";
  import { CARD_ICONS, cardExists } from "../lib/cards";
  import { useLyrics } from "../lib/lyrics.svelte";
  import { useSongCredits } from "../lib/songcredits.svelte";
  import { useLayout } from "../lib/layout.svelte";
  import { PIECE_NAMES, popOut, type CardId, type PieceId } from "../lib/layout";
  import LayoutPiece from "./LayoutPiece.svelte";
  import NowPlayingCard from "./NowPlayingCard.svelte";
  import type { View } from "../lib/view.svelte";
  import type { ArtistKey, QueueItem } from "../lib/types";

  let {
    player,
    onClose,
    onOpenQueue,
    onArtist,
    onTitle,
    view,
    searchOn = false,
    onFullScreen,
    onMiniFull,
    mini = false,
    also = [],
  }: {
    /** Parts whose own panels have no room in this window. */
    also?: readonly CardId[];
    /** Opens the full-screen view (double-click the cover). */
    onFullScreen?: () => void;
    /** Opens or closes the mini full view in the middle panel (the header button). */
    onMiniFull?: () => void;
    /** The mini full view is open beside the panel: it has the lyrics. */
    mini?: boolean;
    player: Player;
    /** The search module is on: artists' site pages can be read for their picture. */
    searchOn?: boolean;
    onClose: () => void;
    onOpenQueue: () => void;
    /** Opens an artist's page; absent when search is off. */
    onArtist?: (a: ArtistKey, name: string | null) => void;
    /** The playing song's title opens its album, or its own page (any song kind). */
    onTitle?: (item: QueueItem) => void;
    view: View;
  } = $props();

  // The order of the panel's parts, and which are hidden.
  const layout = useLayout();
  const lyrics = useLyrics();
  const songCredits = useSongCredits();
  const artists = useArtists();
  const exists = (id: PieceId) =>
    cardExists(id as CardId, { lyrics: lyrics != null, search: searchOn, credits: songCredits?.enabled ?? false, artists: artists != null });
  const cur = $derived(player.current);
</script>

<aside class="panel sheet" aria-label="Now playing">
  <header>
    <h2>Now playing</h2>
    {#if onMiniFull && cur}
      <!-- The same view in the middle panel, with the library and player bar
           still around it. -->
      <button class="icon full" class:on={mini} title={mini ? "Close mini full view" : "Mini full view"} aria-label="Mini full view" aria-pressed={mini} onclick={onMiniFull}>
        <Icon name="mini-full" size="sm" />
      </button>
    {/if}
    {#if onFullScreen && cur}
      <button class="icon" title="Full screen" aria-label="Full screen" onclick={onFullScreen}>
        <Icon name="fullscreen" size="sm" />
      </button>
    {/if}
    <button class="icon" title="Hide" aria-label="Hide now playing" onclick={onClose}>
      <Icon name="close" size="sm" />
    </button>
  </header>
  {#if layout.editing}
    <div class="editing" data-zone="cards" data-dir="y">
      {#each layout.show("cards", exists) as id (id)}
        {@const own = `${PIECE_NAMES[id]}: give it a panel of its own`}
        <div class="part">
          <LayoutPiece {id} zone="cards" row icon={CARD_ICONS[id as CardId]} />
          <button class="icon" title={own} aria-label={own} onclick={() => layout.set(popOut(layout.current, id as CardId), `Moved ${PIECE_NAMES[id]}`)}>
            <Icon name="panel" size="sm" />
          </button>
        </div>
      {/each}
    </div>
  {:else if cur}
    {#each layout.show("cards", exists, null, also) as id (id)}
      <NowPlayingCard id={id as CardId} {cur} {player} {view} {searchOn} {mini} {onOpenQueue} {onArtist} {onTitle} {onFullScreen} />
    {:else}
      <p class="empty">Nothing in this panel. Edit layout puts parts back.</p>
    {/each}
  {:else}
    <p class="empty">Nothing playing. Double-click a song to start.</p>
  {/if}
</aside>

<style>
  /* The header's buttons show with the pointer over the panel, or the keyboard
     in it. A screen without hover keeps them. */
  @media (hover: hover) {
    .panel header button {
      opacity: 0;
    }
    .panel:hover header button,
    .panel:has(:focus-visible) header button {
      opacity: 1;
    }
  }
  .panel {
    height: 100%;
    overflow-y: auto;
    padding: var(--space-5);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: var(--space-4);
  }
  h2 {
    margin: 0;
    font-size: var(--font-size-lg);
    font-weight: var(--font-weight-bold);
  }
  .icon {
    width: var(--control-size);
    height: var(--control-size);
    display: grid;
    place-items: center;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--color-text-secondary);
  }
  .icon.full {
    margin-left: auto;
  }
  .icon:hover {
    background: var(--color-surface-hover);
    color: var(--color-text);
  }
  .icon.on {
    color: var(--color-text);
    background: var(--color-surface-raised);
  }
  .editing {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }
  .part {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .part > :global(.piece) {
    flex: 1;
    min-width: 0;
  }
  .part .icon {
    flex: none;
  }
  .empty {
    color: var(--color-text-tertiary);
  }
</style>
