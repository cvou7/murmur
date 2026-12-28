// Layouts kept by the backend, so backups hold them.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DEFAULT_LAYOUT, movePiece, setHidden, setTopPages, topPages } from "./layout";
import { LayoutStore } from "./layout.svelte";
import { View } from "./view.svelte";

/** What the backend has: undefined while it can't be reached. */
let backend: { layout: unknown } | undefined;
let puts: { current: { hidden: string[] }; saved: { name: string }[] }[];

beforeEach(() => {
  vi.useFakeTimers();
  localStorage.clear();
  backend = { layout: null };
  puts = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (_url: string, init?: RequestInit) => {
      if (!backend) throw new TypeError("no connection");
      if (init?.method !== "PUT") return new Response(JSON.stringify(backend), { status: 200 });
      backend = { layout: JSON.parse(String(init.body)) };
      puts.push(JSON.parse(String(init.body)));
      return new Response(null, { status: 204 });
    }),
  );
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

const hide = (s: LayoutStore, id: "bar.repeat" | "bar.shuffle") => s.set(setHidden(s.current, id, true), "Hid it");
const sent = () => vi.advanceTimersByTimeAsync(1000);
const other = { current: { hidden: ["bar.shuffle"] }, saved: [{ id: 4, name: "Evening", layout: {}, look: {} }] };

describe("layouts in the backend", () => {
  it("sends changes, many quick ones as one", async () => {
    const s = new LayoutStore(new View());
    await s.load();
    expect(puts).toHaveLength(0);
    for (let x = 0; x < 20; x++) s.setBox("panel.library", { x, y: 0, w: 300, h: 400 });
    s.keep();
    await sent();
    expect(puts).toHaveLength(1);
    expect(puts[0].saved[0].name).toBe("Layout 1");
  });

  it("takes over a restored backup's layouts, and opens with them next time", async () => {
    const s = new LayoutStore(new View());
    hide(s, "bar.repeat");
    await sent();
    backend = { layout: other };
    const next = new LayoutStore(new View());
    expect(next.current.hidden).toEqual(["bar.repeat"]);
    await next.load();
    expect(next.current.hidden).toEqual(["bar.shuffle"]);
    expect(next.saved.map((x) => x.name)).toEqual(["Evening"]);
    expect(new LayoutStore(new View()).current.hidden).toEqual(["bar.shuffle"]);
    await sent();
    expect(puts).toHaveLength(1);
  });

  it("takes over what the old Top bar setting asked for, once", async () => {
    const opened = async (allTabs: boolean, current: object) => {
      localStorage.clear();
      localStorage.setItem("strata.view", JSON.stringify({ allTabs }));
      backend = { layout: { current, saved: [] } };
      const s = new LayoutStore(new View());
      await s.load();
      await sent();
      return s;
    };
    const main = setTopPages(DEFAULT_LAYOUT, "main");
    const own = movePiece(main, "page.stats", "pages", null);
    expect(topPages((await opened(true, main)).current)).toBe("all");
    expect((await opened(false, own)).current).toEqual(own);
    const s = await opened(false, DEFAULT_LAYOUT);
    expect(topPages(s.current)).toBe("main");
    s.set(setTopPages(s.current, "all"), "All views");
    await sent();
    const next = new LayoutStore(new View());
    await next.load();
    expect(topPages(next.current)).toBe("all");
  });

  it("keeps the ones here when an older backup has none", async () => {
    const s = new LayoutStore(new View());
    hide(s, "bar.repeat");
    await sent();
    backend = { layout: null };
    const next = new LayoutStore(new View());
    await next.load();
    await sent();
    expect(next.current.hidden).toEqual(["bar.repeat"]);
    expect(puts.at(-1)!.current.hidden).toEqual(["bar.repeat"]);
    expect(puts).toHaveLength(2);
  });

  it("doesn't lose a change the backend missed", async () => {
    backend = undefined;
    const s = new LayoutStore(new View());
    await s.load();
    hide(s, "bar.repeat");
    await sent();
    backend = { layout: other };
    const next = new LayoutStore(new View());
    await next.load();
    await sent();
    expect(next.current.hidden).toEqual(["bar.repeat"]);
    expect(puts.at(-1)!.current.hidden).toEqual(["bar.repeat"]);
  });

  it("doesn't undo a change made before the answer comes", async () => {
    backend = { layout: other };
    const s = new LayoutStore(new View());
    const loading = s.load();
    hide(s, "bar.repeat");
    await loading;
    await sent();
    expect(s.current.hidden).toEqual(["bar.repeat"]);
    expect(puts.at(-1)!.current.hidden).toEqual(["bar.repeat"]);
  });

  it("sends what waits when the window closes", async () => {
    const s = new LayoutStore(new View());
    hide(s, "bar.repeat");
    s.stop();
    await vi.advanceTimersByTimeAsync(0);
    expect(puts).toHaveLength(1);
  });

  it("asks nothing with the module off", async () => {
    const s = new LayoutStore();
    await s.load();
    s.stop();
    await sent();
    expect(fetch).not.toHaveBeenCalled();
    expect(s.current).toBe(DEFAULT_LAYOUT);
  });
});
