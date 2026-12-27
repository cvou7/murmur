<script lang="ts">
  // Advanced search (was "Specific search"): an artist plus what you remember of the
  // song. Murmur asks the sites for the artist, keeps the songs credited to
  // them and narrows those itself (lib/specific). Songs come back as normal
  // search rows: play, add, download, drag.
  import Said from "./Said.svelte";
  import { untrack } from "svelte";
  import { get } from "../lib/api";
  import { PagedList, type Page } from "../lib/paged.svelte";
  import { trackRow } from "../lib/pages";
  import { years } from "../lib/years.svelte";
  import {
    creditedNames,
    MAX_LYRIC_CHECKS,
    MAX_PER_SITE,
    narrow,
    narrowLibrary,
    parseLength,
    parseYear,
    ready,
    siteQuery,
    type SpecificQuery,
    type SpecificSource,
    ALL_SOURCES,
  } from "../lib/specific";
  import Loading from "./Loading.svelte";
  import SearchSongs from "./SearchSongs.svelte";
  import type { LyricsStore } from "../lib/lyrics.svelte";
  import type { SearchResult, Track } from "../lib/types";
  import type { View } from "../lib/view.svelte";

  let {
    view,
    tracks,
    credits,
    lyrics,
  }: {
    view: View;
    /** Every library song. */
    tracks: Track[];
    /** Each library song's credited names (the artists module), or null. */
    credits: Record<number, string[]> | null;
    /** Null when the lyrics module is off: no lyric field then. */
    lyrics: LyricsStore | null;
  } = $props();

  let step = $state<string | null>(null);
  let error = $state<string | null>(null);
  let list = $state<PagedList<SearchResult> | null>(null);
  let notes = $state<string[]>([]);
  let run = 0;

  const enc = encodeURIComponent;

  /** One site's songs for the words, up to MAX_PER_SITE, as it pages. */
  async function siteSongs(words: string, source: "songs" | "soundcloud", n: number): Promise<SearchResult[]> {
    const out: SearchResult[] = [];
    let offset = 0;
    while (out.length < MAX_PER_SITE) {
      const p = await get<Page<SearchResult>>(`/api/search?q=${enc(words)}&source=${source}&offset=${offset}`);
      if (n !== run) return out;
      out.push(...p.results);
      if (!p.more || p.results.length === 0) break;
      offset += p.results.length;
    }
    return out;
  }

  // Runs whenever a new advanced search is asked for (the dropdown under
  // the search box sets it).
  $effect(() => {
    const asked = view.advanced;
    if (asked) untrack(() => void search(asked));
  });

  async function search(asked: SpecificQuery) {
    if (!ready(asked)) return;
    const n = ++run;
    const want: Required<SpecificQuery> = {
      artist: asked.artist,
      title: asked.title ?? "",
      year: asked.year ?? "",
      lyric: asked.lyric ?? "",
      sources: [...(asked.sources ?? ALL_SOURCES)],
      minLength: asked.minLength ?? "",
      maxLength: asked.maxLength ?? "",
    };
    error = null;
    list = null;
    notes = [];
    try {
      const sites = (["songs", "soundcloud"] as const).filter((s) =>
        want.sources.includes(s === "songs" ? "youtube" : "soundcloud"),
      );
      const words = siteQuery(want);
      step = sites.length === 2 ? "Searching YouTube Music and SoundCloud" : sites.length ? `Searching ${sites[0] === "songs" ? "YouTube Music" : "SoundCloud"}` : "Searching your library";
      const found = await Promise.allSettled(sites.map((s) => siteSongs(words, s, n)));
      if (n !== run) return;
      const failed = found.filter((f) => f.status === "rejected").length;
      if (sites.length && failed === found.length)
        throw new Error(sites.length === 2 ? "Neither YouTube Music nor SoundCloud answered." : "The site didn't answer.");
      if (failed) notes.push("One of the sites didn't answer, so its songs are missing.");
      const seen = new Set<string>();
      const rows = found
        .flatMap((f) => (f.status === "fulfilled" ? f.value : []))
        .filter((r) => !seen.has(r.url) && seen.add(r.url));

      if (parseYear(want.year) != null) {
        step = "Reading release years";
        await years.want(rows);
        if (n !== run) return;
      }
      const online = narrow(rows, want, {
        names: creditedNames,
        title: (r) => r.title,
        year: (r) => years.of(r),
        length: (r) => r.duration,
      });
      const own =
        want.sources.includes("library") ? narrowLibrary(tracks, want, credits) : { kept: [], noYear: 0 };
      let kept = online.kept;
      let ownKept = own.kept;

      if (want.lyric.trim() && lyrics) {
        step = "Reading lyrics";
        const check = kept.slice(0, MAX_LYRIC_CHECKS);
        const hold = new Set<string>();
        for (let i = 0; i < check.length; i += 10) {
          const part = check.slice(i, i + 10);
          const r = await lyrics.searchOnline(
            want.lyric,
            part.map((s) => ({ url: s.url, title: s.title, artist: s.artist, duration: s.duration, cover_url: s.cover_url })),
          );
          if (n !== run) return;
          for (const h of r.results) if (h.url) hold.add(h.url);
        }
        if (kept.length > check.length)
          notes.push(`Only checked the lyrics of the first ${check.length} of ${kept.length} songs by ${want.artist}.`);
        kept = check.filter((s) => hold.has(s.url));
        const local = await lyrics.search(want.lyric);
        if (n !== run) return;
        const ids = new Set(local.results.map((h) => h.track_id).filter((id) => id != null));
        ownKept = ownKept.filter((t) => ids.has(t.id));
      }

      const noYear = online.noYear + (parseYear(want.year) != null ? own.noYear : 0);
      if (noYear) notes.push(`${noYear} ${noYear === 1 ? "song" : "songs"} by ${want.artist} left out: the year isn't known.`);
      // Library songs that are also online show as the online row, with its saved mark.
      const onlineUrls = new Set(kept.map((r) => r.url));
      const all = [
        ...ownKept.filter((t) => !t.source_url || !onlineUrls.has(t.source_url)).map((t) => trackRow(t)),
        ...kept,
      ];
      const l = new PagedList<SearchResult>(
        async (o) => ({ query: want.artist, results: o === 0 ? all : [], offset: o, more: false, notice: null }),
        (r) => r.source_id || r.url,
      );
      await l.start();
      if (n !== run) return;
      list = l;
    } catch (err) {
      if (n === run) error = err instanceof Error ? err.message : String(err);
    } finally {
      if (n === run) step = null;
    }
  }

  /** One line saying what was asked. */
  function summary(a: SpecificQuery): string {
    const parts = [a.artist.trim()];
    if (a.title?.trim()) parts.push(`“${a.title.trim()}”`);
    if (a.year?.trim()) parts.push(a.year.trim());
    if (a.lyric?.trim()) parts.push(`lyrics “${a.lyric.trim()}”`);
    if (a.minLength?.trim()) parts.push(`at least ${a.minLength.trim()}`);
    if (a.maxLength?.trim()) parts.push(`at most ${a.maxLength.trim()}`);
    return parts.join(" · ");
  }
</script>

{#if view.advanced}
  <p class="quiet small summary">{summary(view.advanced)}</p>
{/if}

{#if step}
  <Loading label={step} />
{:else if error}
  <p class="error" role="alert"><Said text={error} /></p>
{:else if list}
  {#each notes as note (note)}<p class="quiet small">{note}</p>{/each}
  {#if list.items.length === 0}
    <p class="quiet">No songs by {list.query} fit all of that.</p>
  {:else}
    <SearchSongs {list} {view} label="Advanced search" site="YouTube Music" />
  {/if}
{:else}
  <p class="quiet small">
    Open the sliders in the search box and type the artist and anything you remember: a title guess, the year, a
    few words of the lyrics or the length. Only songs credited to that artist are kept.
  </p>
{/if}

<style>
  .summary {
    margin-bottom: var(--space-4);
    color: var(--color-text-secondary);
  }
  .quiet {
    color: var(--color-text-tertiary);
  }
  .small {
    font-size: var(--font-size-sm);
  }
  .error {
    color: var(--color-danger);
    user-select: text;
  }
</style>
