import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import Shell from "../components/Shell.svelte";
import { factsText, mergedText, reasonText, type Copy } from "../lib/duplicates.svelte";
import { View } from "../lib/view.svelte";

class FakeEventSource {
  static CLOSED = 2;
  readyState = 1;
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  addEventListener() {}
  close() {}
}

function copy(id: number, title: string, extra: Partial<Copy> = {}, file = false): Copy {
  return {
    track: {
      id,
      source: "youtube",
      source_id: String(id),
      source_url: `https://music.youtube.com/watch?v=${id}`,
      title,
      artist: "Otuka",
      file_path: file ? `/music/${id}.flac` : null,
      format: file ? "flac" : null,
      added_at: "2026-12-05T00:00:00Z",
      album: null,
      duration: 200,
      cover_url: null,
    },
    size_bytes: null,
    bitrate_kbps: null,
    lossless: false,
    is_video: false,
    ...extra,
  };
}

let calls: { method: string; url: string; body: unknown }[] = [];
let groups: unknown[] = [];
let videos: unknown[] = [];
let status: { sound: Record<string, unknown>; videos: Record<string, unknown> };
const idle = { running: false, done: 0, total: 0, error: null, waiting: 0 };

beforeEach(() => {
  localStorage.clear();
  calls = [];
  groups = [
    { certainty: "sure", reason: { why: "same_names" }, keep: 1, songs: [copy(1, "Moon", {}, true), copy(2, "Moon")] },
    { certainty: "sure", reason: { why: "same_sound" }, keep: 3, songs: [copy(3, "Sun"), copy(4, "Sun"), copy(5, "Sun")] },
    { certainty: "maybe", reason: { why: "lengths_differ", seconds: 7 }, keep: 6, songs: [copy(6, "Star"), copy(7, "Star")] },
  ];
  videos = [
    { track: copy(8, "Rain (Official Video)").track, have: null, song: { video_id: "a", url: "u", title: "Rain", artists: ["Otuka"], album: "LP", duration: 180, cover_url: null, how: "same_artist" } },
    { track: copy(9, "Snow (Video)").track, have: copy(10, "Snow").track, song: { video_id: "b", url: "u", title: "Snow", artists: ["Otuka"], album: null, duration: 190, cover_url: null, how: "search" } },
  ];
  status = { sound: { ...idle, available: true, waiting: 12 }, videos: { ...idle, waiting: 3 } };
  vi.stubGlobal("EventSource", FakeEventSource);
  vi.stubGlobal(
    "ResizeObserver",
    class {
      observe() {}
      unobserve() {}
      disconnect() {}
    },
  );
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      const sent = init?.body ? JSON.parse(String(init.body)) : undefined;
      if (method !== "GET") calls.push({ method, url, body: sent });
      let body: unknown = { tracks: [], total: 0 };
      if (url.endsWith("/api/duplicates")) body = { groups };
      else if (url.endsWith("/api/duplicates/videos")) body = { items: videos };
      else if (url.endsWith("/api/duplicates/status")) body = status;
      else if (url.includes("/api/duplicates/")) body = { undo: 41, ok: true };
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

async function open(tab?: RegExp) {
  const v = new View();
  v.openResolve("copies");
  render(Shell, { view: v, modules: ["duplicates"] });
  await screen.findByText("Possible matches");
  if (tab) await fireEvent.click(screen.getByRole("tab", { name: tab }));
}
const group = (name: string) => within(screen.getByRole("listitem", { name: `Copies of ${name}` }));
const sent = (path: string) => calls.filter((c) => c.url.endsWith(path)).map((c) => c.body);

describe("find duplicates", () => {
  it("leaves no trace when the module is off", async () => {
    const v = new View();
    v.go("settings");
    render(Shell, { view: v, modules: ["library"] });
    await screen.findByText("Clean up library…");
    expect(screen.queryByText(/Merge duplicates/)).toBeNull();
  });

  it("opens from Settings, with or without the library module", async () => {
    for (const modules of [["library", "duplicates"], ["duplicates"]]) {
      const v = new View();
      v.go("settings");
      render(Shell, { view: v, modules });
      await fireEvent.click(await screen.findByRole("button", { name: "Library" }));
      await fireEvent.click(await screen.findByRole("button", { name: "Clean up library…" }));
      expect(v.screen).toBe("resolve");
      expect((await screen.findByRole("tab", { name: /^Duplicates \d/ })).getAttribute("aria-selected")).toBe("true");
      cleanup();
    }
  });

  it("merges into the picked copy, and Undo takes it back", async () => {
    await open();
    const moon = group("Moon");
    const [first, second] = moon.getAllByRole("radio") as HTMLInputElement[];
    expect(first.checked).toBe(true);
    expect(moon.queryByText(/only streams/)).toBeNull();
    await fireEvent.click(second);
    expect(moon.getByText(/only streams/)).toBeTruthy();
    await fireEvent.click(moon.getByRole("button", { name: "Merge" }));
    await waitFor(() => expect(sent("/merge")).toEqual([{ groups: [{ keep: 2, merge: [1] }] }]));
    await fireEvent.click(await screen.findByRole("button", { name: "Undo" }));
    await waitFor(() => expect(sent("/merge/undo/41").length).toBe(1));
  });

  it("sends the other file to the Recycle Bin only with the switch on, and asks first", async () => {
    groups = [
      { certainty: "sure", reason: { why: "same_names" }, keep: 1, songs: [copy(1, "Moon", {}, true), copy(2, "Moon", {}, true)] },
      { certainty: "sure", reason: { why: "same_names" }, keep: 3, songs: [copy(3, "Sun"), copy(4, "Sun", {}, true)] },
      groups[2],
    ];
    await open();
    const box = screen.getByRole("checkbox", { name: "Also send the other files to the Recycle Bin" }) as HTMLInputElement;
    expect(box.checked).toBe(false);
    expect(group("Moon").getByText("The other file stays on your computer.")).toBeTruthy();
    await fireEvent.click(box);
    expect(group("Moon").getByText("The other file goes to the Recycle Bin.")).toBeTruthy();
    // The kept copy only streams: its file is the only one, so it stays.
    expect(group("Sun").getByText(/file stays on your computer/)).toBeTruthy();

    await fireEvent.click(group("Moon").getByRole("button", { name: "Merge" }));
    expect(sent("/merge")).toEqual([]);
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(sent("/merge")).toEqual([]);
    await fireEvent.click(group("Moon").getByRole("button", { name: "Merge" }));
    await fireEvent.click(screen.getByRole("button", { name: "Merge and delete" }));
    await waitFor(() => expect(sent("/merge")).toEqual([{ groups: [{ keep: 1, merge: [2] }], recycle: true }]));
  });

  it("greys the Recycle Bin switch out, and says why, when no merge would leave a file", async () => {
    await open();
    expect((screen.getByRole("checkbox", { name: /Recycle Bin/ }) as HTMLInputElement).disabled).toBe(true);
    expect(screen.getByText(/no spare file on your computer/)).toBeTruthy();
  });

  it("says how many files went and how many stayed", () => {
    expect(mergedText(1, {})).toBe("Merged into one song");
    expect(mergedText(3, { recycled: 2, stayed: [{}] })).toBe("Merged copies of 3 songs; 2 files went to the Recycle Bin; 1 file couldn't go there and stayed");
  });

  it("asks before merging all, and leaves the maybes out", async () => {
    await open();
    await fireEvent.click(screen.getByRole("button", { name: "Merge all 2" }));
    expect(sent("/merge")).toEqual([]);
    await fireEvent.click(screen.getByRole("button", { name: "Merge all" }));
    await waitFor(() =>
      expect(sent("/merge")).toEqual([
        { groups: [{ keep: 1, merge: [2] }, { keep: 3, merge: [4, 5] }] },
      ]),
    );
  });

  it("remembers songs that aren't the same, all of them or one", async () => {
    await open(/^Possible matches/);
    expect(group("Star").getByText(/one is 7 seconds longer/)).toBeTruthy();
    expect(group("Star").queryByText("Not this one")).toBeNull();
    await fireEvent.click(group("Star").getByRole("button", { name: "Not duplicates" }));
    await waitFor(() => expect(sent("/dismiss")).toEqual([{ ids: [6, 7], dismissed: true }]));
    await fireEvent.click(screen.getByRole("tab", { name: /^Same song/ }));
    await waitFor(() => expect(group("Sun").getAllByText("Not this one")[2]).toHaveProperty("disabled", false));
    await fireEvent.click(group("Sun").getAllByText("Not this one")[2]);
    await waitFor(() => expect(sent("/dismiss")[1]).toEqual({ ids: [3, 4], from: 5, dismissed: true }));
  });

  it("swaps a video for its song, or merges when that song is there", async () => {
    await open(/^Music videos/);
    await fireEvent.click(screen.getByRole("button", { name: "Swap" }));
    await waitFor(() => expect(sent("/videos/swap")).toEqual([{ ids: [8] }]));
    const row = within(screen.getByText("Snow (Video)").closest("li")!);
    await waitFor(() => expect(row.getByRole("button", { name: "Merge" })).toHaveProperty("disabled", false));
    await fireEvent.click(row.getByRole("button", { name: "Merge" }));
    await waitFor(() => expect(sent("/merge")).toEqual([{ groups: [{ keep: 10, merge: [9] }] }]));
  });

  it("starts the checks only when asked", async () => {
    await open();
    expect(calls).toEqual([]);
    await fireEvent.click(await screen.findByRole("button", { name: "Compare" }));
    await fireEvent.click(screen.getByRole("tab", { name: /^Music videos/ }));
    await fireEvent.click(screen.getByRole("button", { name: "Check 3 songs" }));
    await waitFor(() => expect(sent("/videos/check")).toEqual([{ run: true }]));
    expect(sent("/sound")).toEqual([{ run: true }]);
  });
});

describe("words", () => {
  it("say why, and what each copy is", () => {
    expect(reasonText({ why: "lengths_differ", seconds: 1 })).toContain("a second longer");
    expect(factsText(copy(1, "a", { bitrate_kbps: 912, size_bytes: 32925286 }, true))).toBe("FLAC · 912 kbps · 31.4 MB");
    expect(factsText(copy(1, "a", { is_video: true }))).toBe("Streams a music video from YouTube");
  });
});
