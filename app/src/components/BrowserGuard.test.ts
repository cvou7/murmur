import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it } from "vitest";
import { browserKey } from "../lib/browserkeys";
import { fileName, larger, pictureAt } from "../lib/pictures";
import BrowserGuard from "./BrowserGuard.svelte";
import { divider, withPicture } from "./RowMenu.svelte";

const rightClick = (on: Element) => {
  const e = new MouseEvent("contextmenu", { bubbles: true, cancelable: true, button: 2 });
  on.dispatchEvent(e);
  return e;
};

describe("the web view's own menu", () => {
  it("never shows; plain space gets no menu at all", () => {
    render(BrowserGuard);
    expect(rightClick(document.body).defaultPrevented).toBe(true);
    expect(screen.queryByRole("menu")).toBeNull();
  });

  it("is Murmur's own menu in a text box, leaving the focus there", async () => {
    render(BrowserGuard);
    const box = document.body.appendChild(document.createElement("input"));
    box.value = "hello";
    box.focus();
    box.setSelectionRange(0, 5);
    rightClick(box);
    for (const name of ["Undo", "Cut", "Copy", "Paste", "Select all"]) expect(await screen.findByRole("menuitem", { name })).toBeTruthy();
    expect(document.activeElement).toBe(box);
    await fireEvent.keyDown(window, { key: "Escape" });
    box.remove();
  });

  it("leaves alone what has a menu of its own", () => {
    render(BrowserGuard);
    const box = document.body.appendChild(document.createElement("input"));
    box.addEventListener("contextmenu", (e) => e.preventDefault());
    rightClick(box);
    expect(screen.queryByRole("menu")).toBeNull();
    box.remove();
  });
});

describe("browser shortcuts", () => {
  const key = (k: string, ctrlKey = true) => ({ key: k, ctrlKey, metaKey: false, altKey: false });
  it("drops print, save and find, and reload only in the installed app", () => {
    for (const k of ["p", "s", "f", "u"]) expect(browserKey(key(k), false)).toBe(true);
    expect(browserKey(key("F5", false), true)).toBe(true);
    expect(browserKey(key("r"), true)).toBe(true);
    expect(browserKey(key("r"), false)).toBe(false);
    for (const k of ["c", "v", "x", "a", "z", "k", "l"]) expect(browserKey(key(k), true)).toBe(false);
  });
});

describe("a right-clicked picture", () => {
  it("is found through its frame, named from the words beside it", () => {
    const row = document.createElement("li");
    row.innerHTML = '<span class="cover"><img src="/a.jpg"><i></i></span><span class="title">Song</span><span class="artist">Who</span>';
    document.body.appendChild(row);
    expect(pictureAt(row.querySelector("i"))).toEqual({ src: "/a.jpg", name: "Who - Song" });
    expect(pictureAt(row.querySelector(".title"))).toBeNull();
    row.remove();
    expect(fileName('AC/DC: "Live"?')).toBe("AC DC Live.png");
  });

  it("asks sites for their largest size first", () => {
    expect(larger("https://i.ytimg.com/vi/abc/mqdefault.jpg")[0]).toContain("maxresdefault");
    expect(larger("https://lh3.googleusercontent.com/x=w544-h544-l90-rj")[0]).toBe("https://lh3.googleusercontent.com/x=s0");
    expect(larger("https://i1.sndcdn.com/a-large.jpg")[0]).toBe("https://i1.sndcdn.com/a-t500x500.jpg");
  });

  it("adds Save image and Copy image under More", () => {
    const p = { src: "a", name: "a" };
    const added = withPicture([{ label: "Open" }], p, () => {});
    expect(added.at(-1)).toMatchObject({ label: "More", items: [{ label: "Save image" }, { label: "Copy image" }] });
    const kept = withPicture([{ label: "More", items: [{ label: "Song info" }] }, divider], p, () => {});
    expect(kept[0]).toMatchObject({ items: [{ label: "Song info" }, divider, { label: "Save image" }, { label: "Copy image" }] });
  });
});
