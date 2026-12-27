// The installed app only loads pictures from the places its content security
// policy names. Development never applies it, so a missing host shows up only
// as blank covers in a build.

import { describe, expect, it } from "vitest";
import conf from "../../src-tauri/tauri.conf.json";

const allowed: string[] = conf.app.security.csp
  .split(";")
  .map((d: string) => d.trim().split(/\s+/))
  .find((d: string[]) => d[0] === "img-src")!
  .slice(1);

function loads(url: string): boolean {
  const { host } = new URL(url);
  return allowed.some((a) => {
    if (!a.startsWith("https://")) return false;
    const want = a.slice("https://".length);
    return want.startsWith("*.") ? host.endsWith(want.slice(1)) : host === want;
  });
}

describe("the installed app's picture hosts", () => {
  it.each([
    "https://i.ytimg.com/vi/x/hqdefault.jpg",
    "https://lh3.googleusercontent.com/a",
    "https://yt3.ggpht.com/a",
    "https://i1.sndcdn.com/a.jpg",
    // Look up metadata's covers: Apple, Deezer, the Cover Art Archive (which
    // sends the picture from archive.org).
    "https://is1-ssl.mzstatic.com/image/thumb/a.jpg",
    "https://cdn-images.dzcdn.net/images/cover/a.jpg",
    "https://coverartarchive.org/release/x/front-500",
    "https://ia800.us.archive.org/1/items/a.jpg",
    // Playlist import from Spotify.
    "https://i.scdn.co/image/a",
    "https://image-cdn-ak.spotifycdn.com/image/a",
  ])("includes %s", (url) => expect(loads(url)).toBe(true));
});
