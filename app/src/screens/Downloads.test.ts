import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import Downloads from "./Downloads.svelte";
import type { Job, NameChanges } from "../lib/types";

class FakeEventSource {
  static last: FakeEventSource | null = null;
  static CLOSED = 2;
  readyState = 1;
  listeners: Record<string, (e: MessageEvent) => void> = {};
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  constructor(public url: string) {
    FakeEventSource.last = this;
  }
  addEventListener(name: string, fn: (e: MessageEvent) => void) {
    this.listeners[name] = fn;
  }
  close() {}
  emit(job: Job) {
    this.listeners.job?.(new MessageEvent("job", { data: JSON.stringify(job) }));
  }
}

function job(over: Partial<Job>): Job {
  return {
    id: 1,
    url: "https://soundcloud.com/a/b",
    status: "queued",
    stage: null,
    progress: null,
    downloaded_bytes: null,
    total_bytes: null,
    speed: null,
    eta: null,
    title: null,
    source: "soundcloud",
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

let posted: unknown[] = [];

const NAMES: NameChanges = {
  original: { title: "The Artist - Clean Me (Official Video)", artist: "TheArtistVEVO" },
  cleaned: { title: "Clean Me", artists: ["The Artist"] },
  suggestion: null,
  suggestion_state: null,
  current: "cleaned",
};

beforeEach(() => {
  posted = [];
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: string, init?: RequestInit) => {
      const path = new URL(input, "http://x").pathname;
      if (init?.method === "POST" && path.endsWith("/names")) {
        const { action } = JSON.parse(String(init.body));
        posted.push({ path, action });
        const names: NameChanges = { ...NAMES, current: action === "undo" ? "original" : action === "apply" ? "suggestion" : "cleaned", suggestion_state: action === "dismiss" ? "dismissed" : "pending" };
        return new Response(
          JSON.stringify({ job: job({ id: 3, status: "done", track_id: 7, names }), track: { id: 7, title: "T", artist: null } }),
        );
      }
      if (init?.method === "POST") {
        posted.push(JSON.parse(String(init.body)));
        return new Response(JSON.stringify({ result: "queued", job: job({ id: 9, url: "https://youtu.be/x" }) }), {
          status: 202,
        });
      }
      if (path === "/health")
        return new Response(
          JSON.stringify({
            status: "degraded",
            version: "0",
            modules: { downloads: { ok: false, details: { problems: ["ffmpeg wasn't found."] } } },
          }),
        );
      // The list answers a little late, as it can on a slower PC: events
      // that come in first must not be wiped out by it.
      await new Promise((r) => setTimeout(r, 30));
      return new Response(JSON.stringify({ jobs: [] }));
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("Downloads screen", () => {
  it("shows missing tools as a warning", async () => {
    render(Downloads);
    expect(await screen.findByText("ffmpeg wasn't found.")).toBeTruthy();
  });

  it("follows a job through the event stream", async () => {
    render(Downloads);
    await screen.findByText(/Nothing downloaded yet/);
    const es = FakeEventSource.last!;
    es.emit(job({ status: "downloading", stage: "downloading", title: "enamored with dread", progress: 0.42, updated_at: "2026-11-29T10:00:01Z" }));
    expect(await screen.findByText("enamored with dread")).toBeTruthy();
    expect(screen.getByText("Downloading 42%")).toBeTruthy();

    es.emit(job({ status: "failed", title: "enamored with dread", error: "ERROR: Unable to extract client id", updated_at: "2026-11-29T10:00:02Z" }));
    expect(await screen.findByText("The download didn't work.")).toBeTruthy();
    // The raw text is a click away.
    await fireEvent.click(screen.getByRole("button", { name: "Details" }));
    expect(screen.getByText("ERROR: Unable to extract client id")).toBeTruthy();
    // The late list arrives now; the failed job stays.
    await new Promise((r) => setTimeout(r, 60));
    await fireEvent.click(screen.getByRole("button", { name: /Retry/ }));
    await waitFor(() => expect(posted).toEqual([{ url: "https://soundcloud.com/a/b" }]));
  });

  it("submits a pasted link", async () => {
    render(Downloads);
    const input = screen.getByLabelText("Song link");
    await fireEvent.input(input, { target: { value: "https://youtu.be/x" } });
    await fireEvent.click(screen.getByRole("button", { name: "Download" }));
    await waitFor(() => expect(posted).toEqual([{ url: "https://youtu.be/x" }]));
    expect(await screen.findByText("https://youtu.be/x")).toBeTruthy();
  });

  it("says when names were cleaned, with Undo", async () => {
    render(Downloads);
    await screen.findByText(/Nothing downloaded yet/);
    FakeEventSource.last!.emit(job({ id: 3, status: "done", track_id: 7, title: "x", names: NAMES as never }));
    const line = await screen.findByText("Cleaned up");
    expect(line.getAttribute("title")).toBe("Before: TheArtistVEVO — The Artist - Clean Me (Official Video)");
    await fireEvent.click(screen.getByRole("button", { name: "Undo" }));
    await waitFor(() => expect(posted).toEqual([{ path: "/api/downloads/jobs/3/names", action: "undo" }]));
    await waitFor(() => expect(screen.queryByText("Cleaned up")).toBeNull());
  });

  it("offers a suggestion to apply or dismiss", async () => {
    render(Downloads);
    await screen.findByText(/Nothing downloaded yet/);
    const names = { ...NAMES, cleaned: { title: "x", artists: [] }, original: { title: "x", artist: null }, suggestion: { title: "Their Song", artists: ["Somebody"] }, suggestion_state: "pending" };
    FakeEventSource.last!.emit(job({ id: 3, status: "done", track_id: 7, title: "x", names: names as never }));
    expect(await screen.findByText("Suggested: Somebody — Their Song")).toBeTruthy();
    expect(screen.queryByText("Cleaned up")).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    await waitFor(() => expect(posted).toEqual([{ path: "/api/downloads/jobs/3/names", action: "dismiss" }]));
  });
});
