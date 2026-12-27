// A search list that keeps loading as you scroll. Asks the
// backend page by page (`offset`), never twice at once, and keeps what's
// shown when a later page fails, with the error under the list.

import { ApiError } from "./api";

export interface Page<T> {
  results: T[];
  /** Whether the site has more after this page. */
  more: boolean;
  notice?: string | null;
  query?: string;
}

export type PageFetch<T> = (offset: number) => Promise<Page<T>>;

export class PagedList<T> {
  items = $state<T[]>([]);
  /** The first page: loading, done or failed. */
  state = $state<"loading" | "done" | "error">("loading");
  error = $state<string | null>(null);
  more = $state(false);
  loadingMore = $state(false);
  moreError = $state<string | null>(null);
  notice = $state<string | null>(null);
  query = $state("");
  #fetch: PageFetch<T>;
  #key: (t: T) => string;
  #gen = 0;

  constructor(fetch: PageFetch<T>, key: (t: T) => string) {
    this.#fetch = fetch;
    this.#key = key;
  }

  /** Asks for the first page; `quiet` keeps what's shown while it comes. */
  async start(quiet = false) {
    const gen = ++this.#gen;
    if (!quiet) {
      this.state = "loading";
      this.items = [];
    }
    try {
      const p = await this.#fetch(0);
      if (gen !== this.#gen) return;
      this.items = p.results;
      this.more = p.more;
      this.notice = p.notice ?? null;
      this.query = p.query ?? "";
      this.state = "done";
      this.error = null;
      this.moreError = null;
    } catch (e) {
      if (gen !== this.#gen || quiet) return;
      this.state = "error";
      this.error = message(e);
    }
  }

  /** The next page, when there is one and none is on its way. */
  async loadMore() {
    if (this.state !== "done" || !this.more || this.loadingMore) return;
    const gen = this.#gen;
    this.loadingMore = true;
    this.moreError = null;
    try {
      const p = await this.#fetch(this.items.length);
      if (gen !== this.#gen) return;
      const seen = new Set(this.items.map(this.#key));
      const fresh = p.results.filter((r) => !seen.has(this.#key(r)));
      this.items = [...this.items, ...fresh];
      // A page with nothing new ends the list, so it can't ask forever.
      this.more = p.more && fresh.length > 0;
    } catch (e) {
      if (gen === this.#gen) this.moreError = message(e);
    } finally {
      if (gen === this.#gen) this.loadingMore = false;
    }
  }

  /** Asks again for everything shown (fresh library marks), quietly. */
  async refresh() {
    if (this.state !== "done") return;
    const gen = ++this.#gen;
    const want = this.items.length;
    try {
      const all: T[] = [];
      let more = true;
      while (all.length < want && more) {
        const p = await this.#fetch(all.length);
        if (gen !== this.#gen) return;
        if (!p.results.length) break;
        all.push(...p.results);
        more = p.more;
      }
      this.items = all;
      this.more = more;
    } catch {
      // Keep what's shown.
    }
  }

  /** The pill's count: "50+" while the site has more. */
  get count(): string | null {
    if (this.state !== "done") return null;
    return `${this.items.length}${this.more ? "+" : ""}`;
  }
}

/**
 * One pill's count over several lists (each site) and the user's own
 * matches: null until one list has answered, "40+" while any has more.
 */
export function sumCount<T>(lists: readonly PagedList<T>[], own = 0): string | null {
  const done = lists.filter((l) => l.state === "done");
  if (!done.length) return null;
  const n = done.reduce((t, l) => t + l.items.length, own);
  return `${n}${done.some((l) => l.more) ? "+" : ""}`;
}

function message(e: unknown): string {
  return e instanceof ApiError ? e.message : String(e);
}

/**
 * Calls `onNear` when the element scrolls into view (a marker under a
 * list), and again each time it comes back. Used as `use:nearEnd={fn}`.
 */
export function nearEnd(node: HTMLElement, onNear: () => void) {
  let cb = onNear;
  // No observer (an old WebView, tests): nothing loads by itself.
  if (typeof IntersectionObserver === "undefined") return { update() {}, destroy() {} };
  const io = new IntersectionObserver(
    (entries) => {
      if (entries.some((e) => e.isIntersecting)) cb();
    },
    // Start loading a little before the very end.
    { rootMargin: "0px 0px 600px 0px" },
  );
  io.observe(node);
  return {
    update(next: () => void) {
      cb = next;
    },
    destroy() {
      io.disconnect();
    },
  };
}

/** What a song list on Search needs: one site's PagedList, or several merged. */
export interface SongList<T> {
  readonly items: T[];
  readonly state: "loading" | "done" | "error";
  readonly error: string | null;
  readonly more: boolean;
  readonly loadingMore: boolean;
  readonly moreError: string | null;
  readonly notice: string | null;
  readonly query: string;
  readonly count: string | null;
  loadMore(): Promise<void> | void;
  refresh(): Promise<void> | void;
}

/**
 * Several sites' lists shown as one (pick any mix of
 * YouTube Music, YouTube videos and SoundCloud). `merge` orders the items
 * (best match first, the sites taking turns). A site that fails while
 * another answers is named in the notice; the list fails only when all do.
 */
export class MergedList<T> implements SongList<T> {
  #lists: readonly { name: string; list: PagedList<T> }[];
  #merge: (items: T[][]) => T[];

  constructor(lists: readonly { name: string; list: PagedList<T> }[], merge: (items: T[][]) => T[]) {
    this.#lists = lists;
    this.#merge = merge;
  }

  get #done() {
    return this.#lists.filter((l) => l.list.state === "done");
  }

  get items(): T[] {
    return this.#merge(this.#done.map((l) => l.list.items));
  }

  get state(): "loading" | "done" | "error" {
    if (this.#done.length) return "done";
    return this.#lists.some((l) => l.list.state === "loading") ? "loading" : "error";
  }

  get error(): string | null {
    return this.#lists.find((l) => l.list.error)?.list.error ?? null;
  }

  get more(): boolean {
    return this.#done.some((l) => l.list.more);
  }

  get loadingMore(): boolean {
    return this.#lists.some((l) => l.list.loadingMore);
  }

  get moreError(): string | null {
    return this.#lists.find((l) => l.list.moreError)?.list.moreError ?? null;
  }

  get notice(): string | null {
    const failed = this.#done.length ? this.#lists.filter((l) => l.list.state === "error").map((l) => l.name) : [];
    const own = this.#lists.map((l) => l.list.notice).find((n) => n) ?? null;
    if (!failed.length) return own;
    const missing = `${failed.join(" and ")} didn't answer, so ${failed.length === 1 ? "its" : "their"} songs are missing.`;
    return own ? `${own} ${missing}` : missing;
  }

  get query(): string {
    return this.#lists.find((l) => l.list.query)?.list.query ?? "";
  }

  get count(): string | null {
    return sumCount(this.#lists.map((l) => l.list));
  }

  loadMore() {
    for (const { list } of this.#lists) if (list.more && !list.loadingMore) void list.loadMore();
  }

  refresh() {
    for (const { list } of this.#lists) void list.refresh();
  }
}
