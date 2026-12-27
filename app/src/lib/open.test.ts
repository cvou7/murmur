import { describe, expect, it } from "vitest";
import { openItem, siteOf } from "./open";

describe("opening a song's own page", () => {
  it("names the site of YouTube and SoundCloud links only", () => {
    expect(siteOf("https://music.youtube.com/watch?v=dQw4w9WgXcQ")).toBe("YouTube");
    expect(siteOf("https://youtu.be/dQw4w9WgXcQ")).toBe("YouTube");
    expect(siteOf("https://soundcloud.com/artist/song")).toBe("SoundCloud");
    expect(siteOf("http://youtube.com/watch?v=x")).toBeNull();
    expect(siteOf("https://youtube.com.evil.example/x")).toBeNull();
    expect(siteOf("file:///C:/song.flac")).toBeNull();
    expect(siteOf(null)).toBeNull();
  });

  it("offers a menu item only for those links", () => {
    expect(openItem("https://soundcloud.com/a/b")?.label).toBe("Open on SoundCloud");
    expect(openItem("C:/music/a.flac")).toBeNull();
  });
});

describe("song art in lists", () => {
  it("asks the backend for SoundCloud songs that came without art", async () => {
    const { songArt } = await import("./api");
    expect(songArt({ cover_url: "https://i.ytimg.com/a.jpg", url: "https://music.youtube.com/watch?v=x" })).toBe("https://i.ytimg.com/a.jpg");
    // No saved art: a YouTube video's own thumbnail.
    expect(songArt({ cover_url: null, url: "https://music.youtube.com/watch?v=dQw4w9WgXcQ" })).toBe(
      "https://i.ytimg.com/vi/dQw4w9WgXcQ/mqdefault.jpg",
    );
    expect(songArt({ cover_url: null, url: "https://youtu.be/dQw4w9WgXcQ" })).toBe("https://i.ytimg.com/vi/dQw4w9WgXcQ/mqdefault.jpg");
    expect(songArt({ cover_url: null, url: "https://www.youtube.com/watch?v=bad" })).toBeNull();
    expect(songArt({ cover_url: null, url: "https://soundcloud.com/a/b" })).toContain(
      `/api/search/cover?url=${encodeURIComponent("https://soundcloud.com/a/b")}`,
    );
    expect(songArt({ cover_url: null, url: "https://music.youtube.com/watch?v=x" })).toBeNull();
  });
});
