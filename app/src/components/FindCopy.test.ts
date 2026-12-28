// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import FindCopy from "./FindCopy.svelte";
import { lengthNote, type Resolve } from "../lib/resolve.svelte";

afterEach(cleanup);

const song = { track_id: 7, title: "pain", artist: "bleood", duration: 142 };
const copy = { id: "a", title: "pain", artists: ["bleood"], duration: 140, source_label: "YouTube", cover_url: null, link: "https://www.youtube.com/watch?v=aaaaaaaaaaa" };

function fake(over: Partial<Record<string, unknown>> = {}) {
  return {
    finding: song,
    searchCopies: vi.fn(async (_: number, q?: string) => ({ lookup_id: 3, query: q ?? "bleood pain", results: [copy], missed: ["SoundCloud"] })),
    pickCopy: vi.fn(async () => {}),
    ...over,
  };
}

describe("Find another copy", () => {
  it("searches when opened and moves the song only when one is picked", async () => {
    const resolve = fake();
    render(FindCopy, { resolve: resolve as unknown as Resolve, song });
    await screen.findByRole("button", { name: "Use this" });
    expect(resolve.searchCopies).toHaveBeenCalledWith(7, undefined);
    expect(screen.getByText("Same length")).toBeTruthy();
    expect(screen.getByText("SoundCloud didn't answer.")).toBeTruthy();
    expect(resolve.pickCopy).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole("button", { name: "Use this" }));
    expect(resolve.pickCopy).toHaveBeenCalledWith(song, 3, copy);
    expect(resolve.finding).toBeNull();
  });

  it("searches again with the words or link typed, and says why it couldn't", async () => {
    const resolve = fake();
    render(FindCopy, { resolve: resolve as unknown as Resolve, song });
    await screen.findByRole("button", { name: "Use this" });
    resolve.searchCopies.mockRejectedValueOnce(new Error("That link couldn't be opened."));
    const box = screen.getByRole("textbox", { name: "Search words or a link" });
    await fireEvent.input(box, { target: { value: "https://soundcloud.com/bleood/pain" } });
    await fireEvent.click(screen.getByRole("button", { name: "Search" }));
    expect(resolve.searchCopies).toHaveBeenLastCalledWith(7, "https://soundcloud.com/bleood/pain");
    expect((await screen.findByRole("alert")).textContent).toContain("couldn't be opened");
    expect(screen.queryByRole("button", { name: "Use this" })).toBeNull();
  });

  it("says how a copy's length differs", () => {
    expect(lengthNote(142, 1642)).toBe("25:00 longer");
    expect(lengthNote(142, 130)).toBe("12 s shorter");
    expect(lengthNote(null, 130)).toBeNull();
  });
});
