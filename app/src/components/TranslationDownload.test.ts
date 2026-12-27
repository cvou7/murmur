import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import TranslationDownload from "./TranslationDownload.svelte";
import { LyricsStore } from "../lib/lyrics.svelte";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("translation download", () => {
  it("shows the size, downloads only when asked and closes once it's there", async () => {
    const posted: string[] = [];
    const model = { lang: "ja", name: "Japanese", size: 38e6, installed: false, downloaded: null, error: null };
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        if (init?.method === "POST") {
          posted.push(String(input));
          model.installed = true;
          return new Response(JSON.stringify(model));
        }
        return new Response(JSON.stringify({ models: [model] }));
      }),
    );
    const lyrics = new LyricsStore(false);
    lyrics.asking = "ja";
    render(TranslationDownload, { props: { lyrics, lang: "ja" } });
    await screen.findByText(/one-time download of 38 MB/);
    expect(posted).toEqual([]);
    await fireEvent.click(screen.getByRole("button", { name: "Download" }));
    await waitFor(() => expect(lyrics.asking).toBeNull());
    expect(posted).toHaveLength(1);
    expect(lyrics.fetching).toBe(1);
  });
});
