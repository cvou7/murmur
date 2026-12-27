import { describe, expect, it } from "vitest";
import { isPlaylistLink } from "./linkintent.svelte";

describe("playlist links pasted in search", () => {
  it("knows the four sites' playlist and album links", () => {
    for (const l of [
      "https://open.spotify.com/playlist/37i9dQZF1DX0XUsuxWHRQd?si=abc",
      "https://open.spotify.com/intl-de/album/4eLPsYPBmXABThSJ821sqY",
      "spotify:playlist:37i9dQZF1DX0XUsuxWHRQd",
      "https://music.apple.com/us/playlist/todays-hits/pl.f4d106fed2bd41149aaacabb233eb5eb",
      "music.apple.com/us/album/damn/1440881047",
      "https://www.youtube.com/playlist?list=PLx0sYbCqOb8TBPRdmBHs5Iftvv9TPboYG",
      "https://music.youtube.com/playlist?list=OLAK5uy_kqvVuY5Fxo_x5xF_1n6OUsDylG8mN3tIk",
      "https://soundcloud.com/xspacekidx/sets/underground-rap-radio",
    ])
      expect(isPlaylistLink(l), l).toBe(true);
  });

  it("leaves songs, artists, albums pages and words to search", () => {
    for (const l of [
      "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
      "https://soundcloud.com/lucybedroque",
      "https://soundcloud.com/a/song",
      "https://music.youtube.com/browse/MPREb_abcdefghijk",
      "https://open.spotify.com/track/4eLPsYPBmXABThSJ821sqY",
      "lucy bedroque",
    ])
      expect(isPlaylistLink(l), l).toBe(false);
  });
});
