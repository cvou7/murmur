import { describe, expect, it } from "vitest";
import { fireEvent, render, screen } from "@testing-library/svelte";
import { createRawSnippet } from "svelte";
import ColumnHead from "./ColumnHead.svelte";
import { View } from "../lib/view.svelte";

const label = createRawSnippet(() => ({ render: () => "<span>Album</span>" }));

describe("ColumnHead", () => {
  it("resizes with the arrow keys and resets on double-click", async () => {
    localStorage.clear();
    const view = new View();
    render(ColumnHead, { view, kind: "playlist", id: "album", children: label });
    const edge = screen.getByRole("separator", { name: "Resize Album" });
    // jsdom has no layout: the cell measures 0, so a step left gives the minimum.
    await fireEvent.keyDown(edge, { key: "ArrowLeft" });
    expect(view.widthsOf("playlist").album).toBeGreaterThan(0);
    await fireEvent.dblClick(edge);
    expect(view.widthsOf("playlist").album).toBeUndefined();
  });
});
