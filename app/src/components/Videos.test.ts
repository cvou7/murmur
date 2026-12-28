// "Watch video" in the full view.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import Shell from "./Shell.svelte";
import { View } from "../lib/view.svelte";

const ITEM = { uid: 1, kind: "track", track_id: 7, title: "A song", artist: "Someone", duration: 200, cover_url: null };
const STATE = {
  current: ITEM,
  index: 0,
  position: 12,
  duration: 200,
  playing: true,
  loading: false,
  starting: false,
  volume: 50,
  muted: false,
  shuffle: false,
  repeat: "off",
  has_next: false,
  queue_length: 1,
  queue_version: 1,
  error: null,
  queue: [ITEM],
};

const TRACK = { id: 7, file_path: "a.opus", file_missing: false, title: "A song", artist: "Someone", album: null, duration: 200, source_url: null, source_id: null, cover_url: null };

class FakeEventSource {
  static CLOSED = 2;
  readyState = 1;
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  addEventListener() {}
  close() {}
}

let calls: string[] = [];
let againId: string | null = null;
let suggested: { video_id: string; title: string; channel: string; duration: number }[] = [];
let videoId: string | null = "vvvvvvvvvvv";
let segments: { from: number; to: number; shift: number }[] = [];

beforeEach(() => {
  localStorage.clear();
  calls = [];
  videoId = "vvvvvvvvvvv";
  segments = [];
  againId = null;
  suggested = [];
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  Element.prototype.scrollTo = function () {};
  HTMLMediaElement.prototype.pause = function () {};
  HTMLMediaElement.prototype.play = async function () {};
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL) => {
      const u = String(input);
      calls.push(u.replace(/^.*?\/api/, "/api"));
      const body = u.includes("/api/playback/state")
        ? STATE
        : u.endsWith("/api/tracks/7")
          ? TRACK
        : u.includes("/api/videos/find")
          ? { video_id: videoId }
        : u.includes("/api/videos/suggest")
          ? { videos: suggested }
        : u.includes("/api/videos/again")
          ? { video_id: againId }
        : u.includes("/api/videos/pick")
          ? { video_id: "ppppppppppp", picked: true }
          : u.includes("/api/videos/open")
            ? { token: "t", video: "/api/videos/stream/t/video", audio: "/api/videos/stream/t/audio" }
          : u.includes("/api/videos/timing")
            ? { segments }
            : u.includes("/api/playback/waveform")
              ? { status: "computing" }
              : u.includes("/api/playback/")
                ? {}
                : { tracks: [], total: 0 };
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function open(modules = ["playback", "videos"]) {
  const view = new View();
  view.setFullScreen(true);
  render(Shell, { view, modules });
  return view;
}

const asked = (path: string) => calls.filter((c) => c === path).length;
const videoButton = () => screen.queryByRole("button", { name: "Music video" });
/** Opens the Video button's menu and picks a way. */
async function pick(name: string) {
  await fireEvent.click(await screen.findByRole("button", { name: "Music video" }, { timeout: 3000 }));
  await fireEvent.click(await screen.findByRole("menuitemradio", { name }));
}

describe("music videos in the full view", () => {
  it("pauses the song for the video and plays it on afterwards", async () => {
    open();
    await screen.findByRole("button", { name: "Music video" }, { timeout: 3000 });
    expect(asked("/api/videos/open")).toBe(0);
    await pick("In the cover's place");
    await waitFor(() => expect(document.querySelector("video")).toBeTruthy());
    const video = document.querySelector("video")!;
    // The song plays on while it loads, and hands over once it's playing.
    expect(asked("/api/playback/pause")).toBe(0);
    await fireEvent(video, new Event("playing"));
    await waitFor(() => expect(asked("/api/playback/pause")).toBe(1));
    const audio = document.querySelector("audio")!;
    expect(video.getAttribute("src")).toContain("/api/videos/stream/t/video");
    expect(video.muted).toBe(true);
    // The player's volume, on mpv's curve.
    expect(audio.volume).toBeCloseTo(0.125);
    // Filling the screen is the same video, not opened again.
    await pick("Whole screen");
    expect(document.querySelector("video")).toBe(video);

    await fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(document.querySelector("video")).toBeNull());
    expect(asked("/api/playback/toggle")).toBe(1);
    // Esc closed the video only, not the full view.
    expect(screen.getByRole("region", { name: "Full screen" })).toBeTruthy();
    expect(videoButton()).toBeTruthy();
  });

  it("gives the seek bar and the play button to the video while it's on screen", async () => {
    open();
    await pick("In the cover's place");
    await waitFor(() => expect(document.querySelector(".screen video")).toBeTruthy());
    const video = document.querySelector<HTMLVideoElement>(".screen video")!;
    Object.defineProperty(video, "duration", { value: 260 });
    Object.defineProperty(video, "paused", { value: false, writable: true });
    await fireEvent(video, new Event("durationchange"));
    await fireEvent(video, new Event("playing"));
    await waitFor(() => expect(asked("/api/playback/pause")).toBe(1));
    const bar = () => screen.getByRole("slider", { name: "Seek" });
    await waitFor(() => expect(bar().getAttribute("aria-valuemax")).toBe("260"));
    // The bar over the video is only for the whole screen: here it'd be a second one.
    expect(screen.queryByRole("slider", { name: "Video position" })).toBeNull();
    const toggled = asked("/api/playback/toggle");
    const pause = vi.spyOn(video, "pause");
    await fireEvent.click(screen.getByRole("button", { name: "Pause" }));
    expect(pause).toHaveBeenCalled();
    expect(asked("/api/playback/toggle")).toBe(toggled);
    // Back to the song, the bar is the song's again.
    await pick("Off (cover)");
    await waitFor(() => expect(bar().getAttribute("aria-valuemax")).toBe("200"));
  });

  it("keeps the names to the edges of a picture narrower than a wide screen", async () => {
    open();
    await pick("In the cover's place");
    await waitFor(() => expect(document.querySelector(".screen video")).toBeTruthy());
    const video = document.querySelector<HTMLVideoElement>(".screen video")!;
    Object.defineProperty(video, "videoWidth", { value: 1440 });
    Object.defineProperty(video, "videoHeight", { value: 1080 });
    await fireEvent(video, new Event("loadedmetadata"));
    await fireEvent(video, new Event("playing"));
    const names = () => document.querySelector<HTMLElement>(".watching .names");
    await waitFor(() => expect(Number(names()?.style.getPropertyValue("--ratio"))).toBeCloseTo(4 / 3));
  });

  it("takes over at the song's moment, and gives it back where the video got to", async () => {
    segments = [{ from: 0, to: 200, shift: 5 }];
    open();
    await pick("In the cover's place");
    await waitFor(() => expect(document.querySelector("video")).toBeTruthy());
    const video = document.querySelector("video")!;
    const audio = document.querySelector("audio")!;
    const play = vi.spyOn(video, "play");
    for (const el of [video, audio]) Object.defineProperty(el, "readyState", { value: 4 });
    // Set a moment ahead of the song (12 s, the video 5 s later), then started.
    await waitFor(() => expect(video.currentTime).toBeGreaterThanOrEqual(18));
    expect(play).not.toHaveBeenCalled();
    await waitFor(() => expect(play).toHaveBeenCalled(), { timeout: 3000 });
    await fireEvent(video, new Event("playing"));
    await waitFor(() => expect(asked("/api/playback/pause")).toBe(1));
    video.currentTime = 65;
    await fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(asked("/api/playback/toggle")).toBe(1));
    expect(asked("/api/playback/seek")).toBe(1);
    expect(document.querySelector("video")).toBeNull();
  });

  it("keeps the song playing in immersive, and says when the video can't be lined up", async () => {
    open();
    await pick("Behind the lyrics");
    await screen.findByText("This video can't be lined up with the song", {}, { timeout: 3000 });
    const video = document.querySelector("video")!;
    expect(video.muted).toBe(true);
    expect(document.querySelector("audio")).toBeNull();
    expect(asked("/api/playback/pause")).toBe(0);
    await pick("Off (cover)");
    expect(document.querySelector("video")).toBeNull();
  });

  it("runs the muted picture at the song's speed behind the lyrics", async () => {
    Object.assign(STATE, { speed: 1.25 });
    try {
      open();
      await pick("Behind the lyrics");
      await waitFor(() => expect(document.querySelector("video")?.playbackRate).toBe(1.25), { timeout: 3000 });
    } finally {
      delete (STATE as { speed?: number }).speed;
    }
  });

  it("has the song's menu", async () => {
    open();
    await fireEvent.click(await screen.findByRole("button", { name: "More for this song" }));
    await screen.findByRole("menuitemcheckbox", { name: /Stop after this song/ });
    expect(screen.getByRole("menuitem", { name: /Play next/ })).toBeTruthy();
  });

  it("offers nothing for a song with no video", async () => {
    videoId = null;
    open();
    await waitFor(() => expect(asked("/api/videos/find")).toBe(1), { timeout: 3000 });
    expect(videoButton()).toBeNull();
  });

  it("leaves no trace and asks nothing when the module is off", async () => {
    open(["playback"]);
    await screen.findByRole("region", { name: "Full screen" });
    await new Promise((r) => setTimeout(r, 1000));
    expect(asked("/api/videos/find")).toBe(0);
    expect(videoButton()).toBeNull();
  });
});

