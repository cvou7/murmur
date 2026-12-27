import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { Privacy, PRIVACY_CONTEXT } from "./privacy.svelte";
import PrivacySettings from "../components/PrivacySettings.svelte";
import { songMenu, type MenuSong } from "./songmenu";
import type { Library } from "./library.svelte";

let state = { songs: [] as { id: number; title: string; artist: string | null }[], folders: [] as string[], playlists: [] as number[] };
let calls: { method: string; url: string; body: any }[] = [];
const library = { say: vi.fn(), downloadsOn: false } as unknown as Library;

beforeEach(() => {
  cleanup();
  state = { songs: [], folders: [], playlists: [] };
  calls = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      const body = init?.body ? JSON.parse(String(init.body)) : undefined;
      calls.push({ method: init?.method ?? "GET", url, body });
      if (body) {
        const { kind, refs, excluded } = body;
        if (kind === "song") {
          const ids = refs.map(Number);
          state.songs = excluded
            ? [...state.songs, ...ids.filter((i: number) => !state.songs.some((s) => s.id === i)).map((id: number) => ({ id, title: `Song ${id}`, artist: "A" }))]
            : state.songs.filter((s) => !ids.includes(s.id));
        } else if (kind === "folder") {
          state.folders = excluded ? [...state.folders, ...refs] : state.folders.filter((f) => !refs.includes(f));
        } else {
          const ids = refs.map(Number);
          state.playlists = excluded ? [...state.playlists, ...ids] : state.playlists.filter((i) => !ids.includes(i));
        }
      }
      return new Response(JSON.stringify(state), { status: 200 });
    }),
  );
});

const song = (id: number | null): MenuSong => ({
  title: "S", artist: "A", duration: 100, spec: id ? { track_id: id } : null, trackId: id, song: null, url: null, cover: null, hasFile: false, canDownload: false, save: null,
});

describe("keeping songs out of scrobbles", () => {
  it("shows the state in the song menu and flips it", async () => {
    const p = new Privacy(library);
    await p.load();
    const menu = () => songMenu([song(5)], { player: null, library, playlists: null, later: null, privacy: p }).filter((e) => "label" in e && e.label === "Don't scrobble");
    expect(menu()).toHaveLength(1);
    expect((menu()[0] as any).on).toBe(false);
    await (menu()[0] as any).run();
    await waitFor(() => expect(calls.at(-1)?.body).toEqual({ scope: "scrobble", kind: "song", refs: ["5"], excluded: true }));
    await waitFor(() => expect((menu()[0] as any).on).toBe(true));
    await (menu()[0] as any).run();
    await waitFor(() => expect(calls.at(-1)?.body.excluded).toBe(false));
  });

  it("keeps Discord's list apart: its own menu item and its own scope", async () => {
    const p = new Privacy(library);
    p.also = new Privacy(library, "discord");
    const labels = songMenu([song(5)], { player: null, library, playlists: null, later: null, privacy: p }).flatMap((e) => ("label" in e ? [e.label] : []));
    expect(labels).toEqual(expect.arrayContaining(["Don't scrobble", "Don't show on Discord"]));
    const item = songMenu([song(5)], { player: null, library, playlists: null, later: null, privacy: p }).find((e) => "label" in e && e.label === "Don't show on Discord") as any;
    await item.run();
    await waitFor(() => expect(calls.at(-1)?.body).toEqual({ scope: "discord", kind: "song", refs: ["5"], excluded: true }));
    expect(p.song(5)).toBe(false);
  });

  it("is on only when every picked song is kept out, and leaves no trace when off", async () => {
    const p = new Privacy(library);
    await p.set("song", [1], true);
    const item = songMenu([song(1), song(2)], { player: null, library, playlists: null, later: null, privacy: p }).find((e) => "label" in e && e.label === "Don't scrobble") as any;
    expect(item.on).toBe(false);
    await item.run();
    await waitFor(() => expect(calls.at(-1)?.body.refs).toEqual(["1", "2"]));
    const none = songMenu([song(1)], { player: null, library, playlists: null, later: null });
    expect(none.some((e) => "label" in e && e.label === "Don't scrobble")).toBe(false);
  });

  it("lists everything kept out in Settings, with a way to undo each", async () => {
    const p = new Privacy(library);
    state = { songs: [{ id: 3, title: "Secret", artist: "Me" }], folders: ["D:\\Private"], playlists: [9] };
    await p.load();
    render(PrivacySettings, { context: new Map([[PRIVACY_CONTEXT, p]]) });
    expect(screen.getByText(/Secret/)).toBeTruthy();
    expect(screen.getByText("D:\\Private")).toBeTruthy();
    expect(screen.getByText(/Playlist 9/)).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Scrobble Secret again" }));
    await waitFor(() => expect(calls.at(-1)?.body).toEqual({ scope: "scrobble", kind: "song", refs: ["3"], excluded: false }));
    await fireEvent.input(screen.getByLabelText("Folder to keep out of scrobbles"), { target: { value: "D:\\More" } });
    await fireEvent.click(screen.getByRole("button", { name: "Add folder" }));
    await waitFor(() => expect(calls.at(-1)?.body).toEqual({ scope: "scrobble", kind: "folder", refs: ["D:\\More"], excluded: true }));
  });
});
