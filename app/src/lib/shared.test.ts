import { beforeEach, describe, expect, it, vi } from "vitest";
import { deleteNote, endedNote, presence, Shared, withWhom, type Friend, type SharedList } from "./shared.svelte";

const person = (name: string, more: Partial<Friend> = {}): Friend => ({
  id: name,
  name,
  me: false,
  role: "edit",
  left: false,
  online: false,
  direct: null,
  ...more,
});

const list = (more: Partial<SharedList> = {}): SharedList => ({
  id: "l1",
  playlist_id: 7,
  status: "on",
  title: "Mix",
  mine: false,
  can_edit: true,
  people: [person("Ana", { role: null }), person("Me", { me: true })],
  codes: 0,
  version: "1",
  ...more,
});

function setup() {
  const library = { changed: vi.fn(), notice: null as string | null };
  const playlists = { version: 0, locked: new Set<number>() };
  const shared = new Shared(library as never, playlists as never);
  const answer = async (...lists: SharedList[]) => {
    vi.stubGlobal("fetch", async () => new Response(JSON.stringify({ name: "Me", relay: true, lists })));
    await shared.load();
  };
  return { library, playlists, shared, answer };
}

beforeEach(() => vi.unstubAllGlobals());

describe("shared playlists", () => {
  it("names the friends, without the user or people who left", () => {
    const people = [person("Me", { me: true, role: null }), person("Ben"), person("Cam", { left: true })];
    expect(withWhom({ people })).toBe("Ben");
    expect(withWhom({ people: [...people, person("Dee")] })).toBe("Ben and Dee");
    expect(withWhom({ people: [...people, person("Dee"), person("Eli"), person("Flo")] })).toBe("Ben, Dee and 2 others");
    expect(withWhom({ people: people.slice(0, 1) })).toBe("");
  });

  it("says where people are", () => {
    expect(presence(person("Ben"))).toBe("Offline");
    expect(presence(person("Ben", { online: true, direct: true }))).toBe("Online");
    expect(presence(person("Ben", { online: true, direct: false }))).toBe("Online, through a relay");
  });

  it("says what ended and what deleting does", () => {
    expect(endedNote(list())).toBeNull();
    expect(endedNote(list({ status: "closed" }))).toContain("Ana stopped sharing");
    expect(endedNote(list({ status: "removed" }))).toContain("Ana took you out");
    // The user's own, stopped by them, and a code that didn't work.
    expect(endedNote(list({ status: "closed", mine: true }))).toBeNull();
    expect(endedNote(list({ status: "removed", playlist_id: null }))).toBeNull();
    expect(deleteNote(null)).toBeNull();
    expect(deleteNote(list())).toContain("leave");
    expect(deleteNote(list({ mine: true }))).toContain("stops sharing");
  });

  it("locks a playlist the user may only listen to", async () => {
    const { playlists, answer } = setup();
    await answer(list({ can_edit: false }));
    expect([...playlists.locked]).toEqual([7]);
    await answer(list({ can_edit: false, status: "removed" }));
    expect([...playlists.locked]).toEqual([]);
  });

  it("reloads the lists only when a playlist changed, not when a friend comes or goes", async () => {
    const { library, playlists, answer } = setup();
    await answer(list());
    await answer(list({ people: [person("Ana", { role: null, online: true })] }));
    expect(playlists.version).toBe(0);
    await answer(list({ version: "2" }));
    expect(playlists.version).toBe(1);
    expect(library.changed).toHaveBeenCalledTimes(1);
  });

  it("says when a join came through, and lists the ones that haven't", async () => {
    const { library, shared, answer } = setup();
    await answer(list({ status: "waiting", playlist_id: null, title: null }));
    expect(shared.pending).toHaveLength(1);
    expect(shared.of(7)).toBeNull();
    await answer(list());
    expect(shared.pending).toHaveLength(0);
    expect(library.notice).toBe("You're in Mix now");
    expect(shared.of(7)?.id).toBe("l1");
  });
});
