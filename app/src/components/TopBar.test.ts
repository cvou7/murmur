import { render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import TopBar from "./TopBar.svelte";

describe("top bar", () => {
  // The window has no title bar of its own: the gaps here are what it's dragged by.
  it("drags the window from any gap, but not from the search box", () => {
    // The box's width picks its hint; jsdom can't measure it.
    vi.stubGlobal(
      "ResizeObserver",
      class {
        observe() {}
        unobserve() {}
        disconnect() {}
      },
    );
    const { container } = render(TopBar, { onSearch: vi.fn() });
    expect(container.querySelector("header")!.getAttribute("data-tauri-drag-region")).toBe("deep");
    const inSearch = screen.getByRole("searchbox").closest("[data-tauri-drag-region]")!;
    expect(inSearch.getAttribute("data-tauri-drag-region")).toBe("false");
    vi.unstubAllGlobals();
  });
});
