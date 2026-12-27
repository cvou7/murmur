import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import AboutSettings from "./AboutSettings.svelte";
import UpdateNotice from "./UpdateNotice.svelte";

let updates = true;
let newer: string | null = "1.1.0";
const invoke = vi.fn(async (cmd: string) => {
  if (cmd === "app_info") return { version: "1.0.0", updates };
  if (cmd === "update_check") return newer;
});
vi.mock("@tauri-apps/api/core", () => ({ isTauri: () => true, invoke: (cmd: string) => invoke(cmd) }));

afterEach(() => {
  cleanup();
  invoke.mockClear();
});

describe("updates", () => {
  it("offers a newer version and installs only when asked", async () => {
    updates = true;
    newer = "1.1.0";
    render(UpdateNotice);
    await screen.findByText("Murmur 1.1.0 is ready");
    expect(invoke).not.toHaveBeenCalledWith("update_install");
    await fireEvent.click(screen.getByRole("button", { name: "Install" }));
    expect(invoke).toHaveBeenCalledWith("update_install");
  });

  it("never looks in a build without an update key", async () => {
    updates = false;
    render(UpdateNotice);
    render(AboutSettings);
    await screen.findByText("Murmur 1.0.0");
    expect(screen.queryByRole("button", { name: "Check for updates" })).toBeNull();
    expect(invoke).not.toHaveBeenCalledWith("update_check");
  });

  it("shows what feedback fills in, and copies or opens it only when asked", async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
    render(AboutSettings);
    const copy = await screen.findByRole("button", { name: "Copy details" });
    expect(invoke).not.toHaveBeenCalledWith("open_link");
    await fireEvent.click(copy);
    expect(writeText).toHaveBeenCalledWith(expect.stringMatching(/^Murmur 1\.0\.0, /));
    await fireEvent.click(screen.getByRole("button", { name: "Send feedback" }));
    expect(invoke).toHaveBeenCalledWith("open_link");
  });

  it("says when there's nothing newer", async () => {
    updates = true;
    newer = null;
    render(AboutSettings);
    await fireEvent.click(await screen.findByRole("button", { name: "Check for updates" }));
    await waitFor(() => screen.getByText("You have the latest version."));
  });
});
