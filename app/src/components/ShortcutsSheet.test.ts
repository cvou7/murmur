import { cleanup, render, screen } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import ShortcutsSheet from "./ShortcutsSheet.svelte";

afterEach(cleanup);

describe("shortcuts sheet", () => {
  it("lists only what the modules that are on can do", () => {
    render(ShortcutsSheet, { playerOn: false, searchOn: false, ratingsOn: false, paletteOn: false, onClose: () => {} });
    expect(screen.queryByText("Play or pause")).toBeNull();
    expect(screen.queryByText("Search")).toBeNull();
    expect(screen.getByText("Undo the last change")).toBeTruthy();
  });

  it("calls Ctrl+K what it opens", () => {
    render(ShortcutsSheet, { playerOn: false, searchOn: true, ratingsOn: false, paletteOn: true, onClose: () => {} });
    expect(screen.getByText("Command palette")).toBeTruthy();
    expect(screen.queryByText("Search")).toBeNull();
    cleanup();
    render(ShortcutsSheet, { playerOn: false, searchOn: true, ratingsOn: false, paletteOn: false, onClose: () => {} });
    expect(screen.getByText("Search")).toBeTruthy();
  });

  it("closes on Escape without letting the key through", () => {
    const onClose = vi.fn();
    const behind = vi.fn();
    render(ShortcutsSheet, { playerOn: true, searchOn: true, ratingsOn: true, paletteOn: false, onClose });
    window.addEventListener("keydown", behind);
    document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    window.removeEventListener("keydown", behind);
    expect(onClose).toHaveBeenCalled();
    expect(behind).not.toHaveBeenCalled();
  });
});
