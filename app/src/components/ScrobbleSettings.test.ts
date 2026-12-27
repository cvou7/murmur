import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import ScrobbleSettings from "./ScrobbleSettings.svelte";
import type { View } from "../lib/view.svelte";

const BASE = {
  configured: false,
  connected: false,
  user: null,
  scrobble: true,
  now_playing: true,
  queue: { pending: 0, not_sent: 0 },
  not_sent: [],
  error: null,
  history: { count: 0, newest: null },
  fetch: { state: "idle", page: 0, pages: 0, fetched: 0, error: null },
  last_import: null,
};

let state: Record<string, unknown>;
let calls: { method: string; url: string; body: any }[] = [];
const view = { go: vi.fn() } as unknown as View;

beforeEach(() => {
  state = { ...BASE };
  calls = [];
  vi.stubGlobal("open", vi.fn());
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, url, body });
      const json = (v: unknown, status = 200) => new Response(JSON.stringify(v), { status });
      if (url === "/api/lastfm/credentials") {
        state = { ...state, configured: true };
        return json(state);
      }
      if (url === "/api/lastfm/connect/start") return json({ url: "https://www.last.fm/api/auth/?api_key=k&token=t" });
      if (url === "/api/lastfm/connect/finish") {
        state = { ...state, connected: true, user: "listener" };
        return json(state);
      }
      if (url === "/api/lastfm/settings") {
        state = { ...state, ...body };
        return json(state);
      }
      if (url === "/api/lastfm/disconnect") {
        state = { ...BASE, configured: true };
        return json(state);
      }
      return json(state);
    }),
  );
});

afterEach(cleanup);

describe("Scrobbling services in Settings", () => {
  it("asks for the key first, then connects through the browser, then shows the switches", async () => {
    render(ScrobbleSettings, { view, service: "lastfm", importOn: true });
    await screen.findByPlaceholderText("API key");
    const save = screen.getByRole("button", { name: "Save" }) as HTMLButtonElement;
    expect(save.disabled).toBe(true);
    await fireEvent.input(screen.getByLabelText("Last.fm API key"), { target: { value: "a".repeat(32) } });
    await fireEvent.input(screen.getByLabelText("Last.fm shared secret"), { target: { value: "b".repeat(32) } });
    await fireEvent.click(save);
    await fireEvent.click(await screen.findByRole("button", { name: "Connect to Last.fm" }));
    // Only Last.fm's own sign-in page is opened.
    await waitFor(() => expect(window.open).toHaveBeenCalledWith("https://www.last.fm/api/auth/?api_key=k&token=t", "_blank", "noopener"));
    await fireEvent.click(await screen.findByRole("button", { name: "I've allowed it" }));
    expect(await screen.findByText("listener")).toBeTruthy();
    expect(screen.getByText("Scrobble")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Import my history…" })).toBeTruthy();
    // The secret never comes back out of the page.
    expect(document.body.textContent).not.toContain("b".repeat(32));
  });

  it("says Last.fm needs Pro, and offers ListenBrainz with just a token", async () => {
    render(ScrobbleSettings, { view, service: "lastfm" });
    expect(await screen.findByText(/Last\.fm Pro/)).toBeTruthy();
    cleanup();
    state = { ...BASE };
    render(ScrobbleSettings, { view, service: "listenbrainz", importOn: true });
    expect(await screen.findByText(/Last\.fm\s+importer/)).toBeTruthy();
    const connectBtn = screen.getByRole("button", { name: "Connect" }) as HTMLButtonElement;
    expect(connectBtn.disabled).toBe(true);
    await fireEvent.input(screen.getByLabelText("ListenBrainz user token"), { target: { value: "t".repeat(36) } });
    state = { ...BASE, configured: true, connected: true, user: "listener" };
    await fireEvent.click(connectBtn);
    await waitFor(() => expect(calls.find((c) => c.url === "/api/listenbrainz/token")?.body).toEqual({ token: "t".repeat(36) }));
    expect(await screen.findByText("listener")).toBeTruthy();
    expect(document.body.textContent).not.toContain("t".repeat(36));
  });

  it("turns scrobbling off with its switch", async () => {
    state = { ...BASE, configured: true, connected: true, user: "listener" };
    render(ScrobbleSettings, { view, service: "lastfm" });
    const box = (await screen.findByLabelText(/Scrobble/)) as HTMLInputElement;
    expect(box.checked).toBe(true);
    await fireEvent.click(box);
    await waitFor(() => expect(calls.find((c) => c.url === "/api/lastfm/settings")?.body).toEqual({ scrobble: false }));
  });

  it("shows plays waiting to be sent and what Last.fm didn't take", async () => {
    state = {
      ...BASE,
      configured: true,
      connected: true,
      user: "listener",
      queue: { pending: 3, not_sent: 1 },
      error: "Couldn't reach Last.fm: offline. Plays wait in the queue and are sent later.",
      not_sent: [{ ts: 1_700_000_000, artist: "X", title: "Y", note: "Artist was ignored" }],
    };
    render(ScrobbleSettings, { view, service: "lastfm" });
    expect(await screen.findByText(/3 plays are waiting/)).toBeTruthy();
    expect(screen.getByText(/offline/)).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Show" }));
    expect(screen.getByText(/Artist was ignored/)).toBeTruthy();
  });

  it("asks before disconnecting", async () => {
    state = { ...BASE, configured: true, connected: true, user: "listener" };
    render(ScrobbleSettings, { view, service: "lastfm" });
    await fireEvent.click(await screen.findByRole("button", { name: "Disconnect" }));
    expect(calls.some((c) => c.url === "/api/lastfm/disconnect")).toBe(false);
    const buttons = await screen.findAllByRole("button", { name: "Disconnect" });
    await fireEvent.click(buttons[buttons.length - 1]);
    await waitFor(() => expect(calls.some((c) => c.url === "/api/lastfm/disconnect")).toBe(true));
  });
});
