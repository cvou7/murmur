// Guards the one rule for a library song's picture (see `trackArt`): the
// backend alone picks it, so screens only pass the song's id. Playlist and
// folder covers once went blank because they had their own copy of the rule
// that drifted from the rows' copy; this fails if a screen starts picking
// again.

import { describe, expect, it } from "vitest";

/** Every source file of the app (not tests), by path. */
const sources = Object.entries(
  import.meta.glob<string>(["../**/*.svelte", "../**/*.ts", "!../**/*.test.ts"], {
    query: "?raw",
    import: "default",
    eager: true,
  }),
);

/** Ways a screen could choose a library song's picture by itself. */
const PICKING = [
  // Choosing between the file's art and the site's art.
  /trackId=\{[^}]*(hasFile|has_file|\.file\b)[^}]*\?/,
  /has_file/,
  // Building a library song's site art from its saved link.
  /songArt\(\{[^}]*source_url/,
  /source_url \? songArt/,
];

describe("a library song's picture", () => {
  it("is never picked by a screen, only by the backend", () => {
    const found: string[] = [];
    for (const [path, text] of sources) {
      text.split("\n").forEach((line, i) => {
        if (PICKING.some((re) => re.test(line))) found.push(`${path}:${i + 1}: ${line.trim()}`);
      });
    }
    expect(sources.length).toBeGreaterThan(50);
    expect(found).toEqual([]);
  });
});
