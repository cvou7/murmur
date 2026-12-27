// Dragging songs: from any song list onto a playlist in the library panel
// (like Spotify), and rows within a playlist to reorder it. The desktop
// window turns off Tauri's own file drop ("dragDropEnabled": false) so the
// web view's drag and drop works on Windows.

import type { SongToAdd } from "./library.svelte";
import type { QueueItem } from "./types";
import type { SiteDetails } from "./playlists.svelte";

/** What's being dragged. Library songs go by ID; songs from the sites are
 * added to the library first when dropped. */
export type DragSongs =
  | { kind: "tracks"; ids: number[]; label: string; from?: { playlist: number; entry: number } }
  | { kind: "songs"; songs: SongToAdd[]; label: string };

class DragState {
  current = $state<DragSongs | null>(null);
  /** A YouTube Music or SoundCloud playlist being dragged (a search card or
   * its page's header): onto the library panel it's saved, onto "+" copied,
   * onto one of the user's playlists its songs are added. */
  sitePlaylist = $state<SiteDetails | null>(null);
}

export const dragging = new DragState();

const TYPE = "application/x-murmur-songs";

/** Starts dragging songs from a row. */
export function startSongDrag(e: DragEvent, what: DragSongs) {
  if (!e.dataTransfer) return;
  dragging.current = what;
  // On the row itself: a row that leaves the page mid-drag (the list under it
  // switched to playlists) still hears the drag end, and the window doesn't.
  e.target?.addEventListener("dragend", () => endSongDrag(), { once: true });
  e.dataTransfer.effectAllowed = "copyMove";
  e.dataTransfer.setData(TYPE, "1");
  e.dataTransfer.setData("text/plain", what.label);
  // A small label instead of a picture of the whole row.
  const ghost = document.createElement("div");
  ghost.className = "drag-ghost";
  ghost.textContent = what.label;
  document.body.appendChild(ghost);
  e.dataTransfer.setDragImage(ghost, 12, 12);
  requestAnimationFrame(() => ghost.remove());
}

export function endSongDrag() {
  dragging.current = null;
  for (const g of document.querySelectorAll(".drag-ghost")) g.remove();
}

const SITE_TYPE = "application/x-murmur-site-playlist";

/** Starts dragging a site playlist, with a small label like songs have. */
export function startSitePlaylistDrag(e: DragEvent, what: SiteDetails) {
  if (!e.dataTransfer) return;
  dragging.sitePlaylist = what;
  e.dataTransfer.effectAllowed = "copy";
  e.dataTransfer.setData(SITE_TYPE, "1");
  e.dataTransfer.setData("text/plain", what.title);
  const ghost = document.createElement("div");
  ghost.className = "drag-ghost";
  ghost.textContent = what.title;
  document.body.appendChild(ghost);
  e.dataTransfer.setDragImage(ghost, 12, 12);
  requestAnimationFrame(() => ghost.remove());
}

export function endSitePlaylistDrag() {
  dragging.sitePlaylist = null;
  for (const g of document.querySelectorAll(".drag-ghost")) g.remove();
}

/** Whether a drag over this element carries a site playlist. */
export function carriesSitePlaylist(e: DragEvent): boolean {
  return dragging.sitePlaylist != null && (e.dataTransfer?.types.includes(SITE_TYPE) ?? true);
}

/** Whether a drag over this element carries songs. */
export function carriesSongs(e: DragEvent): boolean {
  return dragging.current != null && (e.dataTransfer?.types.includes(TYPE) ?? true);
}

/**
 * Drags the playing song (the player bar's and the Now Playing panel's
 * cover and title). A stream whose names haven't arrived yet
 * can't be dragged: there's nothing to add yet.
 */
export function startItemDrag(e: DragEvent, item: QueueItem) {
  if (item.kind === "track") {
    startSongDrag(e, { kind: "tracks", ids: [item.track_id], label: item.title ?? "1 song" });
    return;
  }
  if (!item.title) {
    e.preventDefault();
    return;
  }
  startSongDrag(e, {
    kind: "songs",
    songs: [
      {
        url: item.url,
        source_id: "",
        title: item.title,
        artist: item.artist,
        album: null,
        duration: item.duration,
        cover_url: item.cover_url,
      },
    ],
    label: item.title,
  });
}

/**
 * Selects all of an element's text. A draggable title (it drags the song)
 * can't be selected with the mouse in the web view, so a double-click
 * selects it whole instead, ready to copy.
 */
export function selectText(e: MouseEvent) {
  const el = e.currentTarget as HTMLElement | null;
  if (!el) return;
  const range = document.createRange();
  range.selectNodeContents(el);
  const sel = window.getSelection();
  sel?.removeAllRanges();
  sel?.addRange(range);
}
