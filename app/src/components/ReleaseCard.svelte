<script lang="ts">
  // An album, EP or single: square cover, title, "Album · 2024" (with who
  // it's by in search). A right-click opens it, battles its songs or saves it for later.
  import type { ArtistKey, ReleaseRef, Site } from "../lib/types";
  import { releaseLine } from "../lib/pages";
  import { useLater } from "../lib/later.svelte";
  import { useBattles } from "../lib/battle.svelte";
  import Cover from "./Cover.svelte";
  import SavedMark from "./SavedMark.svelte";
  import SiteIcon from "./SiteIcon.svelte";
  import RowMenu, { divider, type MenuEntry } from "./RowMenu.svelte";

  let {
    release,
    onOpen,
    artist = null,
    artistPage = null,
    saved = false,
    extra = [],
    site = null,
  }: {
    release: ReleaseRef;
    onOpen: () => void;
    /** Who it's by, when the card sits on their page. */
    artist?: string | null;
    artistPage?: ArtistKey | null;
    /** Already in the library (search). */
    saved?: boolean;
    /** More menu entries after Open (the same album on the other site). */
    extra?: MenuEntry[];
    /** The site it's from, said on mixed lists (search). */
    site?: Site | null;
  } = $props();

  // Null when the listen-later module is off.
  const later = useLater();
  // Null when the battle module is off.
  const battles = useBattles();
  let menu = $state<{ x: number; y: number; items: MenuEntry[] } | null>(null);
  const by = $derived(release.artist ?? artist);
  const sub = $derived(release.artist ? `${releaseLine(release)} · ${release.artist}` : releaseLine(release));

  function openMenu(e: MouseEvent) {
    e.preventDefault();
    const items: MenuEntry[] = [{ label: "Open", run: onOpen }, ...extra];
    if (battles && release.kind !== "single") {
      items.push({
        label: "Battle its songs",
        run: () => void battles.askRelease({ site: release.site, id: release.id }, release.title),
      });
    }
    if (later) {
      items.push(
        divider,
        later.pageItem({
          kind: "release",
          site: release.site,
          id: release.id,
          title: release.title,
          artist: by,
          cover_url: release.cover_url,
          release_kind: release.kind,
          year: release.year,
          artist_page: artistPage,
        }),
      );
    }
    menu = { x: e.clientX, y: e.clientY, items };
  }
</script>

<button class="card" title={release.title} onclick={onOpen} oncontextmenu={openMenu}>
  <span class="art"><Cover src={release.cover_url} size="fill" /></span>
  <span class="title">{release.title}</span>
  <span class="sub tabular">{#if site}<span class="from"><SiteIcon {site} size="sm" /></span>{/if}{#if saved}<SavedMark />{/if}{sub}</span>
</button>

{#if menu}
  <RowMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
{/if}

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
  .art {
    margin-bottom: var(--space-2);
    overflow: hidden;
    border-radius: var(--radius-art);
  }
  .title,
  .sub {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title {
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
