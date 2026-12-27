import { describe, expect, it } from "vitest";
import { bassCurve, bassLevel, findBassHits, findHits, findPulses, hitIndexAt, pulseAt, bassShape } from "./beats";

/** 2000 slices over 200 s (0.1 s each), quiet except where told. */
function song(loud: [number, number, number][], base = 40): number[] {
  const p = new Array(2000).fill(base);
  for (const [from, to, v] of loud) for (let i = from; i < to; i++) p[i] = v;
  return p;
}

describe("findHits", () => {
  it("finds nothing in a flat song or too little data", () => {
    expect(findHits(song([]), 200)).toEqual([]);
    expect(findHits([1, 2, 3], 10)).toEqual([]);
    expect(findHits(song([]), 0)).toEqual([]);
  });

  it("finds a jump where the song gets loud, at its time", () => {
    const hits = findHits(song([[500, 560, 200]]), 200);
    expect(hits).toHaveLength(1);
    expect(hits[0].t).toBeCloseTo(50, 0);
    expect(hits[0].strength).toBeGreaterThan(0.9);
  });

  it("marks a jump after a long quiet stretch as a drop, but not one in a busy part", () => {
    const hits = findHits(song([[500, 560, 220], [600, 602, 250]], 30), 200);
    expect(hits[0].drop).toBe(true);
    const busy = findHits(song([[0, 1000, 200], [600, 602, 250]], 200), 200);
    expect(busy.every((h) => !h.drop)).toBe(true);
  });

  it("merges hits that are almost the same moment", () => {
    const p = song([[500, 501, 200], [502, 503, 230]]);
    expect(findHits(p, 200).length).toBe(1);
  });

  it("ignores small wobbles", () => {
    expect(findHits(song([[500, 520, 55]]), 200)).toEqual([]);
  });
});

describe("pulseAt", () => {
  const hits = findHits(song([[500, 560, 200]]), 200);
  it("is 0 before the first hit and after it has faded", () => {
    expect(pulseAt(hits, 10)).toBe(0);
    expect(pulseAt(hits, 80)).toBe(0);
    expect(pulseAt([], 5)).toBe(0);
  });
  it("is biggest at the hit and fades after it", () => {
    const at = pulseAt(hits, hits[0].t);
    expect(at).toBeGreaterThan(0.9);
    expect(pulseAt(hits, hits[0].t + 0.2)).toBeLessThan(at);
    expect(pulseAt(hits, hits[0].t + 0.2)).toBeGreaterThan(0);
  });
  it("answers any seek, back or forward, the same way", () => {
    const a = pulseAt(hits, hits[0].t + 0.1);
    pulseAt(hits, 150);
    expect(pulseAt(hits, hits[0].t + 0.1)).toBe(a);
    expect(hitIndexAt(hits, 5)).toBe(-1);
    expect(hitIndexAt(hits, 51)).toBe(0);
  });
});

