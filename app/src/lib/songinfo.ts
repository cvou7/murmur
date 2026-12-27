// The rows of the Song info card, from what the backend says about a song.

import type { Track } from "./types";

export interface SongInfoData {
  track: Track;
  file_exists: boolean;
  size_bytes: number | null;
  audio: {
    bitrate_kbps: number | null;
    sample_rate_hz: number | null;
    channels: number | null;
    bit_depth: number | null;
  } | null;
}

export interface InfoRow {
  label: string;
  value: string;
  mono?: boolean;
}

export function formatSize(bytes: number): string {
  if (bytes >= 1024 * 1024 * 1024) return `${(bytes / 1024 ** 3).toFixed(2)} GB`;
  if (bytes >= 1024 * 1024) return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
  return `${Math.max(1, Math.round(bytes / 1024))} KB`;
}

const SITES: Record<string, string> = { youtube: "YouTube Music", soundcloud: "SoundCloud" };

export function songInfoRows(
  d: SongInfoData,
  o: { plays: number | null; date: (iso: string) => string; length: (s: number) => string },
): InfoRow[] {
  const t = d.track;
  const rows: InfoRow[] = [];
  const add = (label: string, value: string | null | undefined, mono = false) => {
    if (value) rows.push({ label, value, mono });
  };
  add("Artist", t.artist);
  add("Album", t.album);
  if (t.duration != null) add("Length", o.length(t.duration));
  if (t.file_path) {
    add("File", t.file_path, true);
    if (!d.file_exists) add("Status", "The file is missing, so the song streams from its link");
  } else {
    add("File", "None: streaming only");
  }
  if (!t.file_path || d.file_exists) add("Format", t.format?.toUpperCase());
  if (d.audio) {
    const a = d.audio;
    add("Bitrate", a.bitrate_kbps ? `${a.bitrate_kbps} kbps` : null);
    add("Sample rate", a.sample_rate_hz ? `${(a.sample_rate_hz / 1000).toFixed(a.sample_rate_hz % 1000 ? 1 : 0)} kHz` : null);
    add("Channels", a.channels === 1 ? "Mono" : a.channels === 2 ? "Stereo" : a.channels ? String(a.channels) : null);
    add("Bit depth", a.bit_depth ? `${a.bit_depth}-bit` : null);
  }
  if (d.size_bytes != null) add("Size", formatSize(d.size_bytes));
  add("Source", SITES[t.source] ?? (t.source === "local" ? "Your files" : t.source));
  add("Link", t.source_url, true);
  add("Added", o.date(t.added_at));
  add("Plays", o.plays != null ? String(o.plays) : null);
  return rows;
}