describe("choosing the video", () => {
  const cover = () => document.querySelector<HTMLElement>(".full .song")!;

  it("takes a pasted link when none was found, and then offers to watch it", async () => {
    videoId = null;
    open();
    await waitFor(() => expect(asked("/api/videos/find")).toBe(1), { timeout: 3000 });
    expect(videoButton()).toBeNull();
    await fireEvent.contextMenu(cover());
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Pick a video…" }));
    await fireEvent.input(screen.getByRole("textbox", { name: "YouTube link" }), { target: { value: "https://youtu.be/ppppppppppp" } });
    await fireEvent.click(screen.getByRole("button", { name: "Use this video" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(videoButton()).toBeTruthy();
    await fireEvent.click(videoButton()!);
    expect(screen.getByRole("menuitem", { name: "Remove my pick" })).toBeTruthy();
  });

  it("lists uploads it can't vouch for, to pick from", async () => {
    videoId = null;
    suggested = [{ video_id: "sssssssssss", title: "A song (official video)", channel: "An archive", duration: 104 }];
    open();
    await waitFor(() => expect(asked("/api/videos/find")).toBe(1), { timeout: 3000 });
    await fireEvent.contextMenu(cover());
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Pick a video…" }));
    await fireEvent.click(await screen.findByRole("button", { name: /An archive · 1:44/ }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(videoButton()).toBeTruthy();
  });

  it("looks again when asked, and says when there's still none", async () => {
    videoId = null;
    open();
    await waitFor(() => expect(asked("/api/videos/find")).toBe(1), { timeout: 3000 });
    await fireEvent.contextMenu(cover());
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Look again for a video" }));
    await screen.findByText("No music video found");
    againId = "vvvvvvvvvvv";
    await fireEvent.contextMenu(cover());
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Look again for a video" }));
    await waitFor(() => expect(videoButton()).toBeTruthy());
  });
});

describe("an address that stops working", () => {
  it("is opened once more before the video is given up", async () => {
    open();
    await pick("In the cover's place");
    await waitFor(() => expect(document.querySelector("video")).toBeTruthy());
    const first = document.querySelector("video")!;
    await fireEvent(first, new Event("error"));
    await waitFor(() => expect(asked("/api/videos/open")).toBe(2));
    await waitFor(() => expect(document.querySelector("video")).toBeTruthy());
    await fireEvent(document.querySelector("video")!, new Event("error"));
    await waitFor(() => expect(document.querySelector("video")).toBeNull());
    expect(asked("/api/videos/open")).toBe(2);
  });

  it("does the same behind the lyrics, where a video matching nowhere still plays clear", async () => {
    open();
    await pick("Behind the lyrics");
    await waitFor(() => expect(document.querySelector("video")).toBeTruthy());
    await fireEvent(document.querySelector("video")!, new Event("error"));
    await waitFor(() => expect(asked("/api/videos/open")).toBe(2));
    await waitFor(() => expect(document.querySelector("video.in")).toBeTruthy(), { timeout: 3000 });
  });
});
