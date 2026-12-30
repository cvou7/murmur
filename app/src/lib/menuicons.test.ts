// Every context-menu item has an icon. The labels are read from
// the source, so a new menu item without one fails here instead of showing
// up as a gap in the menu.

import { describe, expect, it } from "vitest";
import { menuIcon } from "./menuicons";

const sources = Object.entries(
  import.meta.glob<string>(["../**/*.svelte", "../**/*.ts", "!../**/*.test.ts"], {
    query: "?raw",
    import: "default",
    eager: true,
  }),
);

/** Labels in menu code that are not menu items to look at, or that show their own mark. */
const NOT_ITEMS = new Set([
  // Toast buttons, not menu items.
  "Undo",
  "Cancel",
  // Radio sets show a check mark in the same place; their labels come from data.
  "Whole library",
  "System default",
  "Your own pattern…",
  "Ask every time",
  "Always download",
  "Never download",
]);

describe("menu icons", () => {
  it("covers the labels of the app's menus", () => {
    const labels = [
      "Play", "Play next", "Add to queue", "Add to playlist", "New playlist", "New folder", "Move to folder", "Top level",
      "Save for later", "Save song for later", "Save album for later", "Remove from listen later",
      "Remove song from listen later", "Remove album from listen later", "Add to library", "Download", "Organize files",
      "Rate…", "Count in album score", "Don't scrobble", "Don't show on Discord", "Battle", "Battle its songs", "Go to artist", "Go to album",
      "Show in folder", "Show in Gym", "Show in playlist", "Song info", "More", "In playlists (3)", "Open on YouTube",
      "Open on SoundCloud", "Open", "Done", "Remove from this playlist", "Remove from library", "Rename", "Edit description",
      "Add description", "Export as M3U…", "Delete playlist", "Delete folder", "Look up again", "Edit tags…", "Edit lyrics…", "Look up lyrics…", "Add a source…", "Add an alias…",
      "Add another name", "Locate playing song", "Stop after this song", "Sleep timer", "Import…", "Import playlist from link…",
      "Search with other words…", "Use a YouTube or SoundCloud link…", "Leave out", "Same song as “X” by Y",
      "Not the same song", "A folder…", "Change picture…", "Remove picture",
    ];
    const missing = labels.filter((l) => menuIcon(l) == null);
    expect(missing).toEqual([]);
  });

  it("finds a rule for every fixed label written as a menu item in the source", () => {
    const found: string[] = [];
    for (const [path, text] of sources) {
      if (/menuicons|RowMenu\.svelte|MenuPanel/.test(path)) continue;
      // `{ label: "Text", run:` or `{ label: "Text", items:` or `on:`: a menu item with fixed words.
      for (const m of text.matchAll(/\{\s*label:\s*"([^"]+)"\s*,\s*(?:icon:[^,]+,\s*)?(?:run|items|on)\b/g)) {
        const label = m[1];
        const own = /icon:/.test(m[0]);
        if (!own && !NOT_ITEMS.has(label) && menuIcon(label) == null) found.push(`${path}: ${label}`);
      }
    }
    expect(sources.length).toBeGreaterThan(50);
    expect(found).toEqual([]);
  });

  it("gives close but different items different icons", () => {
    expect(menuIcon("Remove from listen later")).toBe("later-off");
    expect(menuIcon("Save for later")).toBe("later");
    expect(menuIcon("Remove from this playlist")).toBe("playlist-remove");
    expect(menuIcon("Delete playlist")).toBe("trash");
    expect(menuIcon("Play next")).toBe("play-next");
    expect(menuIcon("Play")).toBe("play");
    expect(menuIcon("Import…")).toBe("import");
    expect(menuIcon("Look up metadata…")).toBe("tag");
    // A folder on the PC, a playlist folder, and out of one.
    expect(menuIcon("Show in folder")).toBe("folder-open");
    expect(menuIcon("Move to folder")).toBe("folder");
    expect(menuIcon("Top level")).toBe("folder-out");
  });
});
