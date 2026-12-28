import assert from "node:assert/strict";
import { test } from "node:test";
import "../shared/links.js";

const { parse } = globalThis.MurmurLinks;
const is = (input, kind, url, id) => {
  const got = parse(input);
  assert.equal(got?.kind, kind, input);
  assert.equal(got?.url, url, input);
  if (id !== undefined) assert.equal(got.id, id, input);
};

test("songs, with tracking left out", () => {
  const yt = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
  for (const u of [
    "https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PL1&index=2",
    "https://m.youtube.com/watch?v=dQw4w9WgXcQ",
    "https://youtu.be/dQw4w9WgXcQ?si=abc",
    "https://www.youtube.com/shorts/dQw4w9WgXcQ",
    "https://www.youtube.com/redirect?q=https%3A%2F%2Fyoutu.be%2FdQw4w9WgXcQ",
  ])
    is(u, "song", yt);
  is("https://music.youtube.com/watch?v=dQw4w9WgXcQ&si=x", "song", "https://music.youtube.com/watch?v=dQw4w9WgXcQ");
  is("https://soundcloud.com/Forss/Flickermood?si=1", "song", "https://soundcloud.com/forss/flickermood");
  is("https://soundcloud.com/a/b/s-AbC1", "song", "https://soundcloud.com/a/b/s-AbC1");
  is("https://on.soundcloud.com/AbC12", "song", "https://on.soundcloud.com/AbC12");
});

test("artists and albums", () => {
  const uc = "UCuAXFkgsw1L7xaCfnd5JJOw";
  is(`https://music.youtube.com/channel/${uc}`, "artist", `https://music.youtube.com/channel/${uc}`, uc);
  is("https://www.youtube.com/@RickAstleyYT/videos", "artist", "https://www.youtube.com/@RickAstleyYT", null);
  is("https://music.youtube.com/browse/MPREb_abcdef123", "release", "https://music.youtube.com/browse/MPREb_abcdef123", "MPREb_abcdef123");
  is("https://soundcloud.com/Forss", "artist", "https://soundcloud.com/forss", "forss");
  is("https://soundcloud.com/forss/tracks", "artist", "https://soundcloud.com/forss", "forss");
  is("https://soundcloud.com/forss/sets/Soulhack", "release", "https://soundcloud.com/forss/sets/soulhack", "forss/sets/soulhack");
});

test("everything else is nothing", () => {
  for (const u of [
    "",
    "not a link",
    "javascript:alert(1)",
    "https://example.com/watch?v=dQw4w9WgXcQ",
    "https://youtube.com.evil.example/watch?v=dQw4w9WgXcQ",
    "https://www.youtube.com/",
    "https://www.youtube.com/watch?v=short",
    "https://www.youtube.com/playlist?list=PL123",
    "https://www.youtube.com/%E0%A4%A",
    "https://soundcloud.com/discover",
    "https://soundcloud.com/you/library",
    "https://soundcloud.com/a/b/c",
    "https://user:pw@soundcloud.com/a/b",
  ])
    assert.equal(parse(u), null, u);
});
