import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
// @ts-expect-error: a plain script, run by the release workflow
import { notes } from "../../scripts/latest-json.mjs";
import changelog from "../../../CHANGELOG.md?raw";
import { closeWhatsNew, offerWhatsNew, openWhatsNew, releases, unseen, whatsNew } from "../lib/whatsnew.svelte";
import { tour } from "../lib/tour.svelte";
import WhatsNew from "./WhatsNew.svelte";

let version: string | null = "1.2.0";
vi.mock("../lib/updates", () => ({ appInfo: async () => (version ? { version, updates: true } : null) }));

const text = `# Changelog

## 1.2.0 (not released yet)

- A **new** thing with \`code\`.
- A fix.

## 1.1.0

- Older.

## 1.0.0

First.

### Find music
- Oldest.
`;

let stored: { seen: string | null; fresh: boolean };

function backend(seen: string | null, fresh = false) {
  stored = { seen, fresh };
  vi.stubGlobal(
    "fetch",
    vi.fn(async (_: RequestInfo | URL, init?: RequestInit) => {
      if (init?.method === "PUT") stored.seen = JSON.parse(String(init.body)).version;
      return new Response(JSON.stringify(stored), { status: 200 });
    }),
  );
}

const shown = () => whatsNew.releases.map((r) => r.version);

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  whatsNew.releases = [];
  tour.open = false;
  version = "1.2.0";
});

describe("what's new", () => {
  it("has every line the GitHub release is published with", () => {
    for (const r of releases(changelog)) {
      const lines = notes(changelog, r.version).split("\n").filter((l: string) => l.trim());
      const kept = r.blocks.flatMap((b) => (b.kind === "list" ? b.items : [b.text]));
      expect(kept).toEqual(lines.map((l: string) => l.replace(/^(- |### )/, "").trim()));
    }
  });

  it("covers the versions that were skipped, and no others", () => {
    const all = releases(text);
    expect(unseen(all, "1.2.0", "1.0.0").map((r) => r.version)).toEqual(["1.2.0", "1.1.0"]);
    expect(unseen(all, "1.2.0", null).map((r) => r.version)).toEqual(["1.2.0"]);
    expect(unseen(all, "1.1.0", "1.2.0")).toEqual([]);
  });

  it("opens after an update and counts as seen only once closed", async () => {
    backend("1.1.0");
    await offerWhatsNew(text);
    expect(shown()).toEqual(["1.2.0"]);
    expect(stored.seen).toBe("1.1.0");
    closeWhatsNew();
    await waitFor(() => expect(stored.seen).toBe("1.2.0"));
    await offerWhatsNew(text);
    expect(shown()).toEqual([]);
  });

  it("stays away from a new install, for good", async () => {
    backend(null, true);
    await offerWhatsNew(text);
    expect(shown()).toEqual([]);
    expect(stored.seen).toBe("1.2.0");
  });

  it("does nothing without the desktop app", async () => {
    version = null;
    backend("1.0.0");
    await offerWhatsNew(text);
    expect(shown()).toEqual([]);
    expect(stored.seen).toBe("1.0.0");
  });

  it("shows the whole list, waits for the tour, and closes on Escape", async () => {
    backend("1.2.0");
    tour.open = true;
    render(WhatsNew);
    openWhatsNew("1.2.0", text);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    tour.open = false;
    const dialog = await screen.findByRole("dialog");
    expect(screen.getAllByRole("listitem")).toHaveLength(2);
    expect(dialog.textContent).not.toContain("**");
    expect(screen.queryByText("Murmur has been updated.")).toBeNull();
    await fireEvent.keyDown(dialog, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });
});
