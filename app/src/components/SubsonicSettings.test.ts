import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import SubsonicSettings from "./SubsonicSettings.svelte";

const off = {
  enabled: false,
  username: "murmur",
  password: "",
  port: 8644,
  reach: "home",
  streaming: true,
  listening: false,
  problem: null as string | null,
  addresses: ["http://192.168.1.20:8644"],
  vpn_addresses: ["http://100.101.7.9:8644"],
  reading: 0,
  last_app: null as { app: string; at: number } | null,
};
let state = { ...off };
let sent: unknown[] = [];

beforeEach(() => {
  state = { ...off };
  sent = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      if (init?.method === "PUT" && url.endsWith("/api/subsonic/settings")) {
        const b = JSON.parse(String(init.body)) as Partial<typeof state>;
        sent.push(b);
        state = { ...state, ...b };
        if (state.enabled && !state.password) state.password = "abcd-efgh-jkmn-pqrs";
      }
      if (init?.method === "POST" && url.endsWith("/api/subsonic/password")) state.password = "tuvw-xyza-bcde-fghj";
      return new Response(JSON.stringify(state), { status: 200, headers: { "Content-Type": "application/json" } });
    }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const toggle = (name: RegExp) => screen.findByRole("checkbox", { name });

describe("Phone app settings", () => {
  it("is off by default and shows only the switch", async () => {
    render(SubsonicSettings);
    expect(((await toggle(/Let phone apps connect/)) as HTMLInputElement).checked).toBe(false);
    expect(screen.queryByText(/192\.168/)).toBeNull();
    expect(screen.queryByRole("textbox")).toBeNull();
  });

  it("turns on and shows what to type into the app", async () => {
    render(SubsonicSettings);
    await fireEvent.click(await toggle(/Let phone apps connect/));
    expect(await screen.findByText("http://192.168.1.20:8644")).toBeTruthy();
    expect(sent).toEqual([{ enabled: true }]);
    expect((screen.getByRole("textbox", { name: "Username" }) as HTMLInputElement).value).toBe("murmur");
    const password = () => (screen.getByRole("textbox", { name: "Password" }) as HTMLInputElement).value;
    expect(password()).toBe("abcd-efgh-jkmn-pqrs");
    await fireEvent.click(screen.getByRole("button", { name: "New password" }));
    await waitFor(() => expect(password()).toBe("tuvw-xyza-bcde-fghj"));
  });

  it("stays on the home network until the user says otherwise", async () => {
    state = { ...state, enabled: true, password: "abcd-efgh-jkmn-pqrs" };
    render(SubsonicSettings);
    const outside = await toggle(/outside your home network/);
    expect((outside as HTMLInputElement).checked).toBe(false);
    expect(screen.queryByText(/100\.101/)).toBeNull();
    await fireEvent.click(outside);
    await waitFor(() => expect(sent).toEqual([{ reach: "anywhere" }]));
    // Then the address that works away from home is there too.
    expect(await screen.findByText("http://100.101.7.9:8644")).toBeTruthy();
  });

  it("says why it isn't listening, and refuses a port that can't be", async () => {
    state = { ...state, enabled: true, problem: "Another program is using port 8644. Pick another port." };
    render(SubsonicSettings);
    expect(await screen.findByText(/Another program is using port 8644/)).toBeTruthy();
    const port = screen.getByRole("textbox", { name: "Port" });
    await fireEvent.input(port, { target: { value: "80" } });
    await fireEvent.blur(port);
    expect(await screen.findByRole("alert")).toBeTruthy();
    expect(sent).toEqual([]);
  });
});
