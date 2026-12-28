import { render, screen, within } from "@testing-library/svelte";
import { expect, it, vi } from "vitest";
import TopTabs from "./TopTabs.svelte";
import { SCREENS } from "../lib/modules";

// Main views only, with the rest in the menu, is in EditLayout.test.ts.
it("gives every view its own button, with no menu", () => {
  const screens = SCREENS.filter((s) => s.inPanel);
  render(TopTabs, { screens, active: null, onSelect: vi.fn() });
  const bar = screen.getByRole("navigation", { name: "Views" });
  expect(within(bar).getAllByRole("button")).toHaveLength(screens.length);
  expect(screen.queryByRole("button", { name: "Other views" })).toBeNull();
});
