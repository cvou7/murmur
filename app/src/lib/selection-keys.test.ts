import { describe, expect, it } from "vitest";
import { Selection, selectionKeys } from "./selection.svelte";

const order = ["a", "b", "c", "d"];
const click = { ctrlKey: false, metaKey: false, shiftKey: false };
const press = (key: string, sel: Selection<string>, shiftKey = false) => {
  const e = new KeyboardEvent("keydown", { key, shiftKey, cancelable: true });
  selectionKeys(e, sel, order);
  return e.defaultPrevented;
};

describe("keyboard in song lists", () => {
  it("moves the pick with the arrows and stops at the ends", () => {
    const sel = new Selection<string>();
    sel.click(click, "b", order);
    expect(press("ArrowDown", sel)).toBe(true);
    expect(sel.inOrder(order)).toEqual(["c"]);
    press("ArrowDown", sel);
    press("ArrowDown", sel);
    expect(sel.inOrder(order)).toEqual(["d"]);
  });

  it("extends from where picking started with Shift, both ways", () => {
    const sel = new Selection<string>();
    sel.click(click, "b", order);
    press("ArrowDown", sel, true);
    press("ArrowDown", sel, true);
    expect(sel.inOrder(order)).toEqual(["b", "c", "d"]);
    press("ArrowUp", sel, true);
    press("ArrowUp", sel, true);
    press("ArrowUp", sel, true);
    expect(sel.inOrder(order)).toEqual(["a", "b"]);
  });

  it("leaves the arrows to the page when nothing is picked", () => {
    expect(press("ArrowDown", new Selection<string>())).toBe(false);
  });

  it("plays the row with Enter, as a double-click does", () => {
    document.body.innerHTML = '<div data-row="1" class="selected"></div>';
    let played = 0;
    document.body.firstElementChild!.addEventListener("dblclick", () => played++);
    const sel = new Selection<string>();
    sel.click(click, "b", order);
    press("Enter", sel);
    expect(played).toBe(1);
    document.body.innerHTML = "";
  });
});
