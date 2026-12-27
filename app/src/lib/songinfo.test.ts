import { describe, expect, it } from "vitest";
import { formatSize, songInfoRows, type SongInfoData } from "./songinfo";

const base: SongInfoData = {
  track: {
    id: 1, source: "youtube", source_id: "x", source_url: "https://music.youtube.com/watch?v=x",
    title: "Song", artist: "Someone", file_path: "D:\\Music\\song.opus", format: "opus",
    added_at: "2026-12-01T00:00:00Z", album: null, duration: 125, cover_url: null,
  },
  file_exists: true,
  size_bytes: 3_500_000,
  audio: { bitrate_kbps: 128, sample_rate_hz: 48000, channels: 2, bit_depth: null },
};
const o = { plays: 3, date: () => "Dec 1, 2026", length: () => "2:05" };

describe("songInfoRows", () => {
  it("lists the file, format, bitrate, source, added and plays", () => {
    const rows = Object.fromEntries(songInfoRows(base, o).map((r) => [r.label, r.value]));
    expect(rows).toMatchObject({
      File: "D:\\Music\\song.opus", Format: "OPUS", Bitrate: "128 kbps", "Sample rate": "48 kHz",
      Channels: "Stereo", Size: "3.3 MB", Source: "YouTube Music", Added: "Dec 1, 2026", Plays: "3",
    });
    expect(rows.Album).toBeUndefined();
  });

  it("says when the file is missing, and when there's no file", () => {
    const missing = songInfoRows({ ...base, file_exists: false, size_bytes: null, audio: null }, o);
    expect(missing.find((r) => r.label === "Status")?.value).toMatch(/streams from its link/);
    const stream = songInfoRows({ ...base, track: { ...base.track, file_path: null, format: null }, file_exists: false, size_bytes: null, audio: null }, o);
    expect(stream.find((r) => r.label === "File")?.value).toMatch(/streaming only/);
  });

  it("formats sizes", () => {
    expect(formatSize(500)).toBe("1 KB");
    expect(formatSize(5 * 1024 * 1024)).toBe("5.0 MB");
  });
});
