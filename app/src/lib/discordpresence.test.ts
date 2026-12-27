import { describe, expect, it, vi } from "vitest";
import { DiscordPresence } from "./discordpresence.svelte";
import type { Library } from "./library.svelte";

describe("the player bar's Discord switch", () => {
  it("reads the setting, flips it, and counts the change for Settings", async () => {
    let enabled = false;
    const calls: { method: string; body: any }[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (_url: string, init?: RequestInit) => {
        const body = init?.body ? JSON.parse(String(init.body)) : undefined;
        calls.push({ method: init?.method ?? "GET", body });
        if (body && "enabled" in body) enabled = body.enabled;
        return new Response(JSON.stringify({ enabled, client_id: "123456789012345678" }), { status: 200 });
      }),
    );
    const d = new DiscordPresence({ say: vi.fn() } as unknown as Library);
    await d.load();
    expect(d.hasId).toBe(true);
    expect(d.enabled).toBe(false);
    await d.toggle();
    expect(calls.at(-1)).toEqual({ method: "PUT", body: { enabled: true } });
    expect(d.enabled).toBe(true);
    expect(d.version).toBe(1);
  });

  it("knows when a list keeps the song playing off Discord", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn(async () => new Response(JSON.stringify({ enabled: true, client_id: "123456789012345678", hidden: { kind: "playlist", ref: 3 } }), { status: 200 })),
    );
    const d = new DiscordPresence({ say: vi.fn() } as unknown as Library);
    await d.load();
    expect(d.hidden).toEqual({ kind: "playlist", ref: 3 });
  });
});
