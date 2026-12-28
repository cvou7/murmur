import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import ExtensionSettings from "./ExtensionSettings.svelte";
import { BrowserAdds } from "../lib/browseradds";

let state: { browsers: { id: number; name: string; connected_at: string }[]; waiting: boolean; changes: number };
let calls: string[];

beforeEach(() => {
  state = { browsers: [], waiting: false, changes: 0 };
  calls = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const path = new URL(String(input), "http://x").pathname;
      const method = init?.method ?? "GET";
      calls.push(`${method} ${path}`);
      let body: unknown = state;
      if (method === "POST") {
        state = { ...state, waiting: true };
        body = { code: "042137" };
      }
      if (method === "DELETE") {
        if (path.endsWith("/code")) state = { ...state, waiting: false };
        else state = { ...state, browsers: [] };
        return new Response(null, { status: 204 });
      }
      return new Response(JSON.stringify(body), { status: 200, headers: { "Content-Type": "application/json" } });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("Browser extension settings", () => {
  it("shows a code, then the browser that used it", async () => {
    render(ExtensionSettings);
    await fireEvent.click(await screen.findByRole("button", { name: "Connect a browser…" }));
    expect(await screen.findByText("042 137")).toBeTruthy();
    state = { ...state, waiting: false, browsers: [{ id: 1, name: "Chrome", connected_at: "2026-12-24T10:00:00Z" }] };
    expect(await screen.findByText("Connected.", {}, { timeout: 4000 })).toBeTruthy();
    expect(screen.queryByText("042 137")).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Disconnect Chrome" }));
    await waitFor(() => expect(calls).toContain("DELETE /api/extension/browsers/1"));
  });

  it("drops the code when the screen closes", async () => {
    const { unmount } = render(ExtensionSettings);
    await fireEvent.click(await screen.findByRole("button", { name: "Connect a browser…" }));
    await screen.findByText("042 137");
    unmount();
    expect(calls).toContain("DELETE /api/extension/code");
  });
});

describe("songs added from the browser", () => {
  it("reloads the lists on focus only when something was added", async () => {
    const added = vi.fn();
    const adds = new BrowserAdds(added);
    adds.start();
    await waitFor(() => expect(calls.length).toBe(1));
    await adds.check();
    expect(added).not.toHaveBeenCalled();
    state = { ...state, changes: 1 };
    window.dispatchEvent(new Event("focus"));
    await waitFor(() => expect(added).toHaveBeenCalledTimes(1));
    adds.stop();
  });
});
