import { afterEach, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/svelte";
import LyricsCard from "./LyricsCard.svelte";
import { LyricsStore } from "../lib/lyrics.svelte";
import { Player } from "../lib/player.svelte";
import type { PlayerView, QueueItem } from "../lib/types";

// A translation comes in as it's done, and leaving the song lets it go.

const song = (id: number) => ({ kind: "track", track_id: id, title: `Song ${id}`, artist: "Someone", duration: 100, uid: id, cover_url: null }) as QueueItem & { kind: "track" };
const ENGLISH = { code: "en", name: "English", native: "English" };
const CHINESE = { code: "zh", name: "Chinese", native: "中文" };
const progress = (state: string, lines: string[], done: number) => ({ id: 5, state, lines, done, total: 2, error: null });

let asked: string[] = [];
let answers: (() => Response)[] = [];
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status });

function open(id: number, offered = true) {
  const player = new Player();
  const item = song(id);
  player.view = { current: item, playing: true, loading: false, position: 1, duration: 100, stop_after: false } as PlayerView;
  vi.stubGlobal(
    "fetch",
    vi.fn(async (path: string) => {
      asked.push(path);
      if (path.includes("/translation/progress/")) return (answers.shift() ?? (() => json(progress("working", ["", ""], 0))))();
      if (path.includes("/song/translation"))
        return json({ state: "working", lines: ["", ""], from: ENGLISH, into: CHINESE, needs: [], progress: progress("working", ["", ""], 0) });
      const translation = offered && path.includes(`track_id=7`) ? { into: CHINESE, source: "machine", on: true, lines: [], hide: [] } : null;
      const lyrics = { synced: null, plain: "first\nsecond", instrumental: false, source: "lrclib", note: null };
      return json({ state: "found", lyrics, translation, want_search: false });
    }),
  );
  return { player, item, lyrics: new LyricsStore(false) };
}
const polls = () => asked.filter((p) => p.includes("/progress/")).length;

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  asked = [];
  answers = [];
});

it("fills the lines in as they're done, with how far it is", async () => {
  answers = [() => json(progress("working", ["第一", ""], 1)), () => json(progress("ready", ["第一", "第二"], 2))];
  render(LyricsCard, { props: open(7) });
  expect(await screen.findByText("第一")).toBeTruthy();
  expect(screen.getByRole("button", { name: /^Translating, 50%/ })).toBeTruthy();
  expect(await screen.findByText("第二")).toBeTruthy();
  expect(await screen.findByRole("button", { name: "Machine translation" })).toBeTruthy();
});

it("goes on when the run was let go meanwhile", async () => {
  answers = [() => json({ error: "that translation was stopped" }, 404), () => json(progress("ready", ["第一", "第二"], 2))];
  render(LyricsCard, { props: open(7) });
  expect(await screen.findByText("第二", {}, { timeout: 3000 })).toBeTruthy();
  expect(asked.filter((p) => p.includes("/song/translation"))).toHaveLength(2);
});

it("stops asking once another song plays", async () => {
  const props = open(7);
  const view = render(LyricsCard, { props });
  await vi.waitFor(() => expect(polls()).toBeGreaterThan(0));
  await view.rerender({ ...props, item: song(8) });
  await new Promise((r) => setTimeout(r, 50));
  const then = polls();
  await new Promise((r) => setTimeout(r, 700));
  expect(polls()).toBe(then);
});
