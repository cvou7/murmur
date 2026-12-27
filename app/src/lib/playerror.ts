// Turns the player's raw failure line into something readable
// : what happened, a short why, and the raw text kept for
// "Details". The backend says "Couldn't start “Song”: <mpv's reason>. Playback
// stopped here instead of skipping." (or "…stopped after 3 songs in a row
// couldn't play."); DRM and other messages pass through.

import { plainError } from "./plainerror";

export interface FriendlyError {
  /** "Couldn't play “Song”". */
  title: string;
  /** Plain-language reason, or null when there's nothing more to say. */
  reason: string | null;
  /** What the player said, word for word. */
  raw: string;
  /** Worth offering Retry: a flaky stream, not a protected song. */
  retry: boolean;
}

const REASONS: readonly [RegExp, string][] = [
  [/unrecognized file format|unsupported|demuxer|failed to recognize/i, "The site didn't give Murmur a playable stream this time. It's usually brief; trying again often works."],
  [/age.?restricted|confirm your age/i, "It's age-restricted on YouTube, and Murmur found no exact copy elsewhere."],
  [/403|forbidden|sign in|bot|confirm you/i, "The site turned the request away (it may think it's a bot). A VPN can cause this."],
  [/404|not found|unavailable|private|removed|deleted/i, "The song seems to be gone or unavailable on the site. Skip it, or search for another copy."],
  [/network|timed? ?out|connection|resolve|name resolution|getaddrinfo|unreachable/i, "Couldn't reach the site. Check the connection."],
  [/no such file|cannot open|can't open|does not exist/i, "The file can't be opened. It may have been moved or deleted, so check it's still there."],
  [/audio output|audio device|\bao\b/i, "The audio output couldn't be opened. Check the output device in Settings."],
];

export function friendlyError(raw: string): FriendlyError {
  const text = raw.trim();
  if (/DRM/.test(text) && !plainError(text).raw) return { title: text, reason: null, raw: text, retry: false };
  const many = text.match(/^Couldn't start “.*”: ([\s\S]*?)\.? Playback stopped after (\d+) songs in a row couldn't play\.?$/);
  if (many)
    return {
      title: `${many[2]} songs in a row couldn't play`,
      reason: "Playback stopped. The trouble is probably your connection, a VPN or the site itself.",
      raw: many[1],
      retry: true,
    };
  const m = text.match(/^Couldn't start “(.*)”: ([\s\S]*?)\.? Playback stopped here instead of skipping\.?$/);
  if (!m) {
    const said = plainError(text);
    if (!said.raw) return { title: text, reason: null, raw: text, retry: true };
    return { title: "Couldn't play this song", reason: said.text, raw: text, retry: !/DRM/.test(text) };
  }
  const why = m[2];
  const reason = REASONS.find(([re]) => re.test(why))?.[1] ?? "Try again, or skip to the next song.";
  // The player says "this song" when it has no title for it: no quotes then.
  const name = m[1] === "this song" ? m[1] : `“${m[1]}”`;
  return { title: `Couldn't play ${name}`, reason, raw: why, retry: true };
}
