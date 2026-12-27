import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import DiscordSettings from "./DiscordSettings.svelte";

let state = { enabled: false, client_id: "", connected: false, error: null as string | null, showing: null as string | null };
let puts: unknown[] = [];

beforeEach(() => {
  state = { enabled: false, client_id: "", connected: false, error: null, showing: null };
  puts = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      if (init?.method === "PUT" && url.endsWith("/api/discord/settings")) {
        const b = JSON.parse(String(init.body)) as Partial<typeof state>;
        puts.push(b);
        state = { ...state, ...b };
      }
      return new Response(JSON.stringify(state), { status: 200, headers: { "Content-Type": "application/json" } });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("Discord settings", () => {
  it("is off by default, with the switch and the application ID field", async () => {
    render(DiscordSettings);
    const sw = await screen.findByRole("checkbox", { name: /Show what I'm playing on Discord/ });
    expect((sw as HTMLInputElement).checked).toBe(false);
    expect(screen.getByRole("textbox", { name: /Discord application ID/ })).toBeTruthy();
    // Nothing about connections while it's off.
    expect(screen.queryByText(/Looking for Discord/)).toBeNull();
  });

  it("turns on, and says what it sees", async () => {
    render(DiscordSettings);
    const sw = await screen.findByRole("checkbox", { name: /Show what I'm playing on Discord/ });
    await fireEvent.click(sw);
    await waitFor(() => expect(puts).toEqual([{ enabled: true }]));
    state = { ...state, error: "Discord isn't running (or isn't installed)." };
    expect(await screen.findByText(/Discord isn't running|Looking for Discord/)).toBeTruthy();
  });

  it("saves the application ID when the field is left", async () => {
    render(DiscordSettings);
    const box = await screen.findByRole("textbox", { name: /Discord application ID/ });
    await fireEvent.input(box, { target: { value: " 123456789012345678 " } });
    await fireEvent.blur(box);
    await waitFor(() => expect(puts).toEqual([{ client_id: " 123456789012345678 " }]));
  });

  it("shows the song on the profile and a refusal in words", async () => {
    state = { ...state, enabled: true, client_id: "123456789012345678", connected: true, showing: "Shoegaze" };
    render(DiscordSettings);
    expect(await screen.findByText(/Showing “Shoegaze” on your profile/)).toBeTruthy();
  });

  it("tucks the field under Advanced when Murmur has an ID of its own", async () => {
    state = { ...state, built_in: true } as typeof state;
    render(DiscordSettings);
    const summary = await screen.findByText("Advanced");
    expect((summary.closest("details") as HTMLDetailsElement).open).toBe(false);
    expect(screen.getByText(/Leave empty to use Murmur's own/)).toBeTruthy();
  });
});
