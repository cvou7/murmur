import { afterEach, describe, expect, it, vi } from "vitest";
import { getRelease } from "./albumsongs";
import { post } from "./api";

const video = { url: "https://music.youtube.com/watch?v=video000000", source_id: "video000000", duration: 200 };
const song = { url: "https://music.youtube.com/watch?v=song0000000", source_id: "song0000000", duration: 180 };

afterEach(() => vi.unstubAllGlobals());

describe("adding while an album's music videos are being swapped", () => {
  it("waits and sends the song, while playing sends what's shown", async () => {
    let done!: (r: unknown) => void;
    const get = vi.fn((path: string) =>
      path.endsWith("&quick=true")
        ? Promise.resolve({ tracks: [video], videos_pending: true })
        : new Promise((r) => (done = r)),
    );
    const sent: [string, unknown][] = [];
    vi.stubGlobal("fetch", async (path: string, init: { body: string }) => {
      sent.push([path, JSON.parse(init.body)]);
      return new Response("{}");
    });

    await getRelease(get as never, "site=youtube&id=a", true);
    const adding = post("/api/tracks", { url: video.url, source_id: video.source_id, title: "x" });
    await post("/api/playback/queue", { url: video.url });
    expect(sent).toEqual([["/api/playback/queue", { url: video.url }]]);

    done({ tracks: [song] });
    await adding;
    expect(sent[1]).toEqual(["/api/tracks", { url: song.url, source_id: song.source_id, title: "x" }]);
  });
});
