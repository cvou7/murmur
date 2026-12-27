// A playlist link to import, handed from wherever it was pasted (the search
// bar) or asked for (the library panel's + menu) to the Import screen's
// Playlist link source.

class LinkIntent {
  /** The link to read; empty to just open the box, ready to paste. */
  link = $state<string>("");
  /** Goes up with each hand-over, so the same link pasted twice reads again. */
  n = $state(0);

  open(link = "") {
    this.link = link.trim();
    this.n++;
  }
}

export const linkIntent = new LinkIntent();

/** Whether pasted text is a playlist link the importer takes. Albums on
 * YouTube Music (browse/MPREb) open their page instead, as before. */
export function isPlaylistLink(text: string): boolean {
  const t = text.trim();
  if (/\s/.test(t)) return false;
  if (/^spotify:(user:[^:]+:)?(playlist|album):[A-Za-z0-9]{22}$/.test(t)) return true;
  let u: URL;
  try {
    u = new URL(/^https?:\/\//i.test(t) ? t : `https://${t}`);
  } catch {
    return false;
  }
  const host = u.hostname.toLowerCase().replace(/^(www|m)\./, "");
  const path = u.pathname;
  if (host === "youtube.com" || host === "music.youtube.com" || host === "youtu.be")
    return u.searchParams.has("list") || /^\/browse\/VL/.test(path);
  if (host === "soundcloud.com") return /^\/[^/]+\/sets\/[^/]+/.test(path);
  if (host === "open.spotify.com") return /\/(playlist|album)\/[A-Za-z0-9]{22}/.test(path);
  if (host === "music.apple.com") return /\/(playlist|album)\//.test(path);
  return false;
}
