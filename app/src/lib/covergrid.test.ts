import { render } from "@testing-library/svelte";
import { expect, test } from "vitest";
import FolderCover from "../components/FolderCover.svelte";
import HeadCover from "../components/HeadCover.svelte";
import { coversToShow } from "./covergrid";

const songs = (...ids: number[]) => ids.map((track_id) => ({ track_id }));

test("a picture that repeats is drawn once, and the next one takes its place", () => {
  expect(coversToShow(songs(1, 1, 2, 3, 4))).toEqual(songs(1, 2, 3, 4));
  expect(coversToShow(songs(1, 1, 2, 3))).toEqual(songs(1));
  expect(coversToShow([])).toEqual([]);
});

test("a song's own cover and a chosen picture are different pictures", () => {
  const chosen = { track_id: 1, src: "/picture" };
  expect(coversToShow([chosen, ...songs(1, 2, 3)])).toEqual([chosen, ...songs(1, 2, 3)]);
});

test("a folder whose playlists start with the same song still shows", () => {
  const covers = songs(7, 7, 8, 9, 10);
  for (const Part of [FolderCover, HeadCover]) {
    const { container, unmount } = render(Part as typeof FolderCover, { covers });
    expect(container.querySelectorAll(".cover").length).toBeGreaterThanOrEqual(4);
    unmount();
  }
});
