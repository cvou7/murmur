import { render } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import FolderCover from "./FolderCover.svelte";

const tile = (i: number) => ({ track_id: i, has_file: false, cover_url: `https://x/${i}.jpg` });

describe("FolderCover", () => {
  it("keeps the placeholder for a folder with no covers", () => {
    const { container } = render(FolderCover, { covers: [] });
    expect(container.querySelector(".placeholder")).not.toBeNull();
    expect(container.querySelectorAll("img").length).toBe(0);
  });
  it("shows one cover alone", () => {
    const { container } = render(FolderCover, { covers: [tile(1)] });
    expect(container.querySelectorAll("img").length).toBe(1);
    expect(container.querySelector(".grid")).toBeNull();
  });
  it.each([2, 3])("shows just the first cover alone when there are only %i", (n) => {
    const { container } = render(FolderCover, { covers: Array.from({ length: n }, (_, i) => tile(i + 1)) });
    expect(container.querySelectorAll("img").length).toBe(1);
    expect(container.querySelector(".grid")).toBeNull();
  });
  it.each([4, 6])("makes a 2x2 grid from %i covers", (n) => {
    const { container } = render(FolderCover, { covers: Array.from({ length: n }, (_, i) => tile(i + 1)) });
    expect(container.querySelectorAll("img").length).toBe(4);
    expect(container.querySelector(".grid")).not.toBeNull();
  });
});
