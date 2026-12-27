// "Locate playing song": back to the list the song plays from,
// scrolled to it and lit up for a moment, as MusicBee does.

import type { ScreenId } from "./modules";
import type { QueueItem } from "./types";
import type { Place } from "./view.svelte";

/** Screens a queue can be played from and found in again. */
const LISTS: readonly ScreenId[] = ["songs", "downloads", "search", "artist", "release", "webplaylist", "playlist", "folder", "autoplaylist", "later"];

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null && !Array.isArray(v);
const isRef = (v: unknown) => isObj(v) && typeof v.id === "number";
const isPage = (v: unknown) => isObj(v) && typeof v.site === "string" && typeof v.id === "string";

/** The place a queue was played from, when it's one that can still be opened. */
export function placeFrom(
  from: unknown,
  available: readonly ScreenId[],
  exists: { playlist?: (id: number) => boolean; folder?: (id: number) => boolean; auto?: (id: number) => boolean } = {},
): Place | null {
  if (!isObj(from) || typeof from.screen !== "string") return null;
  const screen = from.screen as ScreenId;
  if (!LISTS.includes(screen) || !available.includes(screen)) return null;
  switch (screen) {
    case "search":
      if (typeof from.query !== "string" || !from.query.trim()) return null;
      return { screen, query: from.query, source: (from.source as Place["source"]) ?? "songs" };
    case "artist":
    case "release":
    case "webplaylist":
      return isPage(from.page) ? { screen, page: from.page as Place["page"] } : null;
    case "playlist": {
      if (!isRef(from.playlist)) return null;
      const p = from.playlist as { id: number; name?: string | null };
      if (exists.playlist && !exists.playlist(p.id)) return null;
      return { screen, playlist: { id: p.id, name: p.name ?? null } };
    }
    case "folder": {
      if (!isRef(from.folder)) return null;
      const f = from.folder as { id: number; name?: string | null };
      if (exists.folder && !exists.folder(f.id)) return null;
      return { screen, folder: { id: f.id, name: f.name ?? null } };
    }
    case "autoplaylist": {
      if (!isRef(from.auto)) return null;
      const a = from.auto as { id: number; name?: string | null };
      if (exists.auto && !exists.auto(a.id)) return null;
      return { screen, auto: { id: a.id, name: a.name ?? null } };
    }
    default:
      return { screen };
  }
}

/**
 * Where "Locate playing song" goes: the list the queue was played from, or
 * when there's none (a queue from before, a battle preview, a list since
 * deleted) the song's album page, or Songs for a library song.
 */
export function locateTarget(
  from: unknown,
  current: QueueItem | null,
  available: readonly ScreenId[],
  exists: { playlist?: (id: number) => boolean; folder?: (id: number) => boolean; auto?: (id: number) => boolean } = {},
): Place | null {
  if (!current) return null;
  const place = placeFrom(from, available, exists);
  if (place) return place;
  const release = current.pages?.release;
  if (release && available.includes("release")) return { screen: "release", page: { site: release.site, id: release.id } };
  if (current.kind === "track" && available.includes("songs")) return { screen: "songs" };
  return null;
}

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

/**
 * Waits for the playing song's row in `root` (lists mark it aria-current,
 * and load at their own pace), scrolls it to the middle and lights it up
 * briefly. False when it never shows up (not in the list, or filtered out).
 */
export async function revealPlaying(root: ParentNode, timeoutMs = 8000): Promise<boolean> {
  return revealRow(root, '[aria-current="true"]', timeoutMs);
}

/** The same for any row `selector` finds, such as a song asked for by ID. */
export async function revealRow(root: ParentNode, selector: string, timeoutMs = 8000): Promise<boolean> {
  const until = Date.now() + timeoutMs;
  for (;;) {
    const row = root.querySelector<HTMLElement>(selector);
    if (row) {
      const calm = typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
      row.scrollIntoView?.({ block: "center", behavior: calm ? "auto" : "smooth" });
      flash(row);
      return true;
    }
    if (Date.now() >= until) return false;
    await wait(100);
  }
}

/** A short glow on the row, left alone by the list's own classes. */
function flash(el: HTMLElement) {
  if (typeof el.animate !== "function") return;
  const color = getComputedStyle(el).getPropertyValue("--color-locate").trim();
  if (!color) return;
  el.animate(
    [{ backgroundColor: color }, { backgroundColor: color, offset: 0.6 }, { backgroundColor: "transparent" }],
    { duration: 1800, easing: "ease-out" },
  );
}
