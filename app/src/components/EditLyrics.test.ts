import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";
import EditLyrics from "./EditLyrics.svelte";
import LyricsCard from "./LyricsCard.svelte";
import { LyricsStore, type LyricsSong } from "../lib/lyrics.svelte";
import { Player } from "../lib/player.svelte";
import { Undo } from "../lib/undo.svelte";
import type { PlayerView, QueueItem } from "../lib/types";

const SONG: LyricsSong = { kind: "track", track_id: 7, title: "Song seven", artist: "Someone", duration: 100 };
const PLAYING = { ...SONG, uid: 1, cover_url: null } as QueueItem;

let calls: { method: string; url: string; body: any }[] = [];
let own: { text: string; time: number | null }[] | null = null;
let position = 0;
let note: string | null = null;
let auto: { installed: boolean; job: unknown } = { installed: true, job: null };

beforeEach(() => {
  calls = [];
  own = null;
  position = 0;
  note = null;
  auto = { installed: true, job: null };
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      const sent = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method, url, body: sent });
      let body: unknown = {};
      const site = { synced: null, plain: "first\nsecond\n\nthird", instrumental: false, source: "lrclib", note: null };
      const mine = () => ({ synced: null, plain: own!.map((l) => l.text).join("\n"), instrumental: false, source: "yours", note });
      const files = { supported: true, size: 130e6, installed: auto.installed, downloaded: null, error: null };
      if (url.includes("/autotime/needs")) body = files;
      else if (url.includes("/song/autotime")) {
        if (method === "POST") {
          const words = sent.lines as string[];
          auto.job = { state: "done", progress: 1, lines: words, times: [5, null, 20], error: null };
        }
        if (method === "DELETE") auto.job = null;
        body = { files, busy: false, job: auto.job };
      } else if (url.includes("/song/own")) {
        const before = own;
        if (method === "PUT") own = sent.lines;
        if (method === "DELETE") own = null;
        body = method === "GET" ? { own: own && { lines: own } } : { answer: {}, before };
      } else if (url.includes("/api/lyrics/song")) body = { state: "found", lyrics: own ? mine() : site, want_search: false };
      return new Response(JSON.stringify(body), { status: 200 });
    }),
  );
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function setup(playing = true) {
  const player = new Player();
  player.view = { current: playing ? PLAYING : null, playing, loading: false, position: 0, duration: 100, stop_after: false } as PlayerView;
  player.positionNow = () => position;
  const lyrics = new LyricsStore(false);
  lyrics.undo = new Undo();
  lyrics.editing = SONG;
  return { player, lyrics };
}
const put = () => calls.find((c) => c.method === "PUT")?.body.lines;
const press = (key: string) => fireEvent.keyDown(screen.getByRole("dialog"), { key });

