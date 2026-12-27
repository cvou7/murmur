import { describe, expect, it } from "vitest";
import { soundcloudOwner } from "./pages";

describe("soundcloudOwner", () => {
  it("reads the uploader from a song link", () => {
    expect(soundcloudOwner("https://soundcloud.com/KennyMason/some-song")).toEqual({ site: "soundcloud", id: "kennymason" });
    expect(soundcloudOwner("https://soundcloud.com/a/sets/b?x=1")).toEqual({ site: "soundcloud", id: "a" });
  });
  it("is null for other links", () => {
    expect(soundcloudOwner("https://www.youtube.com/watch?v=x")).toBeNull();
    expect(soundcloudOwner("https://soundcloud.com/kennymason")).toBeNull();
  });
});

import { soundcloudSong } from "./pages";
describe("soundcloudSong", () => {
  it("reads a song page's key", () => {
    expect(soundcloudSong("https://soundcloud.com/KennyMason/Ghost?si=1")).toEqual({ site: "soundcloud", id: "kennymason/ghost" });
  });
  it("is null for sets, tabs, profiles and other sites", () => {
    expect(soundcloudSong("https://soundcloud.com/a/sets/b")).toBeNull();
    expect(soundcloudSong("https://soundcloud.com/a/albums")).toBeNull();
    expect(soundcloudSong("https://soundcloud.com/a")).toBeNull();
    expect(soundcloudSong("https://youtube.com/watch?v=x")).toBeNull();
  });
});
