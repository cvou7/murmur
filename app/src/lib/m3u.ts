// Saving a playlist as M3U. The desktop app asks where with the system's
// save dialog and the backend writes the file; a plain browser (UI work)
// downloads the text instead.

import { isTauri } from "@tauri-apps/api/core";
import { ApiError, post, url } from "./api";
import type { Exported, PlaylistRef } from "./types";

const LAST_DIR = "strata.exportDir";

/** A playlist name made safe as a Windows file name. */
export function fileName(name: string): string {
  const safe = name
    .replace(/[<>:"/\\|?*\u0000-\u001f]/g, " ")
    .replace(/\s+/g, " ")
    .trim()
    .replace(/[. ]+$/, "");
  return `${safe || "Playlist"}.m3u8`;
}

/** The folder part of a path the save dialog returned. */
export function folderOf(path: string): string | null {
  const i = Math.max(path.lastIndexOf("\\"), path.lastIndexOf("/"));
  return i > 0 ? path.slice(0, i) : null;
}

/** "Saved Gym.m3u8." plus what was left out. */
export function exportMessage(e: Pick<Exported, "path" | "left_out">): string {
  const name = e.path.slice(Math.max(e.path.lastIndexOf("\\"), e.path.lastIndexOf("/")) + 1);
  const left =
    e.left_out === 0
      ? ""
      : ` ${e.left_out} streaming ${e.left_out === 1 ? "song was" : "songs were"} left out (no file yet).`;
  return `Saved ${name}.${left}`;
}

/** The file part of a path. */
export function baseName(path: string): string {
  return path.slice(Math.max(path.lastIndexOf("\\"), path.lastIndexOf("/")) + 1);
}

/**
 * Asks where to save and exports. Null when the user cancelled. A file
 * Murmur didn't make (one of MusicBee's playlists, say) is replaced only
 * after `confirmReplace` says yes; the backend keeps a backup of it.
 */
export async function exportPlaylist(
  p: PlaylistRef & { name: string },
  confirmReplace: (path: string) => Promise<boolean>,
): Promise<Exported | null> {
  const file = fileName(p.name);
  if (!isTauri()) {
    const r = await fetch(url(`/api/playlists/${p.id}/m3u`));
    if (!r.ok) throw new Error("The playlist couldn't be exported.");
    const text = await r.text();
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([text], { type: "audio/x-mpegurl" }));
    a.download = file;
    a.click();
    URL.revokeObjectURL(a.href);
    return { path: file, written: 0, left_out: 0 };
  }
  const { save } = await import("@tauri-apps/plugin-dialog");
  let dir: string | null = null;
  try {
    dir = localStorage.getItem(LAST_DIR);
  } catch {
    /* no remembered folder */
  }
  const path = await save({
    title: `Export ${p.name}`,
    defaultPath: dir ? `${dir}\\${file}` : file,
    filters: [{ name: "Playlist (M3U)", extensions: ["m3u8", "m3u"] }],
  });
  if (!path) return null;
  const folder = folderOf(path);
  try {
    if (folder) localStorage.setItem(LAST_DIR, folder);
  } catch {
    /* remembering the folder is a nicety */
  }
  try {
    return await post<Exported>(`/api/playlists/${p.id}/export`, { path });
  } catch (e) {
    if (!(e instanceof ApiError && e.status === 409)) throw e;
    if (!(await confirmReplace(path))) return null;
    return post<Exported>(`/api/playlists/${p.id}/export`, { path, replace: true });
  }
}
