// Music files dragged in from the computer (Explorer, a DAW's export folder).
// The window's own file drop is off ("dragDropEnabled": false, see drag.svelte.ts),
// so the page only gets the files' contents. On Windows the desktop shell
// (src-tauri/src/drop.rs) can turn the dropped files into their real paths,
// and the songs are added where those files are: nothing is copied. Where
// there are no paths, the backend copies the bytes into the library's
// Dropped folder instead; the original is untouched either way.

import { isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { post, postBytes } from "./api";

/** The formats the library plays (the backend checks too). */
const MUSIC = /\.(mp3|flac|wav|ogg|opus|m4a)$/i;

/** Whether a drag over the window carries files (not songs from a list). */
export function carriesFiles(e: DragEvent): boolean {
  return e.dataTransfer?.types.includes("Files") ?? false;
}

export function musicFiles(files: Iterable<File>): File[] {
  return [...files].filter((f) => MUSIC.test(f.name));
}

export interface Imported {
  ids: number[];
  /** Files that weren't music, or that the backend refused. */
  skipped: number;
  /** The first reason a file was refused. */
  error?: string;
}

/** The files' real paths, when the desktop shell can give them (Windows). */
export async function dropPaths(files: File[]): Promise<string[] | null> {
  const wv = (window as unknown as { chrome?: { webview?: { postMessageWithAdditionalObjects?: (m: string, o: File[]) => void } } })
    .chrome?.webview;
  if (!isTauri() || !wv?.postMessageWithAdditionalObjects || !files.length) return null;
  const id = `drop-${Date.now()}-${Math.random().toString(36).slice(2)}`;
  return new Promise((resolve) => {
    let un: (() => void) | undefined;
    const done = (paths: string[] | null) => {
      clearTimeout(timer);
      un?.();
      resolve(paths);
    };
    const timer = setTimeout(() => done(null), 3000);
    listen<{ id: string; paths: string[] }>("dropped-paths", (e) => {
      if (e.payload.id === id) done(e.payload.paths.length === files.length ? e.payload.paths : null);
    })
      .then((f) => {
        un = f;
        wv.postMessageWithAdditionalObjects!(id, files);
      })
      .catch(() => done(null));
  });
}

/** Adds dropped files: where they are if their paths are known, else copied in. */
export async function importFiles(files: File[]): Promise<Imported> {
  const paths = await dropPaths(files);
  if (paths) {
    try {
      const r = await post<{ track_ids: number[]; skipped: number }>("/api/library/add-paths", { paths });
      return { ids: r.track_ids, skipped: r.skipped };
    } catch (e) {
      return { ids: [], skipped: files.length, error: e instanceof Error ? e.message : String(e) };
    }
  }
  return uploadFiles(files);
}

/** Sends the files one by one; the ones that fail don't stop the rest. */
async function uploadFiles(files: File[]): Promise<Imported> {
  const music = musicFiles(files);
  const out: Imported = { ids: [], skipped: files.length - music.length };
  for (const f of music) {
    try {
      const r = await postFile(f);
      out.ids.push(r.track_id);
    } catch (e) {
      out.skipped++;
      out.error ??= e instanceof Error ? e.message : String(e);
    }
  }
  return out;
}

function postFile(f: File): Promise<{ track_id: number }> {
  return postBytes<{ track_id: number }>(`/api/library/import?name=${encodeURIComponent(f.name)}`, f);
}

/** What to tell after a drop. */
export function importedMessage(r: Imported, into?: string): string {
  const n = r.ids.length;
  const base = n
    ? into
      ? `Added ${n === 1 ? "1 file" : `${n} files`} to ${into}.`
      : n === 1
        ? "Added 1 file to your library."
        : `Added ${n} files to your library.`
    : (r.error ?? "None of those were music files.");
  return n && r.skipped ? `${base} ${r.skipped} skipped.` : base;
}
