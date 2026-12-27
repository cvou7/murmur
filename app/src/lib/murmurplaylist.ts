// The Murmur playlist format: a playlist or a folder as a file
// that keeps streaming links, order and download status. Export asks where
// with the save dialog and the backend writes the file; import reads a file
// the user picks, shows a review, then brings it in.

import { isTauri } from "@tauri-apps/api/core";
import { ApiError, post, url } from "./api";
import { fileName as m3uName, folderOf } from "./m3u";
import type { Track } from "./types";

const LAST_DIR = "strata.exportDir";
export const EXTENSION = "murmur-playlist";

export type What = { kind: "playlist" | "folder"; id: number; name: string };

/** A name made safe as a Windows file name, with the format's extension. */
export function fileName(name: string): string {
  return m3uName(name).replace(/\.m3u8$/, `.${EXTENSION}`);
}

function base(w: What): string {
  return w.kind === "folder" ? `/api/playlists/folders/${w.id}` : `/api/playlists/${w.id}`;
}

/** The line under a song that couldn't come back. */
export function unavailableNote(file: string | null | undefined): string {
  return `Couldn't import: local-only file${file ? ` (${file})` : ""}`;
}

/**
 * Asks where to save and exports. Null when cancelled. A file Murmur didn't
 * make is replaced only after `confirmReplace` says yes.
 */
export async function exportMurmur(w: What, confirmReplace: (path: string) => Promise<boolean>): Promise<string | null> {
  const file = fileName(w.name);
  if (!isTauri()) {
    const r = await fetch(url(`${base(w)}/murmur`));
    if (!r.ok) throw new Error("It couldn't be exported.");
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([await r.text()], { type: "application/json" }));
    a.download = file;
    a.click();
    URL.revokeObjectURL(a.href);
    return file;
  }
  const { save } = await import("@tauri-apps/plugin-dialog");
  let dir: string | null = null;
  try {
    dir = localStorage.getItem(LAST_DIR);
  } catch {
    /* no remembered folder */
  }
  const path = await save({
    title: `Export ${w.name}`,
    defaultPath: dir ? `${dir}\\${file}` : file,
    filters: [{ name: "Murmur playlist", extensions: [EXTENSION] }],
  });
  if (!path) return null;
  const folder = folderOf(path);
  try {
    if (folder) localStorage.setItem(LAST_DIR, folder);
  } catch {
    /* a nicety */
  }
  try {
    await post(`${base(w)}/export-murmur`, { path });
  } catch (e) {
    if (!(e instanceof ApiError && e.status === 409)) throw e;
    if (!(await confirmReplace(path))) return null;
    await post(`${base(w)}/export-murmur`, { path, replace: true });
  }
  return path;
}

export type Outcome = "library" | "stream" | "unavailable";

export interface Totals {
  playlists: number;
  folders: number;
  songs: number;
  library: number;
  stream: number;
  unavailable: number;
  were_downloaded: number;
}

export interface Preview {
  kind: "playlist" | "folder";
  name: string;
  exported_at: string;
  playlists: {
    name: string;
    path: string[];
    songs: { title: string; artist: string | null; outcome: Outcome; downloaded: boolean; file_name: string | null }[];
  }[];
  totals: Totals;
}

export interface Imported {
  playlist_ids: number[];
  folder_ids: number[];
  /** Songs new to the library, streaming: the download question is asked for them. */
  new_tracks: Track[];
  totals: Totals;
}

/** Picks a file with the system's dialog. Null when cancelled or not in the app. */
export async function pickFile(): Promise<string | null> {
  if (!isTauri()) return null;
  const { open } = await import("@tauri-apps/plugin-dialog");
  const chosen = await open({ title: "Open a Murmur playlist", filters: [{ name: "Murmur playlist", extensions: [EXTENSION, "yayue-playlist"] }] });
  return typeof chosen === "string" ? chosen : null;
}

export const preview = (path: string) => post<Preview>("/api/playlists/murmur/preview", { path });
export const runImport = (path: string) => post<Imported>("/api/playlists/murmur/import", { path });

/** "12 songs come back as they were, 3 stream, 1 can't come back". */
export function summary(t: Totals): string {
  const n = (x: number, one: string, many: string) => `${x.toLocaleString()} ${x === 1 ? one : many}`;
  const parts = [`${n(t.library, "song is", "songs are")} already in your library`];
  if (t.stream) parts.push(`${n(t.stream, "comes", "come")} back streaming`);
  if (t.unavailable) parts.push(`${n(t.unavailable, "local-only file", "local-only files")} can't come back`);
  return parts.join(", ") + ".";
}
