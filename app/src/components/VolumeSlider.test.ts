import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import VolumeSlider from "./VolumeSlider.svelte";

describe("volume slider", () => {
  it("shows the percentage and reports a new one", async () => {
    const onSet = vi.fn();
    render(VolumeSlider, { volume: 35, muted: false, onSet });
    expect(screen.getByText("35%")).toBeTruthy();
    await fireEvent.input(screen.getByLabelText("Volume"), { target: { value: "60" } });
    expect(onSet).toHaveBeenCalledWith(60);
  });

  it("says so when muted", () => {
    render(VolumeSlider, { volume: 35, muted: true, onSet: vi.fn() });
    expect(screen.getByText("Muted")).toBeTruthy();
  });
});
