import { describe, expect, it } from "vitest";
import { waveformPath } from "./waveform";

describe("waveformPath", () => {
  it("asks for another measure only when one is picked", () => {
    expect(waveformPath({ kind: "track", track_id: 7 }, "level")).toBe("/api/playback/waveform/7");
    expect(waveformPath({ kind: "track", track_id: 7 }, "tops")).toBe("/api/playback/waveform/7?measure=tops");
    const url = "https://example.com/a?b=1&c=2";
    const path = waveformPath({ kind: "stream", url }, "heard");
    expect(path.startsWith("/api/playback/waveform/stream?")).toBe(true);
    const query = new URLSearchParams(path.split("?").slice(1).join("?"));
    expect([query.get("url"), query.get("measure")]).toEqual([url, "heard"]);
  });
});
