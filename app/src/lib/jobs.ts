import type { Job } from "./types";

/** How many jobs the Downloads screen keeps in view. */
export const JOB_LIMIT = 200;

/** Applies one job update from the event stream: replace it, or add it on top. */
export function upsertJob(jobs: readonly Job[], job: Job): Job[] {
  const i = jobs.findIndex((j) => j.id === job.id);
  if (i >= 0) {
    // Updates can arrive out of order after a reconnect; keep the newest.
    if (jobs[i].updated_at > job.updated_at) return jobs as Job[];
    const next = jobs.slice();
    next[i] = job;
    return next;
  }
  return [job, ...jobs].sort((a, b) => b.id - a.id).slice(0, JOB_LIMIT);
}

/**
 * A fetched job list, with the updates that arrived while it was on its way:
 * a job the event stream already moved on (or added) keeps its newer state,
 * instead of the list putting the older one back.
 */
export function mergeJobs(fetched: readonly Job[], held: readonly Job[]): Job[] {
  return held.reduce<Job[]>((list, j) => upsertJob(list, j), fetched.slice());
}

/** Drops failed jobs that have a newer job for the same link (they were retried). */
export function hideRetried(jobs: readonly Job[]): Job[] {
  const newest = new Map<string, number>();
  for (const j of jobs) newest.set(j.url, Math.max(newest.get(j.url) ?? 0, j.id));
  return jobs.filter((j) => j.status !== "failed" || newest.get(j.url) === j.id);
}

export type JobView =
  | { kind: "waiting"; label: string }
  | { kind: "progress"; label: string; progress: number | null }
  | { kind: "done"; label: string }
  | { kind: "failed"; label: string };

export function jobView(job: Job): JobView {
  switch (job.status) {
    case "queued":
      return { kind: "waiting", label: job.attempts > 0 ? "Waiting to resume" : "Waiting" };
    case "downloading":
      switch (job.stage) {
        case "fetching_info":
          return { kind: "waiting", label: "Getting song info" };
        case "waiting_for_same_song":
          return { kind: "waiting", label: "Waiting for the same song" };
        case "processing":
          return { kind: "progress", label: "Finishing", progress: 1 };
        default:
          return { kind: "progress", label: "Downloading", progress: job.progress };
      }
    case "done":
      return { kind: "done", label: job.duplicate ? "Already in your library" : "Downloaded" };
    case "failed":
      return { kind: "failed", label: "Failed" };
  }
}

export function sourceName(source: string | null): string {
  switch (source) {
    case "youtube":
      return "YouTube";
    case "soundcloud":
      return "SoundCloud";
    case "local":
      return "Your files";
    default:
      return source ?? "";
  }
}

/** Source from a link, for jobs that haven't fetched their info yet. */
export function sourceFromUrl(link: string): string | null {
  try {
    const host = new URL(link).hostname.replace(/^www\./, "");
    if (host.endsWith("soundcloud.com") || host === "on.soundcloud.com") return "soundcloud";
    if (host.endsWith("youtube.com") || host === "youtu.be") return "youtube";
  } catch {
    /* not a URL */
  }
  return null;
}

export function formatBytes(n: number | null): string {
  if (n == null) return "";
  if (n < 1024) return `${n} B`;
  const units = ["KB", "MB", "GB"];
  let v = n / 1024;
  let u = 0;
  while (v >= 1024 && u < units.length - 1) {
    v /= 1024;
    u++;
  }
  return `${v < 10 ? v.toFixed(1) : Math.round(v)} ${units[u]}`;
}

export function formatSpeed(bps: number | null): string {
  return bps == null ? "" : `${formatBytes(Math.round(bps))}/s`;
}

export function formatEta(sec: number | null): string {
  if (sec == null) return "";
  if (sec < 60) return `${Math.max(0, Math.round(sec))}s left`;
  const m = Math.floor(sec / 60);
  const s = Math.round(sec % 60);
  return `${m}:${String(s).padStart(2, "0")} left`;
}

const FAILURES: readonly [RegExp, string][] = [
  [/no space left|disk full|not enough (disk )?space/i, "The disk is full."],
  [/permission denied|access is denied/i, "Murmur isn't allowed to write to the download folder."],
  [/DRM/, "This song is protected and can't be downloaded."],
  [/confirm your age/i, "This song is age-restricted on YouTube, so it can't be had without signing in."],
  [/\b403\b|forbidden|sign in|not a bot|confirm you/i, "The site turned the request away (it may think it's a bot). A VPN can cause this."],
  [/\b404\b|not found|unavailable|private|removed|deleted/i, "The song seems to be gone or unavailable on the site."],
  [/urlopen error|name resolution|getaddrinfo|network|timed? ?out|connection|unreachable/i, "Couldn't reach the site. Check your internet connection or VPN."],
];

/** A failed download's reason in plain words, and the raw text when the words
 *  replace it. Murmur's own messages are already plain and pass through. */
export function jobFailure(raw: string): { text: string; raw: string | null } {
  const known = FAILURES.find(([re]) => re.test(raw))?.[1];
  if (known) return { text: known, raw };
  if (/^(ERROR|WARNING):/.test(raw.trim())) return { text: "The download didn't work.", raw };
  return { text: raw, raw: null };
}
