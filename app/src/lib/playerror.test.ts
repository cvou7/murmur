import { describe, expect, it } from "vitest";
import { friendlyError } from "./playerror";

describe("friendlyError", () => {
  it("explains a stream mpv couldn't open", () => {
    const f = friendlyError("Couldn't start “Song”: unrecognized file format. Playback stopped here instead of skipping.");
    expect(f.title).toBe("Couldn't play “Song”");
    expect(f.reason).toMatch(/playable stream/);
    expect(f.raw).toBe("unrecognized file format");
    expect(f.retry).toBe(true);
  });
  it("says when several songs in a row failed", () => {
    const f = friendlyError("Couldn't start “C”: unrecognized file format. Playback stopped after 3 songs in a row couldn't play.");
    expect(f.title).toBe("3 songs in a row couldn't play");
    expect(f.raw).toBe("unrecognized file format");
    expect(f.retry).toBe(true);
  });
  it("keeps an unknown reason under Details, and DRM without Retry", () => {
    expect(friendlyError("Couldn't start “A”: odd. Playback stopped here instead of skipping.").reason).toBe("Try again, or skip to the next song.");
    const d = friendlyError("“A” is protected by SoundCloud (DRM) and can't be played in Murmur.");
    expect(d.retry).toBe(false);
    expect(d.reason).toBeNull();
  });
  it("names a song without a title plainly, and knows a failed name lookup", () => {
    const e = friendlyError(
      "Couldn't start “this song”: <urlopen error [Errno -3] Temporary failure in name resolution>. Playback stopped here instead of skipping.",
    );
    expect(e.title).toBe("Couldn't play this song");
    expect(e.reason).toBe("Couldn't reach the site. Check the connection.");
  });
});
