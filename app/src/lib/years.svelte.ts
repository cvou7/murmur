// The year songs came out, for song rows in search. SoundCloud
// songs say it themselves; a YouTube Music song takes its album's year, read
// from the album's own page by the backend (cached there too). Asked once per
// album per session, at most 25 at a time; an album that doesn't say has no
// year, never a guess.
import { post } from "./api";
import type { SearchResult } from "./types";

const BATCH = 25;

class Years {
  /** Release ID -> year (null: its page doesn't say or didn't load). */
  byRelease = $state<Record<string, number | null>>({});
  private asked = new Set<string>();

  of(r: Pick<SearchResult, "year" | "release_page">): number | null {
    if (r.year != null) return r.year;
    const k = r.release_page;
    return k && k.site === "youtube" ? (this.byRelease[k.id] ?? null) : null;
  }

  /** The release date to show: the site's own date when it gave one
   *  (SoundCloud), else the year. */
  released(r: Pick<SearchResult, "year" | "release_page" | "released">): string | null {
    if (r.released) return r.released;
    const y = this.of(r);
    return y != null ? String(y) : null;
  }

  /** Reads the years of these songs' albums that aren't known yet. */
  async want(rs: readonly SearchResult[]): Promise<void> {
    const ids: string[] = [];
    for (const r of rs) {
      const k = r.release_page;
      if (r.year != null || !k || k.site !== "youtube" || this.asked.has(k.id)) continue;
      this.asked.add(k.id);
      ids.push(k.id);
    }
    for (let i = 0; i < ids.length; i += BATCH) {
      const part = ids.slice(i, i + BATCH);
      try {
        const r = await post<{ years: Record<string, number | null> }>("/api/search/years", { ids: part });
        this.byRelease = { ...this.byRelease, ...r.years };
      } catch {
        // Asked again next session; the rows just show no year.
      }
    }
  }
}

export const years = new Years();
