import { describe, expect, it } from "vitest";
import {
  blankRule,
  fieldsFor,
  opsFor,
  ruleProblem,
  ruleWords,
  specProblem,
  specWords,
  toRequest,
  withField,
  type Names,
  type Line,
  type Rule,
  type Spec,
} from "./autorules";

const names: Names = {
  playlist: (id) => (id === 3 ? "Gym" : null),
  folder: (id) => (id === 2 ? "internet" : null),
};

const spec = (rules: Line[], extra: Partial<Spec> = {}): Spec => ({
  match_all: true,
  rules,
  sort: "title",
  descending: false,
  limit: null,
  ...extra,
});

describe("auto playlist rules", () => {
  it("offers only the fields whose modules are on", () => {
    const off = fieldsFor({ ratings: false, plays: false, playlists: false });
    expect(off).not.toContain("rating");
    expect(off).not.toContain("plays");
    expect(off).not.toContain("playlists");
    expect(fieldsFor({ ratings: true, plays: true, playlists: true })).toEqual(expect.arrayContaining(["rating", "plays", "playlists"]));
    expect(off).not.toContain("producer");
    expect(fieldsFor({ ratings: false, plays: false, playlists: false, producers: true })).toContain("producer");
  });

  it("offers comparisons that fit the field", () => {
    expect(opsFor("title")).toContain("contains");
    expect(opsFor("rating")).toContain("between");
    expect(opsFor("plays")).not.toContain("empty");
    expect(opsFor("stored")).toEqual(["is"]);
    expect(opsFor("added")).toEqual(["in_last", "not_in_last", "before", "after"]);
  });

  it("starts each field with a sensible rule and resets one when the field changes", () => {
    expect(blankRule("playlists")).toEqual({ field: "playlists", op: "is", value: 0, scope: { kind: "any" } });
    expect(withField({ field: "title", op: "contains", value: "x" }, "rating")).toEqual({ field: "rating", op: "is" });
    const same: Rule = { field: "title", op: "starts_with", value: "x" };
    expect(withField(same, "title")).toBe(same);
  });

  it("says what is missing from a rule", () => {
    expect(ruleProblem({ field: "title", op: "contains", value: "  " })).toBe("Type what to look for");
    expect(ruleProblem({ field: "title", op: "empty" })).toBeNull();
    expect(ruleProblem({ field: "rating", op: "ge" })).toBe("Type a number");
    expect(ruleProblem({ field: "rating", op: "ge", value: 11 })).toBe("Ratings go up to 10");
    expect(ruleProblem({ field: "rating", op: "between", value: 5 })).toBe("Type the second number");
    expect(ruleProblem({ field: "rating", op: "between", value: 5, value2: 8 })).toBeNull();
    expect(ruleProblem({ field: "added", op: "before", value: "yesterday" })).toBe("Pick a date");
    expect(ruleProblem({ field: "added", op: "in_last", value: 1.5 })).toBe("Use a whole number");
    expect(ruleProblem({ field: "playlists", op: "ge", value: 2, scope: { kind: "any" } })).toBeNull();
    expect(specProblem(spec([], { limit: 0 }))).toMatch(/limit/);
    expect(specProblem(spec([], { limit: 50 }))).toBeNull();
  });

  it("turns typed text into what the backend takes", () => {
    const typed = spec([
      { field: "rating", op: "between", value: "7.5", value2: "9" },
      { field: "artist", op: "contains", value: "  Otuka " },
      { field: "title", op: "empty", value: "leftover" },
      { field: "playlists", op: "ge", value: "2" },
    ]);
    expect(toRequest(typed).rules).toEqual([
      { field: "rating", op: "between", value: 7.5, value2: 9 },
      { field: "artist", op: "contains", value: "Otuka" },
      { field: "title", op: "empty" },
      { field: "playlists", op: "ge", value: 2, scope: { kind: "any" } },
    ]);
  });

  it("reads rules in words", () => {
    expect(ruleWords({ field: "playlists", op: "is", value: 0, scope: { kind: "any" } }, names)).toBe("it's in no playlist");
    expect(ruleWords({ field: "playlists", op: "ge", value: 2, scope: { kind: "folder", id: 2 } }, names)).toBe(
      "it's in at least 2 playlists in the folder internet",
    );
    expect(ruleWords({ field: "playlists", op: "ge", value: 1, scope: { kind: "playlist", id: 9 } }, names)).toBe(
      "it's in at least 1 playlist in the playlist (deleted)",
    );
    expect(ruleWords({ field: "artist", op: "contains", value: "Otuka" }, names)).toBe("artist contains “Otuka”");
    expect(ruleWords({ field: "length", op: "between", value: 2, value2: 4 }, names)).toBe("length is between 2 and 4 minutes");
    expect(ruleWords({ field: "added", op: "in_last", value: 30 }, names)).toBe("date added is in the last 30 days");
    expect(ruleWords({ field: "stored", op: "is", value: "streaming" }, names)).toBe("it's only streaming");
    expect(ruleWords({ field: "source", op: "is_not", value: "soundcloud" }, names)).toBe("source isn't SoundCloud");
    expect(ruleWords({ field: "album", op: "empty" }, names)).toBe("album is empty");
  });

  it("reads the whole spec in words", () => {
    const rules: Rule[] = [
      { field: "artist", op: "contains", value: "Otuka" },
      { field: "plays", op: "ge", value: 2 },
    ];
    expect(specWords(spec(rules), names)).toBe("Songs where artist contains “Otuka” and plays are at least 2");
    expect(specWords(spec(rules, { match_all: false }), names)).toBe("Songs where artist contains “Otuka” or plays are at least 2");
    expect(specWords(spec([]), names)).toBe("No rules yet");
    expect(specWords(spec([], { limit: 5 }), names)).toBe("Every song in your library");
  });

  it("handles a group: its words, what's missing and what's sent", () => {
    const grouped = spec([
      { field: "artist", op: "contains", value: "Otuka" },
      { match_all: false, rules: [{ field: "rating", op: "ge", value: "8" }, { field: "plays", op: "ge", value: 2 }] },
    ]);
    expect(specWords(grouped, names)).toBe("Songs where artist contains “Otuka” and (rating is at least 8 or plays are at least 2)");
    expect(toRequest(grouped).rules[1]).toEqual({
      match_all: false,
      rules: [{ field: "rating", op: "ge", value: 8 }, { field: "plays", op: "ge", value: 2 }],
    });
    expect(specProblem(spec([{ match_all: true, rules: [{ field: "title", op: "contains" }] }]))).toBe("Type what to look for");
    expect(toRequest(spec([{ match_all: true, rules: [] }])).rules).toEqual([]);
  });
});
