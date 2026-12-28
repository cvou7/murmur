import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const peaks = new Array(2000).fill(40);
for (let i = 500; i < 560; i++) peaks[i] = 220;

let settings: Record<string, unknown> = { enabled: true, strength: "normal", rumble: false };
vi.mock("./api", () => ({
  ApiError: class extends Error {},
  get: vi.fn(async (path: string) => (path.startsWith("/api/react") ? settings : { peaks, duration: 200 })),
  put: vi.fn(),
}));

import { Reactor } from "./react.svelte";

interface Fake {
  playing: boolean;
  current: object | null;
  waveformReady: object;
  view: object;
  positionNow: () => number;
}

function fakePlayer(position: number, playing = true, view: object = {}): Fake {
  return {
    playing,
    current: { kind: "track", track_id: 7 },
    waveformReady: {},
    view: { duration: 200, ...view },
    positionNow: () => position,
  };
}

const flush = () => new Promise((r) => setTimeout(r, 0));
/** One stand-in for every element that uses an effect. */
const stage = () => {
  if (!document.querySelector(".stage"))
    document.body.innerHTML =
      '<div class="stage react-bloom react-edge beat pulse tiles shell"></div><div class="now"><span class="stage bump"></span></div>';
  return document.querySelector<HTMLElement>(".stage.shell")!.style;
};
const react = () => Number(stage().getPropertyValue("--react-glow"));

describe("Reactor", () => {
  let frame: FrameRequestCallback | undefined;
  let clock = 0;
  beforeEach(() => {
    frame = undefined;
    clock = 1000;
    settings = { enabled: true, strength: "normal", rumble: false };
    vi.stubGlobal("requestAnimationFrame", (f: FrameRequestCallback) => ((frame = f), 1));
    vi.stubGlobal("cancelAnimationFrame", () => {});
    vi.spyOn(performance, "now").mockImplementation(() => clock);
    document.body.innerHTML = "";
    stage();
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  /** Runs frames, `ms` of time in all. */
  function step(ms: number) {
    for (let left = ms; left > 0; left -= 50) {
      clock += Math.min(50, left);
      frame!(clock);
    }
  }

  async function run(player: Fake) {
    const r = new Reactor(player as never);
    r.start();
    await flush();
    step(50); // loads the song's hits
    await flush();
    step(300); // the effects come in
    return r;
  }

  it("pulses on a hit and is still between hits", async () => {
    const r = await run(fakePlayer(50.05));
    expect(r.hits.length).toBe(1);
    expect(react()).toBeGreaterThan(0.5);
    r.stop();
    const quiet = await run(fakePlayer(120));
    expect(react()).toBe(0);
    quiet.stop();
  });

  it("follows the volume gently and stays still when muted", async () => {
    const muted = await run(fakePlayer(50.05, true, { volume: 80, muted: true }));
    expect(react()).toBe(0);
    muted.stop();
    const quiet = await run(fakePlayer(50.05, true, { volume: 10, muted: false }));
    const low = react();
    quiet.stop();
    const full = await run(fakePlayer(50.05, true, { volume: 100, muted: false }));
    expect(low).toBeGreaterThan(0);
    expect(low).toBeLessThan(react());
    full.stop();
  });

  it("stays still while the song is only loading or starting (e.g. the one restored after a restart)", async () => {
    for (const view of [{ loading: true }, { starting: true }, { error: "boom" }, { sounding: false }]) {
      const r = await run(fakePlayer(50.05, true, view));
      expect(react()).toBe(0);
      expect(Number(stage().getPropertyValue("--react-cover-scale") || 1)).toBe(1);
      r.stop();
    }
  });

  it("follows a video's sound while it plays in the song's place, but not over the whole screen", async () => {
    const video = {
      playing: true,
      whole: false,
      duration: 200,
      heard: () => 50.05,
      sounding: () => true,
      measured: async () => ({ peaks, duration: 200 }),
    };
    // The song is paused, somewhere it wouldn't move anything.
    const player = { ...fakePlayer(120, false), screen: video };
    const r = await run(player);
    expect(react()).toBeGreaterThan(0.5);
    video.whole = true;
    step(50);
    expect(react()).toBe(0);
    r.stop();
  });

  it("does nothing when nothing plays or it's switched off", async () => {
    const paused = await run(fakePlayer(50.05, false));
    expect(react()).toBe(0);
    paused.stop();
    settings = { enabled: false, strength: "normal", rumble: false };
    const off = await run(fakePlayer(50.05));
    expect(react()).toBe(0);
    off.stop();
  });

  it("fades out over about a second when paused, and comes back if played again mid-fade", async () => {
    const player = fakePlayer(50.05);
    const r = await run(player);
    const full = react();
    expect(full).toBeGreaterThan(0.5);
    player.playing = false;
    step(400);
    const middle = react();
    expect(middle).toBeGreaterThan(0);
    expect(middle).toBeLessThan(full);
    // Played again before it has gone: it rises from where it was, not from nothing and not with a jump.
    player.playing = true;
    step(50);
    expect(react()).toBeGreaterThan(middle);
    expect(react()).toBeLessThanOrEqual(full);
    player.playing = false;
    step(1000);
    expect(react()).toBe(0);
    r.stop();
  });

  it("grows the cover a little with the bass, never past about 8%, at any strength", async () => {
    for (const strength of ["subtle", "normal", "strong", "intense", "max"]) {
      settings = { enabled: true, strength, rumble: false };
      const r = await run(fakePlayer(50.05));
      const scale = Number(stage().getPropertyValue("--react-cover-scale"));
      expect(scale).toBeGreaterThan(1);
      expect(scale).toBeLessThanOrEqual(1.08);
      r.stop();
    }
  });

  it("leaves the cover alone when it is switched off, paused or quiet", async () => {
    settings = { enabled: true, strength: "max", rumble: false, move_cover: false };
    const still = await run(fakePlayer(50.05));
    expect(Number(stage().getPropertyValue("--react-cover-scale"))).toBe(1);
    still.stop();
    settings = { enabled: true, strength: "max", rumble: false };
    const paused = await run(fakePlayer(120, false));
    expect(Number(stage().getPropertyValue("--react-cover-scale") || 1)).toBe(1);
    paused.stop();
  });

  it("keeps the lyrics bump following the music at the highest strength instead of pinning", async () => {
    settings = { enabled: true, strength: "max", rumble: false };
    const lyric = () => Number(document.querySelector<HTMLElement>(".bump")!.style.getPropertyValue("--react-lyric"));
    const at = fakePlayer(50.02);
    const r = await run(at);
    const hit = lyric();
    expect(hit).toBeLessThanOrEqual(1.3);
    expect(hit).toBeGreaterThan(0.5);
    // A little later in the fade of the same hit it is lower: it hasn't been clipped flat.
    (at as { positionNow: () => number }).positionNow = () => 50.3;
    step(200);
    expect(lyric()).toBeLessThan(hit * 0.8);
    r.stop();
  });
});

describe("trying a strength", () => {
  it("applies it without saving, and goes back to the chosen one", () => {
    const r = new Reactor({} as never);
    r.preview("max");
    expect([r.strength, r.chosen]).toEqual(["max", "subtle"]);
    r.preview(null);
    expect(r.strength).toBe("subtle");
  });
});