describe("findPulses", () => {
  /** A kick every `every` slices (a steady tempo), over a quiet floor. */
  function kicks(every: number, from = 0, jitter = 0): number[] {
    const p = new Array(2000).fill(60);
    let n = 0;
    for (let i = from; i < 1990; i += every, n++) {
      const j = jitter ? ((n * 7) % (jitter * 2 + 1)) - jitter : 0;
      p[Math.max(0, i + j)] = 230;
      p[Math.max(0, i + j) + 1] = 150;
    }
    return p;
  }

  it("lands pulses on a steady tempo, one a beat, in time", () => {
    // 5 slices of 0.1 s = 0.5 s a beat (120 BPM), starting at 0.3 s.
    const pulses = findPulses(kicks(5, 3), 200);
    expect(pulses.length).toBeGreaterThan(300);
    const gaps = pulses.slice(1, 60).map((p, i) => p.t - pulses[i].t);
    for (const g of gaps) expect(g).toBeCloseTo(0.5, 1);
    expect(pulses[3].t % 0.5).toBeCloseTo(0.3, 1);
  });

  it("keeps the plain hits for a song with no steady tempo", () => {
    const p = song([[500, 560, 200]]);
    expect(findPulses(p, 200)).toEqual(findHits(p, 200));
  });

  it("stays quiet through silence", () => {
    const p = kicks(5, 3);
    for (let i = 800; i < 1000; i++) p[i] = 0;
    const pulses = findPulses(p, 200);
    expect(pulses.some((h) => h.t > 81 && h.t < 99)).toBe(false);
  });

  it("still finds the tempo with noise, weaker beats and off-beat notes", () => {
    let seed = 12345;
    const rnd = () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648);
    // 138 BPM = 4.35 slices a beat.
    const p = new Array(2000).fill(0).map(() => 70 + rnd() * 40);
    for (let b = 0; b * 4.35 + 2 < 1995; b++) {
      const i = Math.round(b * 4.35 + 2);
      p[i] = b % 4 === 0 ? 240 : 170 + rnd() * 30;
      p[i + 1] = 130;
    }
    for (let i = 7; i < 1990; i += 23) p[i] = 190; // a note that isn't on the beat
    const pulses = findPulses(p, 200);
    const gaps = pulses.slice(1, 200).map((q, i) => q.t - pulses[i].t);
    const median = gaps.sort((a, b) => a - b)[Math.floor(gaps.length / 2)];
    expect(median).toBeCloseTo(60 / 138, 1);
  });
});

describe("findBassHits", () => {
  /** 20 ms steps over 60 s; a kick every `every` steps over a low hum. */
  function bassLine(every: number, hum = 30): number[] {
    const b = new Array(3000).fill(hum);
    for (let i = 20; i < 3000; i += every) {
      b[i] = 255;
      b[i + 1] = 200;
      b[i + 2] = 120;
      b[i + 3] = 70;
    }
    return b;
  }

  it("hits on every kick, in time, however steady or not", () => {
    const hits = findBassHits(bassLine(25), 60); // a kick every 0.5 s
    expect(hits.length).toBeGreaterThan(100);
    expect(hits[1].t - hits[0].t).toBeCloseTo(0.5, 1);
    expect(hits[0].t).toBeCloseTo(0.4, 1);
    // Not on a tempo grid: kicks at uneven gaps still each get a hit.
    const uneven = bassLine(25);
    for (let i = 520; i < 540; i++) uneven[i] = 30;
    expect(findBassHits(uneven, 60).some((h) => h.t > 10.3 && h.t < 10.9)).toBe(false);
  });

  it("is quiet for a steady bass tone and when there's no bass data", () => {
    expect(findBassHits(new Array(3000).fill(180), 60)).toEqual([]);
    expect(findBassHits([], 60)).toEqual([]);
  });

  it("calls a kick after a long bass-free stretch a drop", () => {
    const b = new Array(3000).fill(5);
    for (let i = 1000; i < 1004; i++) b[i] = 255;
    for (let i = 100; i < 3000; i += 25) if (i < 900 || i > 1100) b[i] = 255;
    const hits = findBassHits(b, 60);
    expect(hits.find((h) => Math.abs(h.t - 20) < 0.1)?.drop).toBe(true);
  });
});

describe("riding the bass", () => {
  it("is low in quiet bass, high at its loudest, and 0 outside the song", () => {
    const b = [...new Array(100).fill(20), ...new Array(100).fill(240)];
    const curve = bassCurve(b);
    expect(bassLevel(curve, 0.02, 0.5)).toBeLessThan(0.05);
    expect(bassLevel(curve, 0.02, 3.5)).toBeGreaterThan(0.9);
    expect(bassLevel(curve, 0.02, -1)).toBe(0);
    expect(bassLevel(curve, 0.02, 99)).toBe(0);
  });
});