describe("edit lyrics", () => {
  it("starts from the lyrics that show and saves what's written, with Undo", async () => {
    const { lyrics } = setup();
    render(EditLyrics, { props: { lyrics, player: null, song: SONG } });
    const box = (await screen.findByLabelText("Words")) as HTMLTextAreaElement;
    expect(box.value).toBe("first\nsecond\n\nthird");
    expect(screen.queryByRole("tab", { name: "Time it" })).toBeNull();
    expect((screen.getByRole("button", { name: "Save" }) as HTMLButtonElement).disabled).toBe(true);
    await fireEvent.input(box, { target: { value: "first\nmine" } });
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(lyrics.editing).toBeNull());
    expect(put()).toEqual([{ text: "first", time: null }, { text: "mine", time: null }]);
    expect(lyrics.undo!.toast?.text).toBe("Saved your lyrics for Song seven");
    await lyrics.undo!.undo();
    expect(calls.at(-1)).toMatchObject({ method: "DELETE" });
  });

  it("times each line with Space as the song plays", async () => {
    const { lyrics, player } = setup();
    const seek = vi.spyOn(player, "seek").mockResolvedValue(undefined as never);
    const toggle = vi.fn();
    window.addEventListener("keydown", toggle);
    render(EditLyrics, { props: { lyrics, player, song: SONG } });
    await screen.findByLabelText("Words");
    await fireEvent.click(screen.getByRole("tab", { name: "Time it" }));
    // Before it starts, the steps show, and Space starts the song.
    screen.getByText(/Listen for the large line/);
    await press(" ");
    await waitFor(() => expect(seek).toHaveBeenCalledWith(0));
    screen.getByText("Press Space when you hear the large line start.");
    position = 1.5;
    await press(" ");
    position = 3;
    await press(" ");
    position = 5;
    await press("s");
    // Too early: back to the last line, which plays again from before it.
    await press("Backspace");
    expect(seek.mock.lastCall![0]).toBeCloseTo(0.85);
    position = 3.4;
    await press(" ");
    position = 5;
    await press("s");
    position = 8;
    await press(" ");
    screen.getByText("3 of 3 lines timed");
    screen.getByText(/Every line is timed/);
    // None of it reached the player's own keys.
    expect(toggle).not.toHaveBeenCalled();
    window.removeEventListener("keydown", toggle);
    await fireEvent.click(screen.getByRole("button", { name: "third: 0.1 seconds later" }));
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(put()).toBeTruthy());
    expect(put()).toEqual([
      { text: "first", time: 1.35 },
      { text: "second", time: 3.25 },
      { text: "", time: 5 },
      { text: "third", time: 7.95 },
    ]);
  });

  it("taps only while this song plays, and puts it in the queue without losing the rest", async () => {
    const { lyrics, player } = setup();
    player.view!.current = { ...PLAYING, uid: 2, track_id: 8 } as QueueItem;
    render(EditLyrics, { props: { lyrics, player, song: SONG } });
    await screen.findByLabelText("Words");
    await fireEvent.click(screen.getByRole("tab", { name: "Time it" }));
    screen.getByText("0 of 3 lines timed");
    await fireEvent.click(screen.getByRole("button", { name: /Play the song and start/ }));
    // Still the other song: a tap times nothing.
    await press(" ");
    screen.getByText("0 of 3 lines timed");
    await waitFor(() => expect(calls.some((c) => c.url.endsWith("/stop-after"))).toBe(true));
    const sent = calls.filter((c) => c.method === "POST" && c.url.includes("/api/playback")).map((c) => c.url.split("/api/playback")[1]);
    expect(sent).toEqual(["/queue/next", "/next", "/stop-after"]);
  });

  it("moves to the very next line after retiming one, timed or not, and Start over can be taken back", async () => {
    const { lyrics, player } = setup();
    vi.spyOn(player, "seek").mockResolvedValue(undefined as never);
    own = [{ text: "first", time: 1 }, { text: "second", time: 5 }, { text: "third", time: 9 }];
    render(EditLyrics, { props: { lyrics, player, song: SONG } });
    await screen.findByLabelText("Words");
    await fireEvent.click(screen.getByRole("tab", { name: "Time it" }));
    screen.getByText(/Every line is timed/);
    await fireEvent.click(screen.getByRole("button", { name: "second" }));
    // Pressed before the line above came round again: nothing is lost.
    position = 0.5;
    await press(" ");
    screen.getByText("3 of 3 lines timed");
    position = 4;
    await press(" ");
    // The next line is up, though it has a time already, and keeps it.
    expect(screen.getByRole("dialog").querySelector("li.target")?.textContent).toContain("third");
    screen.getByText("3 of 3 lines timed");
    await fireEvent.click(screen.getByRole("button", { name: "Just listen" }));
    screen.getByText(/Every line is timed/);
    await fireEvent.click(screen.getByRole("button", { name: "Start over" }));
    screen.getByText("0 of 3 lines timed");
    await fireEvent.click(screen.getByRole("button", { name: "Put the times back" }));
    screen.getByText("3 of 3 lines timed");
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(put()?.[1]).toEqual({ text: "second", time: 3.85 }));
  });

  it("jumps back 5 seconds and times what's heard again, and plays a line that's moved", async () => {
    const { lyrics, player } = setup();
    const seek = vi.spyOn(player, "seek").mockResolvedValue(undefined as never);
    render(EditLyrics, { props: { lyrics, player, song: SONG } });
    await screen.findByLabelText("Words");
    await fireEvent.click(screen.getByRole("tab", { name: "Time it" }));
    await press(" ");
    for (position of [2, 6]) await press(" ");
    position = 8;
    await press("ArrowLeft");
    expect(seek).toHaveBeenLastCalledWith(3);
    // Landing just before a line leaves a second to get ready for it.
    position = 7;
    await press(" ");
    position = 11.5;
    await press("ArrowLeft");
    expect(seek.mock.lastCall![0]).toBeCloseTo(5.85);
    expect(screen.getByRole("dialog").querySelector("li.target")?.textContent).toContain("second");
    for (position of [7, 20]) await press(" ");
    screen.getByText(/Every line is timed/);
    // All timed: a jump loses nothing, and a click takes a line again.
    await press("ArrowLeft");
    screen.getByText("3 of 3 lines timed");
    expect(screen.queryByRole("button", { name: "second: time again" })).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "second" }));
    expect(seek.mock.lastCall![0]).toBeCloseTo(4.85);
    expect(screen.getByRole("dialog").querySelector("li.target")?.textContent).toContain("second");
    await fireEvent.click(screen.getByRole("button", { name: "second: 0.1 seconds earlier" }));
    await fireEvent.click(screen.getByRole("button", { name: "second: 0.1 seconds earlier" }));
    // Moved by hand instead: it plays, and Space waits for nothing.
    await waitFor(() => expect(seek.mock.lastCall![0]).toBeCloseTo(5.15));
    expect(screen.getByRole("dialog").querySelector("li.target")).toBeNull();
    screen.getByText("3 of 3 lines timed");
  });

  it("shifts the selected lines, all of them or some, without moving the song", async () => {
    const { lyrics, player } = setup();
    const seek = vi.spyOn(player, "seek").mockResolvedValue(undefined as never);
    render(EditLyrics, { props: { lyrics, player, song: SONG } });
    await fireEvent.input(await screen.findByLabelText("Words"), {
      target: { value: "[00:10.00]one\n[00:20.00]two\n[00:30.00]three" },
    });
    await fireEvent.click(screen.getByRole("tab", { name: "Time it" }));
    const times = () => screen.getAllByRole("button", { name: /^Select .* at / }).map((b) => b.textContent);

    // Nothing moves until lines are selected.
    const later = () => screen.getByRole("button", { name: "Selected lines 1 seconds later" });
    expect((later() as HTMLButtonElement).disabled).toBe(true);
    await fireEvent.click(screen.getByRole("button", { name: "Select all" }));
    await fireEvent.click(later());
    expect(times()).toEqual(["0:11.0", "0:21.0", "0:31.0"]);

    await fireEvent.click(screen.getByRole("button", { name: "Select none" }));
    await fireEvent.click(screen.getByRole("button", { name: "Select two at 0:21.0" }));
    await fireEvent.click(screen.getByRole("button", { name: "three" }), { shiftKey: true });
    screen.getByText("2 selected");
    await press("-");
    expect(times()).toEqual(["0:11.0", "0:20.9", "0:30.9"]);

    await fireEvent.keyDown(window, { key: "a", ctrlKey: true });
    screen.getByText("3 selected");
    await press("+");
    expect(times()).toEqual(["0:11.1", "0:21.0", "0:31.0"]);
    // Escape lets go of the lines first, not the editor.
    await press("Escape");
    screen.getByText("Or click times to pick lines.");
    expect(seek).not.toHaveBeenCalled();
  });

  it("asks before leaving unsaved work", async () => {
    const { lyrics } = setup();
    render(EditLyrics, { props: { lyrics, player: null, song: SONG } });
    await fireEvent.input(await screen.findByLabelText("Words"), { target: { value: "x" } });
    await press("Escape");
    screen.getByText("Leave without saving?");
    expect(lyrics.editing).not.toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Don't save" }));
    expect(lyrics.editing).toBeNull();
    expect(put()).toBeUndefined();
  });

  it("shows the user's lyrics in Now Playing as soon as they're saved, and the site's once removed", async () => {
    const { lyrics, player } = setup();
    render(LyricsCard, { props: { lyrics, player, item: PLAYING } });
    const card = await screen.findByRole("region", { name: "Lyrics" });
    await within(card).findByText("Source: LRCLIB");
    await fireEvent.click(within(card).getByRole("button", { name: "Edit" }));
    expect(lyrics.editing).toMatchObject({ track_id: 7 });
    await lyrics.setOwn(SONG, [{ text: "only mine", time: null }]);
    await within(card).findByText("Added by you");
    await within(card).findByText("only mine");
    note = "edited";
    await lyrics.setOwn(SONG, [{ text: "first", time: null }]);
    await within(card).findByText("Edited by you");
    await lyrics.setOwn(SONG, null);
    await within(card).findByText("Source: LRCLIB");
  });

  it("puts automatic times on the lines it's sure of and says so when saving", async () => {
    const { lyrics, player } = setup();
    render(EditLyrics, { props: { lyrics, player, song: SONG } });
    await fireEvent.click(await screen.findByRole("tab", { name: "Time it" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Time it automatically" }));
    await screen.findByText(/Timed 2 of 3 lines/);
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(lyrics.editing).toBeNull());
    const saved = calls.find((c) => c.method === "PUT")!.body;
    expect(saved.auto).toBe(true);
    expect(saved.lines.filter((l: { text: string }) => l.text).map((l: { time: number | null }) => l.time)).toEqual([5, null, 20]);
  });

  it("shows the download's size before anything is fetched", async () => {
    const { lyrics, player } = setup();
    auto.installed = false;
    render(EditLyrics, { props: { lyrics, player, song: SONG } });
    await fireEvent.click(await screen.findByRole("tab", { name: "Time it" }));
    // Asked for these words: each language has its own model.
    await screen.findByText(/one-time download of 130 MB/);
    expect(calls.find((c) => c.url.includes("/autotime/needs"))!.body.lines).toEqual(["first", "second", "third"]);
    expect(calls.some((c) => c.url.includes("/autotime/files"))).toBe(false);
  });
});
