import { afterEach, beforeEach, expect, it, vi } from "vitest";
import conf from "../../src-tauri/tauri.conf.json";
import { setBaseUrl } from "./api";
import { Commands } from "./commands";
import { Player } from "./player.svelte";

class FakeSocket {
  static last: FakeSocket;
  readyState = 0;
  sent: { id: number; path: string; body: unknown }[] = [];
  onmessage: ((e: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor(public url: string) {
    FakeSocket.last = this;
  }
  send(d: string) {
    this.sent.push(JSON.parse(d));
  }
  close() {
    this.readyState = 3;
    this.onclose?.();
  }
  answer(id: number, status: number, body: unknown = null) {
    this.onmessage?.({ data: JSON.stringify({ id, status, body }) });
  }
}

const fetched = vi.fn(async () => new Response(null, { status: 204 }));
beforeEach(() => {
  setBaseUrl("http://127.0.0.1:8643");
  vi.stubGlobal("WebSocket", FakeSocket);
  vi.stubGlobal("fetch", fetched);
  fetched.mockClear();
});
afterEach(() => vi.unstubAllGlobals());

it("uses plain requests until the socket is open, then only the socket", async () => {
  const c = new Commands("/api/playback");
  c.start();
  expect(FakeSocket.last.url).toBe("ws://127.0.0.1:8643/api/playback/commands");
  await c.send("/next");
  expect(fetched).toHaveBeenCalledTimes(1);

  FakeSocket.last.readyState = 1;
  const played = c.send("/play", { items: [] });
  const paused = c.send("/pause");
  expect(FakeSocket.last.sent.map((m) => m.path)).toEqual(["/play", "/pause"]);
  FakeSocket.last.answer(1, 404, { error: "no track 5" });
  FakeSocket.last.answer(2, 204);
  await expect(played).rejects.toMatchObject({ status: 404, message: "No track 5" });
  await paused;
  expect(fetched).toHaveBeenCalledTimes(1);
  c.stop();
});

it("a command under way when the backend goes away fails, and the next is a plain request", async () => {
  const c = new Commands("/api/playback");
  c.start();
  FakeSocket.last.readyState = 1;
  const lost = c.send("/next");
  FakeSocket.last.close();
  await expect(lost).rejects.toMatchObject({ status: 0 });
  await c.send("/next");
  expect(fetched).toHaveBeenCalledTimes(1);
  c.stop();
});

it("the installed app may open the socket", () => {
  const connect = conf.app.security.csp.split(";").find((d: string) => d.trim().startsWith("connect-src"));
  expect(connect).toContain("ws://127.0.0.1:*");
});

it("a slower older pick gives way to a newer one", async () => {
  const p = new Player();
  const album = p.picking();
  expect(album()).toBe(true);
  await p.playItems([{ track_id: 1 }]);
  expect(album()).toBe(false);
});
