import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import Shell from "../components/Shell.svelte";
import { whyText, type Leftover } from "../lib/leftovers.svelte";
import { View } from "../lib/view.svelte";

class FakeEventSource {
  static CLOSED = 2;
  readyState = 1;
  onopen: (() => void) | null = null;
  onerror: (() => void) | null = null;
  addEventListener() {}
  close() {}
}

const file = (name: string, extra: Partial<Leftover> = {}): Leftover => ({
  path: `D:\\Music\\${name}`,
  size: 1048576,
  why: "removed",
  song: null,
  kept: false,
  ...extra,
});
const moon = { id: 1, title: "Moon", artist: "Otuka" };

let calls: { url: string; body: unknown }[] = [];
let files: Leftover[] = [];

beforeEach(() => {
  localStorage.clear();
  calls = [];
  files = [file("a.flac", { why: "merged", song: moon }), file("b.mp3"), file("c.mp3", { kept: true })];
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
      const sent = init?.body ? JSON.parse(String(init.body)) : undefined;
      if ((init?.method ?? "GET") !== "GET") calls.push({ url: url.split("/leftovers/")[1] ?? url, body: sent });
      let body: unknown = { tracks: [], total: 0 };
      if (url.endsWith("/check")) body = { missing: [] };
      else if (url.endsWith("/leftovers")) body = { files };
      else if (url.endsWith("/delete")) {
        files = files.filter((f) => !sent.paths.includes(f.path));
        body = { undo: 7, deleted: sent.paths.length, failed: [] };
      } else if (url.endsWith("/undo/7")) body = { back: 1, files_missing: 0 };
      else if (url.endsWith("/add")) body = { track_ids: [5], failed: [] };
      else if (url.endsWith("/leave")) body = { changed: 1 };
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

async function open() {
  const v = new View();
  v.openResolve("files");
  render(Shell, { view: v, modules: ["library"] });
  await screen.findByText("a.flac");
}
const row = (name: string) => within(screen.getByText(name).closest("li")!);

describe("leftover files", () => {
  it("lists them with the reason, and sets aside the ones left alone", async () => {
    await open();
    expect(row("a.flac").getByText("Merged into “Moon” by Otuka")).toBeTruthy();
    expect(row("b.mp3").getByText("You removed its song from your library")).toBeTruthy();
    expect(screen.queryByText("c.mp3")).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Show 1 file you left where it is" }));
    await fireEvent.click(row("c.mp3").getByRole("button", { name: "List it again" }));
    await waitFor(() => expect(calls).toEqual([{ url: "leave", body: { paths: ["D:\\Music\\c.mp3"], leave: false } }]));
  });

  it("asks before deleting, and Undo brings the file back", async () => {
    await open();
    await fireEvent.click(row("b.mp3").getByRole("button", { name: "Delete…" }));
    expect(calls).toEqual([]);
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(calls).toEqual([]);
    await fireEvent.click(row("b.mp3").getByRole("button", { name: "Delete…" }));
    await fireEvent.click(screen.getByRole("button", { name: "Delete file" }));
    await waitFor(() => expect(calls).toEqual([{ url: "delete", body: { paths: ["D:\\Music\\b.mp3"] } }]));
    await waitFor(() => expect(screen.queryByText("b.mp3")).toBeNull());
    await fireEvent.click(await screen.findByRole("button", { name: "Undo" }));
    await waitFor(() => expect(calls[1].url).toBe("undo/7"));
  });

  it("selects them all, without the ones left alone", async () => {
    await open();
    await fireEvent.click(screen.getByRole("checkbox", { name: "Select all (2 files, 2.0 MB)" }));
    const bar = within(screen.getByText("2 files, 2.0 MB selected").closest("div")!);
    await fireEvent.click(bar.getByRole("button", { name: "Add back" }));
    await waitFor(() => expect(calls).toEqual([{ url: "add", body: { paths: ["D:\\Music\\a.flac", "D:\\Music\\b.mp3"] } }]));
  });

  it("has words for a song that has left since", () => {
    expect(whyText(file("x", { why: "merged" }))).toMatch(/has left your library since/);
    expect(whyText(file("x", { why: "swapped", song: moon }))).toBe("“Moon” by Otuka plays another file now");
  });
});
