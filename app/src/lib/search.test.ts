import { describe, expect, it } from "vitest";
import { plainSearchError, resultStatus } from "./search";

describe("search result status", () => {
  const inLib = { library: { track_id: 1, downloaded: false } };
  it("reads library and download state", () => {
    expect(resultStatus({ library: null }, undefined).kind).toBe("none");
    expect(resultStatus(inLib, undefined)).toEqual({ kind: "streaming", label: "Streaming" });
    expect(resultStatus({ library: { track_id: 1, downloaded: true } }, undefined).kind).toBe("local");
    expect(resultStatus(inLib, { status: "downloading", progress: 0.42, error: null })).toEqual({
      kind: "downloading",
      label: "Downloading 42%",
      progress: 0.42,
      waiting: false,
    });
    expect(resultStatus(inLib, { status: "failed", progress: null, error: "x" }).kind).toBe("failed");
    // A download that finished since the search was answered.
    expect(resultStatus(inLib, { status: "done", progress: 1, error: null }).kind).toBe("local");
  });
});

describe("plainSearchError", () => {
  it("says a site couldn't be reached in plain words", () => {
    const raw =
      "YouTube Music search failed (error sending request for url (https://music.youtube.com/youtubei/v1/search)), and so did yt-dlp: Unable to download API page";
    expect(plainSearchError(raw, "YouTube Music")).toBe(
      "Couldn't reach YouTube Music. Check your internet connection or VPN, then search again.",
    );
  });

  it("explains YouTube's bot check", () => {
    expect(plainSearchError("ERROR: [youtube] x: Sign in to confirm you're not a bot")).toMatch(/not a bot.*VPN/);
  });

  it("keeps any other message as it is", () => {
    expect(plainSearchError("Only YouTube links are supported")).toBe("Only YouTube links are supported");
  });
});
