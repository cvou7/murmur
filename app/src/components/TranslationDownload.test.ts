import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import TranslationDownload from "./TranslationDownload.svelte";
import { LyricsStore } from "../lib/lyrics.svelte";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const english = { code: "en", name: "English", native: "English" };
const japanese = { code: "ja", name: "Japanese", native: "日本語" };
const russian = { code: "ru", name: "Russian", native: "Русский" };

/** The backend's models; each one asked for is there at once. */
function serve(models: { id: string; size: number; installed: boolean }[]) {
  const posted: string[] = [];
  const full = models.map((m) => ({ name: m.id, downloaded: null, error: null, ...m }));
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      if (init?.method === "POST") {
        const id = String(input).split("/").at(-1)!;
        posted.push(id);
        const m = full.find((m) => m.id === id)!;
        m.installed = true;
        return new Response(JSON.stringify(m));
      }
      return new Response(JSON.stringify({ models: full }));
    }),
  );
  return posted;
}

describe("translation download", () => {
  it("shows the size, downloads only when asked and closes once it's there", async () => {
    const posted = serve([{ id: "ja", size: 38e6, installed: false }]);
    const lyrics = new LyricsStore(false);
    const ask = { from: japanese, into: english, models: ["ja"] };
    lyrics.asking = ask;
    render(TranslationDownload, { props: { lyrics, ask } });
    await screen.findByText(/one-time download of 38 MB/);
    expect(screen.queryByText(/by way of English/)).toBeNull();
    expect(posted).toEqual([]);
    await fireEvent.click(screen.getByRole("button", { name: "Download" }));
    await waitFor(() => expect(lyrics.asking).toBeNull());
    expect(posted).toEqual(["ja"]);
    expect(lyrics.fetching).toBe(1);
  });

  it("is one download when it goes through English", async () => {
    const posted = serve([
      { id: "ja", size: 38e6, installed: false },
      { id: "en-ru", size: 25e6, installed: false },
      { id: "fr", size: 26e6, installed: false },
    ]);
    const lyrics = new LyricsStore(false);
    const ask = { from: japanese, into: russian, models: ["ja", "en-ru"] };
    lyrics.asking = ask;
    render(TranslationDownload, { props: { lyrics, ask } });
    await screen.findByText(/by way of English/);
    expect(screen.getByText(/one-time download of 63 MB/)).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Download" }));
    await waitFor(() => expect(lyrics.asking).toBeNull());
    expect(posted).toEqual(["ja", "en-ru"]);
  });
});
