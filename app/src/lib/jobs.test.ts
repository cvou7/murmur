import { describe, expect, it } from "vitest";
import { hideRetried, jobView, sourceFromUrl, upsertJob, mergeJobs, formatEta, formatBytes, jobFailure } from "./jobs";
import type { Job } from "./types";

function job(over: Partial<Job>): Job {
  return {
    id: 1,
    url: "https://youtu.be/AAAAAAAAAAA",
    status: "queued",
    stage: null,
    progress: null,
    downloaded_bytes: null,
    total_bytes: null,
    speed: null,
    eta: null,
    title: null,
    source: null,
    source_id: null,
    track_id: null,
    duplicate: false,
    error: null,
    attempts: 0,
    created_at: "2026-11-29T10:00:00Z",
    updated_at: "2026-11-29T10:00:00Z",
    finished_at: null,
    ...over,
  };
}

describe("job events", () => {
  it("adds a new job on top", () => {
    const list = upsertJob([job({ id: 1 })], job({ id: 2 }));
    expect(list.map((j) => j.id)).toEqual([2, 1]);
  });

  it("replaces a job with its update", () => {
    const list = upsertJob(
      [job({ id: 2 }), job({ id: 1 })],
      job({ id: 1, status: "downloading", stage: "downloading", progress: 0.5, updated_at: "2026-11-29T10:00:05Z" }),
    );
    expect(list).toHaveLength(2);
    expect(list[1].progress).toBe(0.5);
  });

  it("ignores an update older than what it has", () => {
    const current = job({ id: 1, status: "done", updated_at: "2026-11-29T10:01:00Z" });
    const stale = job({ id: 1, status: "downloading", updated_at: "2026-11-29T10:00:30Z" });
    expect(upsertJob([current], stale)[0].status).toBe("done");
  });

  it("keeps a bounded list", () => {
    let list: Job[] = [];
    for (let id = 1; id <= 250; id++) list = upsertJob(list, job({ id }));
    expect(list).toHaveLength(200);
    expect(list[0].id).toBe(250);
  });

  it("hides a failed job once it was retried", () => {
    const failed = job({ id: 1, status: "failed", error: "boom" });
    expect(hideRetried([failed])).toHaveLength(1);
    const retry = job({ id: 2, status: "queued" });
    expect(hideRetried([retry, failed]).map((j) => j.id)).toEqual([2]);
  });
});

describe("job status text", () => {
  it("describes each stage", () => {
    expect(jobView(job({})).label).toBe("Waiting");
    expect(jobView(job({ status: "downloading", stage: "fetching_info" })).label).toBe("Getting song info");
    expect(jobView(job({ status: "downloading", stage: "downloading", progress: 0.3 }))).toEqual({
      kind: "progress",
      label: "Downloading",
      progress: 0.3,
    });
    expect(jobView(job({ status: "done", duplicate: true })).label).toBe("Already in your library");
    expect(jobView(job({ status: "failed" })).kind).toBe("failed");
  });

  it("knows the source from a link before the info arrives", () => {
    expect(sourceFromUrl("https://music.youtube.com/watch?v=x")).toBe("youtube");
    expect(sourceFromUrl("https://on.soundcloud.com/abc")).toBe("soundcloud");
    expect(sourceFromUrl("nope")).toBeNull();
  });

  it("formats sizes and time left", () => {
    expect(formatBytes(5 * 1024 * 1024)).toBe("5.0 MB");
    expect(formatEta(75)).toBe("1:15 left");
    expect(formatEta(null)).toBe("");
  });
});

describe("mergeJobs", () => {
  it("keeps updates that arrived while the list was loading", () => {
    const fetched = [job({ id: 2, status: "downloading", updated_at: "2026-11-29T10:00:01Z" }), job({ id: 1 })];
    const held = [
      job({ id: 3, status: "queued", updated_at: "2026-11-29T10:00:03Z" }),
      job({ id: 2, status: "failed", updated_at: "2026-11-29T10:00:02Z" }),
    ];
    const merged = mergeJobs(fetched, held);
    expect(merged.map((j) => [j.id, j.status])).toEqual([
      [3, "queued"],
      [2, "failed"],
      [1, fetched[1].status],
    ]);
  });

  it("takes the fetched state when it's newer", () => {
    const merged = mergeJobs(
      [job({ id: 1, status: "done", updated_at: "2026-11-29T10:00:05Z" })],
      [job({ id: 1, status: "downloading", updated_at: "2026-11-29T10:00:01Z" })],
    );
    expect(merged[0].status).toBe("done");
  });
});

describe("why a download failed", () => {
  it("puts the common ones in plain words and keeps the raw text", () => {
    const raw = "ERROR: [youtube] x: Unable to download webpage: <urlopen error [Errno -3] Temporary failure in name resolution>";
    expect(jobFailure(raw)).toEqual({ text: "Couldn't reach the site. Check your internet connection or VPN.", raw });
    expect(jobFailure("ERROR: [youtube] x: Video unavailable").text).toContain("gone or unavailable");
    expect(jobFailure("ERROR: something new").text).toBe("The download didn't work.");
  });

  it("leaves Murmur's own messages as they are", () => {
    expect(jobFailure("The library folder is missing.")).toEqual({ text: "The library folder is missing.", raw: null });
  });
});
