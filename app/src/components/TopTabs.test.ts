import { fireEvent, render, screen, within } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import TopTabs from "./TopTabs.svelte";
import { SCREENS } from "../lib/modules";
import { View } from "../lib/view.svelte";

const screens = SCREENS.filter((s) => s.inPanel);
const props = { screens, active: null, onSelect: vi.fn() };

describe("views in the top bar", () => {
  it("gives every view its own button, with no menu", () => {
    render(TopTabs, { ...props, favorites: null });
    const bar = screen.getByRole("navigation", { name: "Views" });
    expect(within(bar).getAllByRole("button")).toHaveLength(screens.length);
    expect(screen.queryByRole("button", { name: "Other views" })).toBeNull();
  });

  it("doesn't let the open menu drag the window", async () => {
    const { unmount } = render(TopTabs, { ...props, favorites: ["songs"] });
    await fireEvent.click(screen.getByRole("button", { name: "Other views" }));
    const host = screen.getByRole("menu").closest("[data-tauri-drag-region]");
    expect(host?.getAttribute("data-tauri-drag-region")).toBe("false");
    unmount();
  });

  it("keeps the rest in the menu when only the main ones show", async () => {
    render(TopTabs, { ...props, favorites: ["songs"] });
    await fireEvent.click(screen.getByRole("button", { name: "Other views" }));
    expect(screen.getByRole("menuitem", { name: "History" })).toBeTruthy();
  });

  it("shows all views unless main views were picked", () => {
    localStorage.clear();
    const view = new View();
    expect(view.allTabs).toBe(true);
    view.setAllTabs(false);
    expect(new View().allTabs).toBe(false);
    localStorage.clear();
  });
});
