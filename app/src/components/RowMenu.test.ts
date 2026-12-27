import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import { tick } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import ListTools from "./ListTools.svelte";

afterEach(cleanup);

/** A real click: the press, the release, then the click. */
async function click(el: Element) {
  await fireEvent.pointerDown(el, { button: 0 });
  await fireEvent.pointerUp(el, { button: 0 });
  await fireEvent.click(el);
  await tick();
}

const open = () =>
  render(ListTools, {
    kind: "playlist",
    sort: null,
    onSort: () => {},
    ownLabel: "Playlist order",
    have: { plays: false, ratings: false },
    hidden: [],
    onColumn: () => {},
  });

describe("a menu's own button", () => {
  it("closes the open menu instead of flashing it shut and open again", async () => {
    open();
    const sort = screen.getByRole("button", { name: "Sort" });
    await click(sort);
    expect(screen.getByRole("menu")).toBeTruthy();
    await click(sort);
    expect(screen.queryByRole("menu")).toBeNull();
    // And the next click opens it as usual.
    await click(sort);
    expect(screen.getByRole("menu")).toBeTruthy();
  });

  it("still opens another button's menu in one click", async () => {
    open();
    await click(screen.getByRole("button", { name: "Sort" }));
    await click(screen.getByRole("button", { name: "Columns" }));
    expect(screen.getByRole("menuitemcheckbox", { name: /Album/ })).toBeTruthy();
  });
});
