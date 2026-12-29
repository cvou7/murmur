<script lang="ts" module>
  /** An artist the user picked in the panel. */
  export interface PickedArtist {
    /** "link": any other web link (Bandcamp, Instagram…), `id` is the URL. */
    site: "youtube" | "soundcloud" | "musicbrainz" | "local" | "link";
    id: string;
    name: string;
  }

  /** The link a picked site artist is saved as (one accepted form each). */
  export function pickedUrl(p: PickedArtist): string | null {
    if (p.site === "youtube") return `https://music.youtube.com/channel/${p.id}`;
    if (p.site === "soundcloud") return `https://soundcloud.com/${p.id}`;
    if (p.site === "musicbrainz") return `https://musicbrainz.org/artist/${p.id}`;
    if (p.site === "link") return p.id;
    return null;
  }

  /** Text that is a link rather than a name to search for. */
  export function looksLikeArtistLink(t: string): boolean {
    const s = t.trim();
    return !/\s/.test(s) && (/^https?:\/\//i.test(s) || /^(www\.|m\.)?(music\.)?(youtube\.com|soundcloud\.com|musicbrainz\.org)\//i.test(s));
  }
</script>

<script lang="ts">
  // Picking an artist by name: a search box, and the artists
  // YouTube Music, SoundCloud and MusicBrainz have for what's typed, each
  // with its picture, name, a line under it and its site's mark. A pasted
  // link shows that one artist. Murmur's own menu look; nothing is picked
  // unless the user picks it.
  import Said from "./Said.svelte";
  import { onMount, tick, untrack } from "svelte";
  import { ApiError, get } from "../lib/api";
  import { nameKey } from "../lib/artists.svelte";
  import type { Artist, ArtistResults, LinkedPage } from "../lib/types";
  import Icon from "./Icon.svelte";
  import Loading from "./Loading.svelte";
  import SiteIcon from "./SiteIcon.svelte";

  type Source = Exclude<PickedArtist["site"], "link">;
  interface Row extends PickedArtist {
    image: string | null;
    subtitle: string | null;
  }
  type Group = { state: "loading" } | { state: "done"; rows: Row[] } | { state: "error"; message: string };

  let {
    at,
    title,
    placeholder,
    sources,
    skip = [],
    libraryNames = () => [],
    acceptLinks = false,
    asTyped = false,
    onPick,
    onClose,
  }: {
    at: { x: number; y: number };
    title: string;
    placeholder: string;
    /** Where to look, in the order shown. */
    sources: Source[];
    /** Pages to leave out ("youtube:UC…", "soundcloud:name", "musicbrainz:id", "local:key"). */
    skip?: string[];
    /** The library's artists matching what's typed (for "local"). */
    libraryNames?: (q: string) => string[];
    /** Any other https link can be picked too, as a plain link. */
    acceptLinks?: boolean;
    /** The typed name can be picked as it is, for someone found nowhere. */
    asTyped?: boolean;
    onPick: (p: PickedArtist) => void;
    onClose: () => void;
  } = $props();

  const LABEL: Record<Source, string> = {
    local: "Your library",
    youtube: "YouTube Music",
    soundcloud: "SoundCloud",
    musicbrainz: "MusicBrainz",
  };
  /** Results shown per site. */
  const PER_SITE = 5;
  /** The pause in typing before the sites are asked. */
  const WAIT_MS = 350;

  let root: HTMLDivElement | undefined = $state();
  let input: HTMLInputElement | undefined = $state();
  let text = $state("");
  let groups = $state<Partial<Record<Source, Group>>>({});
  /** A pasted link: its one artist, or why it can't be used. */
  let linked = $state<{ state: "loading" } | { state: "done"; row: Row } | { state: "error"; message: string } | null>(null);
  let left = $state(0);
  let top = $state(0);
  let placed = $state(false);

  const keyOf = (r: PickedArtist) => r.site === "link" ? `link:${r.id}` : `${r.site}:${r.site === "local" ? nameKey(r.id) : r.id}`;
  const keep = (rows: Row[]) => rows.filter((r) => !skip.includes(keyOf(r))).slice(0, PER_SITE);
  const message = (e: unknown) => (e instanceof ApiError ? e.message : String(e));

  async function place() {
    await tick();
    if (!root) return;
    const r = root.getBoundingClientRect();
    left = Math.max(0, Math.min(at.x, window.innerWidth - r.width));
    // Moves only up as results come in, so it doesn't jump about.
    top = Math.max(0, Math.min(placed ? top : at.y, window.innerHeight - r.height));
    placed = true;
  }

  // Results make it taller: it stays inside the window.
  $effect(() => {
    void [groups, linked, text];
    untrack(() => void place());
  });

  onMount(() => {
    input?.focus();
  });

  async function siteRows(site: "youtube" | "soundcloud", q: string): Promise<Row[]> {
    const r = await get<ArtistResults>(`/api/search/artists?site=${site}&q=${encodeURIComponent(q)}`);
    return r.results.map((a) => ({ site, id: a.id, name: a.name, image: a.image, subtitle: a.subtitle }));
  }

  async function brainzRows(q: string): Promise<Row[]> {
    const r = await get<{ artists: { id: string; name: string; disambiguation: string | null; kind: string | null; country: string | null }[] }>(
      `/api/artists/musicbrainz?q=${encodeURIComponent(q)}`,
    );
    return r.artists.map((a) => ({
      site: "musicbrainz" as const,
      id: a.id,
      name: a.name,
      image: null,
      subtitle: [a.disambiguation, a.kind, a.country].filter(Boolean).join(" · ") || null,
    }));
  }

  /** What a pasted link names: a YouTube or SoundCloud artist page, or a MusicBrainz artist. */
  async function readLink(t: string): Promise<Row> {
    if (/musicbrainz\.org/i.test(t)) {
      if (!sources.includes("musicbrainz")) throw new Error("MusicBrainz links can't be used here.");
      const [row] = await brainzRows(t);
      if (!row) throw new Error("That isn't a MusicBrainz artist link.");
      return row;
    }
    if (asTyped) throw new Error("Type a name, or paste a MusicBrainz artist link.");
    const r = await get<{ page: LinkedPage | null }>(`/api/search/link?url=${encodeURIComponent(t)}`).catch(() => ({ page: null }));
    const p = r.page;
    if (!p || p.kind !== "artist") {
      const web = acceptLinks ? webLink(t) : null;
      if (web) return web;
      throw new Error(
        /youtube\.com\/@/i.test(t)
          ? "Use the channel's link (youtube.com/channel/…), or search for the name."
          : "That isn't an artist link from YouTube Music, SoundCloud or MusicBrainz.",
      );
    }
    if (!sources.includes(p.site)) throw new Error(`This page is already on ${LABEL[p.site]}. Pick an artist from another site.`);
    const a = await get<Artist>(`/api/search/artist?site=${p.site}&id=${encodeURIComponent(p.id)}`).catch(() => null);
    return { site: p.site, id: p.id, name: a?.name ?? p.id, image: a?.image ?? null, subtitle: a?.audience ?? null };
  }

  /** Any https page as a plain link, named by its site. */
  function webLink(t: string): Row | null {
    let u: URL;
    try {
      u = new URL(/^https?:\/\//i.test(t) ? t : `https://${t}`);
    } catch {
      return null;
    }
    if (u.protocol !== "https:" || u.username || u.password) return null;
    const host = u.hostname.replace(/^www\./, "");
    if (/(^|\.)(youtube\.com|youtu\.be|soundcloud\.com)$/.test(host)) return null;
    return { site: "link", id: u.toString(), name: host, image: null, subtitle: "Add as a link" };
  }

  // What's typed, asked of each source after a short pause.
  $effect(() => {
    const t = text.trim();
    let stale = false;
    untrack(() => {
      groups = {};
      linked = null;
    });
    if (!t) return;
    const timer = setTimeout(() => {
      if (looksLikeArtistLink(t) || (acceptLinks && /^https:\/\/\S+$/i.test(t))) {
        linked = { state: "loading" };
        readLink(t)
          .then((row) => {
            if (stale) return;
            linked = skip.includes(keyOf(row)) ? { state: "error", message: "That one is already this artist." } : { state: "done", row };
          })
          .catch((e) => {
            if (!stale) linked = { state: "error", message: message(e) };
          });
        return;
      }
      for (const s of sources) {
        if (s === "local") {
          const rows = libraryNames(t).map((n) => ({ site: "local" as const, id: n, name: n, image: null, subtitle: null }));
          groups = { ...groups, local: { state: "done", rows: keep(rows) } };
          continue;
        }
        groups = { ...groups, [s]: { state: "loading" } };
        const ask = s === "musicbrainz" ? brainzRows(t) : siteRows(s, t);
        ask
          .then((rows) => {
            if (!stale) groups = { ...groups, [s]: { state: "done", rows: keep(rows) } };
          })
          .catch((e) => {
            if (!stale) groups = { ...groups, [s]: { state: "error", message: message(e) } };
          });
      }
    }, WAIT_MS);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  });

  /** What's typed as a row of its own, unless the library has that very name. */
  const typed = $derived.by((): Row | null => {
    const t = text.trim();
    if (!asTyped || !nameKey(t) || looksLikeArtistLink(t)) return null;
    if (libraryNames(t).some((n) => nameKey(n) === nameKey(t))) return null;
    return { site: "local", id: t, name: t, image: null, subtitle: "Add this name" };
  });

  function buttons(): HTMLButtonElement[] {
    return root ? [...root.querySelectorAll<HTMLButtonElement>("button.row")] : [];
  }

  function keydown(e: KeyboardEvent) {
    const all = buttons();
    const i = all.indexOf(document.activeElement as HTMLButtonElement);
    let handled = true;
    if (e.key === "Escape") onClose();
    else if (e.key === "ArrowDown") (all[i + 1] ?? all[0])?.focus();
    else if (e.key === "ArrowUp") {
      if (i <= 0) input?.focus();
      else all[i - 1].focus();
    } else if (e.key === "Enter" && document.activeElement === input) all[0]?.click();
    else handled = false;
    if (handled) {
      e.preventDefault();
      e.stopPropagation();
    }
  }

  function pick(r: Row) {
    onPick({ site: r.site, id: r.id, name: r.name });
  }
</script>

<svelte:window
  onpointerdown={(e) => {
    if (root && !root.contains(e.target as Node)) onClose();
  }}
  onblur={onClose}
/>

{#snippet row(r: Row)}
  <button class="row" role="option" aria-selected="false" onclick={() => pick(r)}>
    {#if r.image}
      <img class="pic" src={r.image} alt="" draggable="false" referrerpolicy="no-referrer" />
    {:else}
      <span class="pic blank" aria-hidden="true"></span>
    {/if}
    <span class="text">
      <span class="name">{r.name}</span>
      {#if r.subtitle}<span class="sub">{r.subtitle}</span>{/if}
    </span>
    {#if r.site === "musicbrainz"}
      <span class="mb" title="MusicBrainz">MB</span>
    {:else if r.site === "link"}
      <span class="mark"><Icon name="link" size="sm" /></span>
    {:else}
      <SiteIcon site={r.site} size="sm" />
    {/if}
  </button>
{/snippet}

<div
  class="picker"
  class:placed
  bind:this={root}
  role="dialog"
  aria-label={title}
  tabindex="-1"
  style:left={`${left}px`}
  style:top={`${top}px`}
  onkeydown={keydown}
>
  <div class="title">{title}</div>
  <div class="field">
    <span class="glass" aria-hidden="true"><Icon name="search" size="sm" /></span>
    <input bind:this={input} bind:value={text} {placeholder} aria-label="Artist name or link" spellcheck="false" autocomplete="off" />
  </div>
  <div class="results" role="listbox" aria-label="Artists">
    {#if linked}
      {#if linked.state === "loading"}
        <div class="quiet"><Loading label="Reading the link" /></div>
      {:else if linked.state === "error"}
        <p class="quiet"><Said text={linked.message} /></p>
      {:else}
        {@render row(linked.row)}
      {/if}
    {:else}
      {#if typed}{@render row(typed)}{/if}
      {#each sources as s (s)}
        {@const g = groups[s]}
        {#if g}
          <div class="group" role="group" aria-label={LABEL[s]}>
            <div class="head">{LABEL[s]}</div>
            {#if g.state === "loading"}
              <div class="quiet"><Loading label={`Searching ${LABEL[s]}`} /></div>
            {:else if g.state === "error"}
              <p class="quiet"><Said text={s === "musicbrainz" ? "MusicBrainz couldn't be reached." : g.message} /></p>
            {:else if !g.rows.length}
              <p class="quiet">Nothing found</p>
            {:else}
              {#each g.rows as r (keyOf(r))}{@render row(r)}{/each}
            {/if}
          </div>
        {/if}
      {/each}
    {/if}
  </div>
</div>

<style>
  /* Small until there's something to show; long names widen it. */
  .picker {
    position: fixed;
    /* Over Song info too, which can open it. */
    z-index: 21;
    width: max-content;
    min-width: calc(var(--menu-width) * 1.5);
    max-width: var(--dialog-width);
    padding: var(--space-2);
    background: var(--color-float);
    backdrop-filter: var(--float-filter);
    border: var(--border-width) solid var(--color-border-strong);
    border-radius: var(--radius-md);
    box-shadow: var(--shadow-float);
    outline: none;
    visibility: hidden;
  }
  .picker.placed {
    visibility: visible;
  }
  .title {
    padding: var(--space-1) var(--space-3) var(--space-2);
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  .field {
    position: relative;
    display: flex;
    align-items: center;
    height: var(--control-main);
  }
  .glass {
    position: absolute;
    left: var(--space-3);
    display: grid;
    color: var(--color-text-tertiary);
    pointer-events: none;
  }
  input {
    width: 100%;
    height: 100%;
    padding: 0 var(--space-3) 0 calc(var(--space-3) * 2 + var(--icon-sm));
    border: var(--border-width) solid transparent;
    border-radius: var(--radius-sm);
    background: var(--color-surface-hover);
    color: var(--color-text);
    font-size: var(--font-size-sm);
  }
  input::placeholder {
    color: var(--color-text-tertiary);
  }
  input:focus {
    outline: none;
    border-color: var(--color-border-strong);
  }
  .results:not(:empty) {
    margin-top: var(--space-2);
  }
  .mark {
    display: inline-flex;
    flex: none;
    color: var(--color-text-tertiary);
  }
  .results {
    max-height: calc(var(--menu-max-height) * 1.5);
    overflow-y: auto;
  }
  .head {
    padding: var(--space-3) var(--space-4) var(--space-1);
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  .quiet {
    margin: 0;
    padding: var(--space-2) var(--space-4);
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  .row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-2) var(--space-4);
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    text-align: left;
  }
  .row:hover,
  .row:focus-visible {
    background: var(--color-surface-hover);
    outline: none;
  }
  .pic {
    flex: none;
    width: var(--art-xs);
    height: var(--art-xs);
    border-radius: 50%;
    object-fit: cover;
  }
  .pic.blank {
    background: var(--color-surface-active);
  }
  .text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .name,
  .sub {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sub {
    font-size: var(--font-size-sm);
    color: var(--color-text-tertiary);
  }
  .mb {
    flex: none;
    font-size: var(--font-size-xs);
    font-weight: 600;
    color: var(--color-text-tertiary);
  }
</style>