describe("bassCurve on a song with hardly any bass movement", () => {
  it("doesn't blow up the noise", () => {
    const flat = Array.from({ length: 500 }, (_, i) => 100 + (i % 3));
    const curve = bassCurve(flat);
    expect(Math.max(...curve)).toBeLessThan(0.15);
  });
});

describe("bassCurve scaled against the last few seconds", () => {
  it("lets a quiet verse move even though the chorus is louder", () => {
    // 30 s quiet verse (kicks 100 over 20), then 30 s loud chorus (kicks 250 over 120).
    const b: number[] = [];
    for (let i = 0; i < 3000; i++) {
      const kick = i % 25 < 3;
      b.push(i < 1500 ? (kick ? 100 : 20) : kick ? 250 : 120);
    }
    const curve = bassCurve(b);
    // Globally the verse's kick would be ~0.1; against its own surroundings it's well up.
    expect(bassLevel(curve, 0.02, 10.02)).toBeGreaterThan(0.3);
    expect(bassLevel(curve, 0.02, 10.3)).toBeLessThan(0.1);
    // And the chorus's wall of bass still has a top and a bottom.
    expect(bassLevel(curve, 0.02, 45.02)).toBeGreaterThan(0.7);
    expect(bassLevel(curve, 0.02, 45.3)).toBeLessThan(0.2);
  });
});

describe("how hard a song moves things", () => {
  /** 60 s of 20 ms steps: a kick every half second (or bass swelling over a second and a half). */
  const song = (slow: boolean) =>
    Array.from({ length: 3000 }, (_, i) => {
      const at = i % 25;
      return slow ? Math.round(140 + 100 * Math.sin((i / 75) * 2 * Math.PI)) : at < 3 ? 250 - at * 60 : 30;
    });
  const peaks = new Array(2000).fill(200);
  const top = (c: Float32Array) => Math.max(...c);

  it("moves a loud song fully and a mellow one gently", () => {
    const loud = bassShape(song(false), peaks, 60, -9);
    const mellow = bassShape(song(false), peaks, 60, -20);
    expect(top(loud.curve)).toBeGreaterThan(0.9);
    expect(loud.punches.length).toBeGreaterThan(50);
    expect(top(mellow.curve)).toBeLessThan(0.35);
    expect(mellow.punches).toEqual([]);
  });

  it("gives bass that only swells no jolts", () => {
    const swell = bassShape(song(true), peaks, 60, -9);
    // (The song starting out of silence is a real hit.)
    expect(swell.punches.filter((h) => h.t > 1)).toEqual([]);
    expect(top(swell.curve)).toBeLessThan(0.8);
  });

  it("holds back in a quiet part of a loud song", () => {
    const quiet = peaks.map((p, i) => (i < 1000 ? 60 : p));
    const shape = bassShape(song(false), quiet, 60, -9);
    expect(top(shape.curve.slice(0, 1200))).toBeLessThan(0.6);
    expect(shape.punches.every((h) => h.t > 28)).toBe(true);
  });
});

describe("the softer effects' level", () => {
  // Ten seconds of bass, ten without; voice comes and goes the whole time.
  const bass = Array.from({ length: 1000 }, (_, i) => (i < 500 ? (i % 25 < 5 ? 220 : 40) : 0));
  const mid = Array.from({ length: 1000 }, (_, i) => (i % 40 < 10 ? 200 : 30));
  const peaks = new Array(2000).fill(150);

  it("moves with the voice too, and leaves the bass as it was", () => {
    const only = bassShape(bass, peaks, 20, -10);
    const both = bassShape(bass, peaks, 20, -10, { mid });
    expect(Math.max(...only.soft.slice(600, 900))).toBe(0);
    expect(Math.max(...both.soft.slice(600, 900))).toBeGreaterThan(0.5);
    expect(both.curve).toEqual(only.curve);
    expect(both.punches).toEqual(only.punches);
    expect(both.soft.every((v, i) => v >= both.curve[i])).toBe(true);
  });
});
