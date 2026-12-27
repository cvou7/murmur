import { describe, expect, it } from "vitest";
import { toApiError } from "./api";
import { friendlyError } from "./playerror";
import { plainError, rawOf } from "./plainerror";

describe("plainError", () => {
  it.each([
    ["Mpv: mpv didn't answer in time", /audio player|took too long|reach the site/],
    ["Mpv: mpv isn't running", /audio player stopped/],
    ["mpv: property unavailable", /./],
    ["ERROR: [youtube] abc: Sign in to confirm you're not a bot", /turned the request away/],
    ["Database error: database is locked", /library/],
    ["Couldn't write it: No space left on device (os error 28)", /disk is full/],
    ["error sending request for url (https://x)", /Couldn't reach the site/],
    ["Running yt-dlp", /update yt-dlp/],
  ])("says %s plainly", (raw, said) => {
    const e = plainError(raw);
    expect(e.text).toMatch(said);
    expect(e.raw).toBe(raw);
    expect(rawOf(e.text)).toBe(raw);
  });

  it.each([
    "Murmur's backend isn't answering.",
    "“A” is protected by SoundCloud (DRM) and can't be played in Murmur.",
    "Couldn't reach YouTube Music. Check your internet connection or VPN, then search again.",
    "yt-dlp was not found (looked for `yt-dlp`). Install it or set its path in the config file.",
    "Error: This page is already on SoundCloud.",
  ])("leaves Murmur's own sentence alone: %s", (s) => {
    expect(plainError(s)).toEqual({ text: s, raw: null });
  });

  it("keeps what the backend said beside the plain words", () => {
    const e = toApiError(500, { error: "mpv: mpv stopped" });
    expect(e.message).toMatch(/audio player stopped/);
    expect(e.raw).toBe("Mpv: mpv stopped");
  });

  it("puts a raw player line under the card's Details", () => {
    const f = friendlyError("Mpv: mpv exited right after starting (exit status: 1). Try running `mpv --version` to check the install.");
    expect(f.title).toBe("Couldn't play this song");
    expect(f.reason).toMatch(/audio player stopped/);
    expect(f.raw).toMatch(/^Mpv:/);
  });
});
