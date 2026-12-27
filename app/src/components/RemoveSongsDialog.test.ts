import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import RemoveSongsDialog from "./RemoveSongsDialog.svelte";

afterEach(cleanup);

const press = (name: string) => fireEvent.click(screen.getByRole("button", { name }));

describe("the remove-from-library confirm", () => {
  it("keeps files with Remove", async () => {
    const onAnswer = vi.fn();
    render(RemoveSongsDialog, { count: 2, withFiles: 2, onAnswer });
    expect(screen.getByText(/nothing is deleted from your computer/)).toBeTruthy();
    await press("Remove");
    expect(onAnswer).toHaveBeenLastCalledWith(true, false);
  });

  it("asks once more before sending a file to the Recycle Bin", async () => {
    const onAnswer = vi.fn();
    render(RemoveSongsDialog, { count: 1, withFiles: 1, onAnswer });
    await press("Delete file too…");
    expect(onAnswer).not.toHaveBeenCalled();
    expect(screen.getByText(/goes to the Recycle Bin/)).toBeTruthy();
    // The safe choice has focus, so Enter doesn't delete.
    expect(document.activeElement?.textContent).toBe("Cancel");
    await press("Delete file");
    expect(onAnswer).toHaveBeenLastCalledWith(true, true);
  });

  it("deletes nothing when the second step is cancelled", async () => {
    const onAnswer = vi.fn();
    render(RemoveSongsDialog, { count: 3, withFiles: 2, onAnswer });
    await press("Delete files too…");
    await press("Cancel");
    expect(onAnswer).toHaveBeenCalledTimes(1);
    expect(onAnswer).toHaveBeenLastCalledWith(false, false);
  });

  it("offers no delete for streaming-only songs", () => {
    render(RemoveSongsDialog, { count: 3, withFiles: 0, onAnswer: vi.fn() });
    expect(screen.queryByRole("button", { name: /Delete/ })).toBeNull();
  });
});
