// Opening a song's, artist's or album's own page on YouTube or SoundCloud in
// the browser. The desktop app only opens links to those two sites (its
// open_page command checks again); a plain browser opens a new tab.

import { invoke, isTauri } from "@tauri-apps/api/core";
import type { MenuItem } from "../components/RowMenu.svelte";

/** "YouTube" or "SoundCloud" for a link to either site; null for anything else. */
export function siteOf(url: string | null | undefined): "YouTube" | "SoundCloud" | null {
  if (!url) return null;
  let u: URL;
  try {
    u = new URL(url);
  } catch {
    return null;
  }
  if (u.protocol !== "https:") return null;
  const host = u.hostname.toLowerCase();
  if (host === "youtu.be" || host === "youtube.com" || host.endsWith(".youtube.com")) return "YouTube";
  if (host === "soundcloud.com" || host.endsWith(".soundcloud.com")) return "SoundCloud";
  return null;
}

/** Last.fm's page where you allow Murmur. Only that page opens (the desktop app checks again). */
export async function openLastfm(url: string): Promise<void> {
  let u: URL;
  try {
    u = new URL(url);
  } catch {
    return;
  }
  if (u.protocol !== "https:" || u.hostname !== "www.last.fm" || !u.pathname.startsWith("/api/auth")) return;
  if (isTauri()) await invoke("open_page", { url });
  else window.open(url, "_blank", "noopener");
}

export async function openPage(url: string): Promise<void> {
  if (!siteOf(url)) return;
  if (isTauri()) await invoke("open_page", { url });
  else window.open(url, "_blank", "noopener");
}

/** The "Open on YouTube" menu item for a link, or null when it has none. */
export function openItem(url: string | null | undefined, onError?: (e: unknown) => void): MenuItem | null {
  const site = siteOf(url);
  if (!site || !url) return null;
  return { label: `Open on ${site}`, run: () => void openPage(url).catch((e) => onError?.(e)) };
}

/** The "Copy link" menu item for a song's page on YouTube or SoundCloud, or
 * null when it has none. `say` shows how it went. */
export function copyLinkItem(url: string | null | undefined, say: (text: string) => void): MenuItem | null {
  if (!siteOf(url) || !url) return null;
  return {
    label: "Copy link",
    run: () =>
      void navigator.clipboard.writeText(url).then(
        () => say("Link copied"),
        () => say("Couldn't copy the link."),
      ),
  };
}

/** An artist's link: any plain https web page, never a file or a program. */
export async function openLink(url: string): Promise<void> {
  let u: URL;
  try {
    u = new URL(url);
  } catch {
    return;
  }
  if (u.protocol !== "https:" || u.username || u.password || u.port) return;
  if (isTauri()) await invoke("open_link", { url });
  else window.open(url, "_blank", "noopener");
}
