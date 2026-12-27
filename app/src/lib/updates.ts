// The app's version and in-app updates, from the desktop shell. A build that
// wasn't given an update key says updates are off, and nothing shows.

import { invoke, isTauri } from "@tauri-apps/api/core";

export interface AppInfo {
  version: string;
  updates: boolean;
}

/** Null in a plain browser (UI development), where there's no shell. */
export async function appInfo(): Promise<AppInfo | null> {
  return isTauri() ? invoke<AppInfo>("app_info") : null;
}

/** The newer version's number, or null when this is the latest. */
export const checkForUpdate = () => invoke<string | null>("update_check");

/** Installs it and opens Murmur again. Playback stops. */
export const installUpdate = () => invoke<void>("update_install");
