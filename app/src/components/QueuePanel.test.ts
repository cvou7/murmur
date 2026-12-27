import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, createEvent, fireEvent, render, screen } from "@testing-library/svelte";
import QueuePanel from "./QueuePanel.svelte";
import { Player } from "../lib/player.svelte";
import type { PlayerView, QueueItem } from "../lib/types";

const item = (uid: number, title: string, autoplay = false): QueueItem => ({
  uid,
  kind: "stream",
  url: `https://www.youtube.com/watch?v=${uid}`,
  title,
  artist: "Someone",
  duration: 100,
  cover_url: null,
  ...(autoplay ? { autoplay } : {}),
});

function player(items: QueueItem[]) {
  const p = new Player();
  p.view = { current: items[0], index: 0 } as PlayerView;
  p.queue = items;
  return p;
}

beforeEach(() => {
  vi.stubGlobal(
    "ResizeObserver",
    class {
      observe() {}
      unobserve() {}
      disconnect() {}
    },
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("queue panel with Autoplay", () => {
  it("lists Autoplay's songs under their own heading, after yours", () => {
    render(QueuePanel, { player: player([item(1, "Now"), item(2, "Mine"), item(3, "Theirs", true)]), onClose: () => {} });
    const list = screen.getByRole("list", { name: "Up next" });
    expect(list.textContent!.indexOf("Mine")).toBeLessThan(list.textContent!.indexOf("Autoplay"));
    expect(list.textContent!.indexOf("Autoplay")).toBeLessThan(list.textContent!.indexOf("Theirs"));
    expect(screen.getByRole("button", { name: "Clear" })).toBeTruthy();
  });

  it("has nothing to clear when only Autoplay's songs wait", () => {
    render(QueuePanel, { player: player([item(1, "Now"), item(3, "Theirs", true)]), onClose: () => {} });
    expect(screen.queryByRole("button", { name: "Clear" })).toBeNull();
    expect(screen.queryByRole("heading", { name: "Up next" })).toBeNull();
    expect(screen.getByRole("heading", { name: "Autoplay" })).toBeTruthy();
  });

  it("takes one of Autoplay's songs as yours when it's dragged above the heading", async () => {
    vi.stubGlobal("fetch", vi.fn(async () => new Response("", { status: 200 })));
    const p = player([item(1, "Now"), item(2, "Mine"), item(3, "Theirs", true)]);
    const move = vi.spyOn(p, "move");
    render(QueuePanel, { player: p, onClose: () => {} });
    const dataTransfer = { setData() {}, getData: () => "", types: [], setDragImage() {} };
    const row = screen.getByText("Theirs").closest("[draggable]")!;
    const list = screen.getByRole("list", { name: "Up next" });
    await fireEvent.dragStart(row, { dataTransfer });
    // jsdom's drag events carry no pointer position.
    for (const event of [createEvent.dragOver(list, { dataTransfer }), createEvent.drop(list, { dataTransfer })]) {
      Object.defineProperty(event, "clientY", { value: 0 });
      await fireEvent(list, event);
    }
    expect(move).toHaveBeenCalledWith(3, 1, false);
  });

  it("keeps Autoplay's songs when the queue is cleared", async () => {
    const sent: unknown[] = [];
    vi.stubGlobal("fetch", vi.fn(async (_: unknown, init?: RequestInit) => {
      if (init?.body) sent.push(JSON.parse(String(init.body)));
      return new Response("", { status: 200 });
    }));
    const p = player([item(1, "Now"), item(2, "Mine"), item(3, "Theirs", true)]);
    let back: (() => unknown) | undefined;
    p.undo = { push: (_: string, undo: () => unknown) => (back = undo) } as never;
    await p.clear();
    await back!();
    const restored = sent.at(-1) as { items: { url: string }[]; at: number };
    expect(restored.items.map((i) => i.url)).toEqual(["https://www.youtube.com/watch?v=2"]);
    expect(restored.at).toBe(1);
  });
});
