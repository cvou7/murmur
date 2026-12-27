import { describe, expect, it, vi } from "vitest";

const sent: number[] = [];
const pending: Array<() => void> = [];
vi.mock("./api", async (orig) => ({
  ...(await orig<typeof import("./api")>()),
  post: vi.fn((_path: string, body: { volume: number }) => {
    sent.push(body.volume);
    return new Promise<void>((r) => pending.push(r));
  }),
}));

const { Player } = await import("./player.svelte");

describe("volume while dragging", () => {
  it("sends one request at a time, skipping straight to the latest value", async () => {
    const p = new Player();
    p.view = { volume: 80 } as unknown as NonNullable<typeof p.view>;
    for (const v of [70, 60, 50, 40]) void p.setVolume(v);
    expect(sent).toEqual([70]);
    expect(p.view!.volume).toBe(40);
    pending.shift()!();
    await vi.waitFor(() => expect(sent).toEqual([70, 40]));
    pending.shift()!();
    await vi.waitFor(() => expect(pending.length).toBe(0));
    expect(sent).toEqual([70, 40]);
  });
});
