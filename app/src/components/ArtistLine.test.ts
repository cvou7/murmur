import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import ArtistLine from "./ArtistLine.svelte";

describe("artist names with no known page", () => {
  it("are links where the list can look them up", async () => {
    const onName = vi.fn();
    render(ArtistLine, { artist: "Kenny Mason", onArtist: () => {}, onName });
    await fireEvent.click(screen.getByRole("button", { name: "Kenny Mason" }));
    expect(onName).toHaveBeenCalledWith("Kenny Mason");
  });
});
