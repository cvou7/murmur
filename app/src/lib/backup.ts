// Backups of the app's data: the backup module's routes.

import { formatDateTime } from "./dates";
import { isTauri } from "@tauri-apps/api/core";
import { ApiError, del, get, post, put } from "./api";

export type BackupKind = "automatic" | "manual" | "before_restore";
export type Frequency = "daily" | "weekly" | "off";

export interface BackupSettings {
  frequency: Frequency;
  keep: number;
  copy_to: string | null;
}

export interface BackupInfo {
  name: string;
  path: string;
  size: number;
  created_at: string;
  kind: BackupKind;
  note: string | null;
  app_version: string;
  counts: { playlists: number; songs: number; rated: number; plays: number };
}

export interface BackupOverview {
  settings: BackupSettings;
  folder: string;
  backups: BackupInfo[];
  restore_pending: boolean;
  problem: string | null;
}

export const overview = () => get<BackupOverview>("/api/backup");
export const saveSettings = (s: BackupSettings) => put<BackupSettings>("/api/backup/settings", s);
export const backUpNow = (note: string) => post<BackupInfo>("/api/backup/now", { note: note.trim() || null });
export const check = (which: { name: string } | { path: string }) => post<BackupInfo>("/api/backup/check", which);
export const stageRestore = (which: { name: string } | { path: string }) =>
  post<{ staged: BackupInfo }>("/api/backup/restore", which);
export const remove = (name: string) => del(`/api/backup/files/${encodeURIComponent(name)}`);

export const KIND_LABEL: Record<BackupKind, string> = {
  automatic: "Automatic",
  manual: "By hand",
  before_restore: "Before restore",
};

/** "12 playlists · 800 songs · 300 rated · 5,000 plays". */
export function contents(c: BackupInfo["counts"]): string {
  const n = (x: number, one: string, many: string) => `${x.toLocaleString()} ${x === 1 ? one : many}`;
  return [n(c.playlists, "playlist", "playlists"), n(c.songs, "song", "songs"), `${c.rated.toLocaleString()} rated`, n(c.plays, "play", "plays")].join(" · ");
}

export function size(bytes: number): string {
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

export function when(iso: string): string {
  const d = new Date(iso);
  return isNaN(d.getTime()) ? iso : formatDateTime(d);
}

/** Picks a folder with the system's dialog. Null when cancelled or not in the app. */
export async function pickFolder(title: string): Promise<string | null> {
  if (!isTauri()) return null;
  const { open } = await import("@tauri-apps/plugin-dialog");
  const chosen = await open({ title, directory: true });
  return typeof chosen === "string" ? chosen : null;
}

/** Picks a backup file anywhere. */
export async function pickFile(): Promise<string | null> {
  if (!isTauri()) return null;
  const { open } = await import("@tauri-apps/plugin-dialog");
  const chosen = await open({ title: "Restore from a backup", filters: [{ name: "Murmur backup", extensions: ["murmur-backup", "yayue-backup"] }] });
  return typeof chosen === "string" ? chosen : null;
}

/**
 * Saves a copy of a backup where the user picks. Null when cancelled. A
 * file Murmur didn't make is replaced only after `confirmReplace` says yes.
 */
export async function saveCopy(b: BackupInfo, confirmReplace: (path: string) => Promise<boolean>): Promise<string | null> {
  if (!isTauri()) return null;
  const { save } = await import("@tauri-apps/plugin-dialog");
  const path = await save({ title: "Save a copy of this backup", defaultPath: b.name, filters: [{ name: "Murmur backup", extensions: ["murmur-backup"] }] });
  if (!path) return null;
  try {
    await post("/api/backup/export", { name: b.name, path });
  } catch (e) {
    if (!(e instanceof ApiError && e.status === 409)) throw e;
    if (!(await confirmReplace(path))) return null;
    await post("/api/backup/export", { name: b.name, path, replace: true });
  }
  return path;
}
