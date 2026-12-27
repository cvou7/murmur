import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import Welcome from "./Welcome.svelte";

let pending = true;
let folders: string[] = [];
let calls: string[] = [];

function backend() {
  calls = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const path = String(input);
      const method = init?.method ?? "GET";
      calls.push(`${method} ${path}`);
      const json = (v: unknown) => new Response(JSON.stringify(v), { status: 200 });
      if (path === "/api/welcome") {
        if (method === "DELETE") pending = false;
        return json({ pending });
      }
      if (path === "/api/library/folders") {
        folders = JSON.parse(String(init?.body)).folders;
        return json({ folders });
      }
      if (path === "/api/library") return json({ folders });
      if (path === "/api/downloads/settings") return json({ on_add: "ask" });
      if (path === "/health") return json({ modules: { downloads: { details: { library_dir: "C:/Users/a/Music/Murmur" } } } });
      return json({});
    }),
  );
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("Welcome", () => {
  it("shows a new install its folders and closes for good", async () => {
    pending = true;
    folders = ["C:/Users/a/Music"];
    backend();
    const onChanged = vi.fn();
    render(Welcome, { modules: ["library", "downloads"], onChanged });
    await screen.findByText("C:/Users/a/Music");
    await screen.findByText(/saved in C:\/Users\/a\/Music\/Murmur/);

    await fireEvent.click(screen.getByRole("button", { name: "Remove C:/Users/a/Music" }));
    await waitFor(() => expect(screen.queryByText("C:/Users/a/Music")).toBeNull());
    expect(folders).toEqual([]);
    await fireEvent.click(screen.getByRole("button", { name: "Start using Murmur" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(calls).toContain("DELETE /api/welcome");
    expect(onChanged).toHaveBeenCalled();
  });

  it("stays away from an install that has been used", async () => {
    pending = false;
    backend();
    render(Welcome, { modules: ["library", "downloads"], onChanged: vi.fn() });
    await waitFor(() => expect(calls).toEqual(["GET /api/welcome"]));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("leaves out what a switched-off module would show", async () => {
    pending = true;
    backend();
    render(Welcome, { modules: [], onChanged: vi.fn() });
    await screen.findByRole("dialog");
    expect(screen.queryByText("Your music")).toBeNull();
    expect(screen.queryByText("Downloads")).toBeNull();
  });
});
