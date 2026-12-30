import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import StartupSettings from "./StartupSettings.svelte";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...a: unknown[]) => invoke(...a), isTauri: () => true }));

afterEach(() => {
  cleanup();
  invoke.mockReset();
});

const off = { supported: true, installed: true, on: false, minimized: false };
const open = () => screen.getByRole<HTMLInputElement>("checkbox", { name: /Open Murmur when you sign in/ });
const small = () => screen.queryByRole<HTMLInputElement>("checkbox", { name: /Start minimized/ });

describe("Startup settings", () => {
  it("offers to start minimized only once Murmur opens at sign-in", async () => {
    invoke.mockImplementation((_c, a) => Promise.resolve({ ...off, ...(a as object) }));
    render(StartupSettings, { startup: off });
    expect(open().checked).toBe(false);
    expect(small()).toBeNull();
    await fireEvent.click(open());
    expect(invoke).toHaveBeenLastCalledWith("set_startup", { on: true, minimized: false });
    await fireEvent.click(small()!);
    expect(invoke).toHaveBeenLastCalledWith("set_startup", { on: true, minimized: true });
  });

  it("goes back and says why when Windows doesn't save it", async () => {
    invoke.mockRejectedValue("Windows didn't save the setting: no");
    render(StartupSettings, { startup: off });
    await fireEvent.click(open());
    await screen.findByRole("alert");
    await waitFor(() => expect(open().checked).toBe(false));
  });

  it("can't be switched in a copy that isn't installed", () => {
    render(StartupSettings, { startup: { ...off, installed: false } });
    expect(open().disabled).toBe(true);
    screen.getByText(/Only the installed Murmur/);
  });
});
