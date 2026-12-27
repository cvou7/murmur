<script lang="ts">
  // An artist: round picture, name, audience.
  import { useMenus } from "../lib/entitymenu.svelte";
  import type { ArtistRef } from "../lib/types";
  import Icon from "./Icon.svelte";
  import SavedMark from "./SavedMark.svelte";
  import SiteIcon from "./SiteIcon.svelte";
  import type { Site } from "../lib/types";

  let {
    artist,
    onOpen,
    saved = false,
    site = null,
  }: {
    artist: ArtistRef;
    onOpen: () => void;
    /** Already in the library (search). */
    saved?: boolean;
    /** The site it's from, said on mixed lists (search). */
    site?: Site | null;
  } = $props();
  let failed = $state(false);

  // Null outside the shell; the right-click then does nothing.
  const menus = useMenus();
</script>

<button class="card" title={artist.name} onclick={onOpen} oncontextmenu={(e) => menus?.artist(e, artist, onOpen)}>
  <span class="pic">
    {#if artist.image && !failed}
      <img src={artist.image} alt="" loading="lazy" draggable="false" onerror={() => (failed = true)} />
    {:else}
      <Icon name="artist" />
    {/if}
  </span>
  <span class="name">{artist.name}</span>
  <span class="sub">{#if site}<span class="from"><SiteIcon {site} size="sm" /></span>{/if}{#if saved}<SavedMark />{/if}{artist.subtitle ?? (artist.site === "soundcloud" ? "SoundCloud" : "Artist")}</span>
</button>

<style>
  .card {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    min-width: 0;
    padding: var(--space-3);
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--color-text);
    text-align: left;
    transition: background var(--duration-fast) var(--ease);
  }
  .card:hover {
    background: var(--color-surface-hover);
  }
  .pic {
    display: grid;
    place-items: center;
    width: 100%;
    aspect-ratio: 1;
    margin-bottom: var(--space-2);
    overflow: hidden;
    border-radius: var(--radius-pill);
    background: var(--color-placeholder-art);
    color: var(--color-text-tertiary);
    box-shadow: var(--shadow-art);
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .name,
  .sub {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .name {
    font-weight: var(--font-weight-medium);
  }
  .sub {
    color: var(--color-text-secondary);
    font-size: var(--font-size-sm);
  }
  .from {
    display: inline-flex;
    vertical-align: middle;
    margin-right: var(--space-1);
  }
</style>
