import { describe, expect, it } from "vitest";
import { fileName, summary, unavailableNote } from "./murmurplaylist";
import { contents, size } from "./backup";

describe("Murmur playlist files", () => {
  it("names the file after the playlist, safe for Windows", () => {
    expect(fileName("Night: drive?")).toBe("Night drive.murmur-playlist");
    expect(fileName("...")).toBe("Playlist.murmur-playlist");
  });

  it("says what comes back and how", () => {
    const t = { playlists: 1, folders: 0, songs: 6, library: 1, stream: 3, unavailable: 2, were_downloaded: 1 };
    expect(summary(t)).toBe("1 song is already in your library, 3 come back streaming, 2 local-only files can't come back.");
    expect(summary({ ...t, library: 4, stream: 1, unavailable: 0 })).toBe("4 songs are already in your library, 1 comes back streaming.");
  });

  it("marks songs that couldn't come back with their file name", () => {
    expect(unavailableNote("demo take 3.flac")).toBe("Couldn't import: local-only file (demo take 3.flac)");
    expect(unavailableNote(null)).toBe("Couldn't import: local-only file");
  });
});

describe("backups", () => {
  it("says what's in a backup and how big it is", () => {
    expect(contents({ playlists: 1, songs: 2740, rated: 1043, plays: 1 })).toBe("1 playlist · 2,740 songs · 1,043 rated · 1 play");
    expect(size(300)).toBe("1 KB");
    expect(size(5 * 1024 * 1024)).toBe("5.0 MB");
  });
});
