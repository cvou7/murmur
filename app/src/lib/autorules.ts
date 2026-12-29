// Auto playlist rules as the editor and the page see them. The
// backend owns the meaning (crates/autoplaylists); this file knows which
// fields and comparisons to offer, how to read a rule in words, and how to
// turn what's typed into what the backend takes.

import type { CoverTile } from "./types";

export type RuleField =
  | "title"
  | "artist"
  | "album"
  | "producer"
  | "year"
  | "rating"
  | "plays"
  | "length"
  | "added"
  | "source"
  | "stored"
  | "playlists";

export type RuleOp =
  | "contains"
  | "not_contains"
  | "is"
  | "is_not"
  | "starts_with"
  | "empty"
  | "not_empty"
  | "gt"
  | "lt"
  | "ge"
  | "le"
  | "between"
  | "in_last"
  | "not_in_last"
  | "before"
  | "after";

export type Scope = { kind: "any" } | { kind: "playlist"; id: number } | { kind: "folder"; id: number };

export interface Rule {
  field: RuleField;
  op: RuleOp;
  value?: string | number;
  value2?: string | number;
  scope?: Scope;
}

/** Rules matched together inside the outer set, with their own all/any. */
export interface Group {
  match_all: boolean;
  rules: Rule[];
}

/** One line of the outer set: a rule, or a group of them. */
export type Line = Rule | Group;

export const isGroup = (line: Line): line is Group => "rules" in line;

export type SortKey = "title" | "artist" | "album" | "released" | "added" | "length" | "rating" | "plays";

export interface Spec {
  match_all: boolean;
  rules: Line[];
  sort: SortKey;
  descending: boolean;
  limit: number | null;
}

/** What the backend sends for one auto playlist. */
export interface AutoPlaylist extends Spec {
  id: number;
  name: string;
  created_at: string;
  updated_at: string;
  /** Songs that match now; null when it can't be worked out (see `problem`). */
  track_count: number | null;
  problem: string | null;
  /** The first few songs' covers, which make its cover. */
  covers: CoverTile[];
  /** A picture the user chose, as a number that changes when it does. */
  picture: number | null;
}

/** The other modules a rule can lean on; a field of one that's off isn't offered. */
export interface Have {
  ratings: boolean;
  plays: boolean;
  playlists: boolean;
  /** Song credits, for who produced a song. */
  producers?: boolean;
}

export const FIELD_LABEL: Record<RuleField, string> = {
  title: "Title",
  artist: "Artist",
  album: "Album",
  producer: "Producer",
  year: "Year",
  rating: "Rating",
  plays: "Plays",
  length: "Length (minutes)",
  added: "Date added",
  source: "Source",
  stored: "Stored",
  playlists: "Playlists it's in",
};

export function fieldsFor(have: Have): RuleField[] {
  const all: RuleField[] = ["title", "artist", "album", "year", "length", "added", "source", "stored"];
  if (have.producers) all.splice(3, 0, "producer");
  if (have.ratings) all.push("rating");
  if (have.plays) all.push("plays");
  if (have.playlists) all.push("playlists");
  return all;
}

const TEXT_OPS: RuleOp[] = ["contains", "not_contains", "is", "is_not", "starts_with", "empty", "not_empty"];
const NUMBER_OPS: RuleOp[] = ["is", "is_not", "gt", "lt", "ge", "le", "between", "empty", "not_empty"];

export function opsFor(field: RuleField): RuleOp[] {
  switch (field) {
    case "title":
    case "artist":
    case "album":
    case "producer":
      return TEXT_OPS;
    case "plays":
      return NUMBER_OPS.filter((o) => o !== "empty" && o !== "not_empty");
    case "year":
    case "rating":
    case "length":
      return NUMBER_OPS;
    case "added":
      return ["in_last", "not_in_last", "before", "after"];
    case "source":
      return ["is", "is_not"];
    case "stored":
      return ["is"];
    case "playlists":
      return ["is", "ge", "le", "gt", "lt"];
  }
}

export function opLabel(field: RuleField, op: RuleOp): string {
  if (field === "playlists") {
    return { is: "exactly", ge: "at least", le: "at most", gt: "more than", lt: "fewer than" }[op as "is"] ?? op;
  }
  if (field === "added") {
    return { in_last: "in the last", not_in_last: "not in the last", before: "before", after: "after" }[op as "before"] ?? op;
  }
  switch (op) {
    case "contains": return "contains";
    case "not_contains": return "doesn't contain";
    case "is": return "is";
    case "is_not": return "isn't";
    case "starts_with": return "starts with";
    case "empty": return field === "title" || field === "artist" || field === "album" ? "is empty" : "is unknown";
    case "not_empty": return field === "title" || field === "artist" || field === "album" ? "isn't empty" : "is known";
    case "gt": return "more than";
    case "lt": return "less than";
    case "ge": return "at least";
    case "le": return "at most";
    case "between": return "between";
    default: return op;
  }
}

export const SOURCES = [
  { value: "youtube", label: "YouTube" },
  { value: "soundcloud", label: "SoundCloud" },
  { value: "local", label: "A file on this computer" },
] as const;

export const STORED = [
  { value: "downloaded", label: "downloaded" },
  { value: "streaming", label: "only streaming" },
] as const;

export const SORT_LABEL: Record<SortKey, string> = {
  title: "Title",
  artist: "Artist",
  album: "Album",
  released: "Released",
  added: "Date added",
  length: "Length",
  rating: "Rating",
  plays: "Plays",
};

export function sortsFor(have: Have): SortKey[] {
  const all: SortKey[] = ["title", "artist", "album", "released", "added", "length"];
  if (have.ratings) all.push("rating");
  if (have.plays) all.push("plays");
  return all;
}

/** A rule as a new row in the editor starts: a sensible first comparison. */
export function blankRule(field: RuleField): Rule {
  const op = opsFor(field)[0];
  switch (field) {
    case "source":
      return { field, op, value: "youtube" };
    case "stored":
      return { field, op, value: "streaming" };
    case "playlists":
      return { field, op: "is", value: 0, scope: { kind: "any" } };
    case "added":
      return { field, op, value: 30 };
    default:
      return { field, op };
  }
}

/** The comparison to switch to when the field changes: keeps what it can. */
export function withField(rule: Rule, field: RuleField): Rule {
  if (rule.field === field) return rule;
  return blankRule(field);
}

export function needsValue(rule: Rule): boolean {
  return rule.op !== "empty" && rule.op !== "not_empty";
}

export function needsSecond(rule: Rule): boolean {
  return rule.op === "between";
}

export type ValueKind = "text" | "number" | "date" | "source" | "stored";

export function valueKind(rule: Rule): ValueKind {
  switch (rule.field) {
    case "source": return "source";
    case "stored": return "stored";
    case "added": return rule.op === "before" || rule.op === "after" ? "date" : "number";
    case "title":
    case "artist":
    case "album":
    case "producer": return "text";
    default: return "number";
  }
}

const isNum = (v: unknown) => v !== undefined && v !== "" && Number.isFinite(Number(v));

/** What's missing or wrong in a rule, in a few words; null when it's ready. */
export function ruleProblem(rule: Rule): string | null {
  if (!needsValue(rule)) return null;
  const kind = valueKind(rule);
  const need = (ok: boolean, what: string) => (ok ? null : what);
  if (kind === "text") return need(String(rule.value ?? "").trim() !== "", "Type what to look for");
  if (kind === "date") return need(/^\d{4}-\d{2}-\d{2}$/.test(String(rule.value ?? "")), "Pick a date");
  if (kind === "source" || kind === "stored") return need(!!rule.value, "Pick one");
  if (!isNum(rule.value)) return "Type a number";
  if (needsSecond(rule) && !isNum(rule.value2)) return "Type the second number";
  const n = Number(rule.value);
  if (n < 0) return "Numbers start at 0";
  if (rule.field === "rating" && (n > 10 || (needsSecond(rule) && Number(rule.value2) > 10))) return "Ratings go up to 10";
  if ((rule.field === "playlists" || rule.field === "added") && !Number.isInteger(n)) return "Use a whole number";
  return null;
}

/** Every rule, those inside groups too. */
export function allRules(lines: Line[]): Rule[] {
  return lines.flatMap((l) => (isGroup(l) ? l.rules : [l]));
}

export function specProblem(spec: Spec): string | null {
  for (const r of allRules(spec.rules)) {
    const p = ruleProblem(r);
    if (p) return p;
  }
  if (spec.limit != null && (!Number.isInteger(spec.limit) || spec.limit < 1 || spec.limit > 5000)) {
    return "The limit is a whole number from 1 to 5000";
  }
  return null;
}

/** Typed text becomes numbers where the backend wants numbers. */
export function toRequest(spec: Spec): Spec {
  const num = (v: string | number | undefined) => (v === undefined ? undefined : Number(v));
  const rule = (r: Rule): Rule => {
    const kind = valueKind(r);
    const out: Rule = { field: r.field, op: r.op };
    if (needsValue(r)) {
      out.value = kind === "number" ? num(r.value) : String(r.value ?? "").trim();
      if (needsSecond(r)) out.value2 = num(r.value2);
    }
    if (r.field === "playlists") out.scope = r.scope ?? { kind: "any" };
    return out;
  };
  return {
    match_all: spec.match_all,
    rules: spec.rules
      .filter((l) => !isGroup(l) || l.rules.length > 0)
      .map((l) => (isGroup(l) ? { match_all: l.match_all, rules: l.rules.map(rule) } : rule(l))),
    sort: spec.sort,
    descending: spec.descending,
    limit: spec.limit,
  };
}

export interface Names {
  playlist: (id: number) => string | null;
  folder: (id: number) => string | null;
}

/** Where a playlist rule counts: " in the folder internet", nothing for all playlists. */
export function scopeWords(scope: Scope | undefined, names: Names): string {
  if (!scope || scope.kind === "any") return "";
  if (scope.kind === "playlist") return ` in the playlist ${names.playlist(scope.id) ?? "(deleted)"}`;
  return ` in the folder ${names.folder(scope.id) ?? "(deleted)"}`;
}

/** One rule as part of a sentence: "title contains “x”", "it's in no playlist". */
export function ruleWords(rule: Rule, names: Names): string {
  const field = FIELD_LABEL[rule.field].replace(" (minutes)", "").toLowerCase();
  const op = opLabel(rule.field, rule.op);
  if (rule.field === "playlists") {
    const n = Number(rule.value);
    const where = scopeWords(rule.scope, names);
    if (rule.op === "is" && n === 0) return `it's in no playlist${where}`;
    return `it's in ${op} ${n} ${n === 1 ? "playlist" : "playlists"}${where}`;
  }
  if (rule.field === "stored") return rule.value === "downloaded" ? "it's downloaded" : "it's only streaming";
  if (rule.field === "source") {
    const name = SOURCES.find((s) => s.value === rule.value)?.label ?? String(rule.value);
    return `source ${op} ${name}`;
  }
  if (valueKind(rule) === "text") return needsValue(rule) ? `${field} ${op} “${rule.value}”` : `${field} ${op}`;
  const be = rule.field === "plays" ? "are" : "is";
  if (!needsValue(rule)) return `${field} ${op}`;
  if (rule.field === "added") {
    if (rule.op === "in_last" || rule.op === "not_in_last") return `${field} is ${op} ${rule.value} days`;
    return `${field} is ${op} ${rule.value}`;
  }
  const unit = rule.field === "length" ? " minutes" : "";
  if (rule.op === "between") return `${field} ${be} between ${rule.value} and ${rule.value2}${unit}`;
  if (rule.op === "is") return `${field} ${be} ${rule.value}${unit}`;
  if (rule.op === "is_not") return `${field} ${be === "are" ? "aren't" : "isn't"} ${rule.value}${unit}`;
  return `${field} ${be} ${op} ${rule.value}${unit}`;
}

/** One stretch of the sentence: a rule, or the rules of a group. */
export interface Part {
  /** The group's own all/any; a lone rule has one item, so it doesn't matter. */
  all: boolean;
  words: string[];
  /** Several rules that belong together, shown in brackets. */
  bracket: boolean;
}

export const joinWord = (all: boolean) => (all ? "and" : "or");

export function specParts(spec: Spec, names: Names): Part[] {
  return spec.rules.map((l) =>
    isGroup(l)
      ? { all: l.match_all, words: l.rules.map((r) => ruleWords(r, names)), bracket: spec.rules.length > 1 && l.rules.length > 1 }
      : { all: true, words: [ruleWords(l, names)], bracket: false },
  );
}

/** The rules as one sentence: "Songs where artist is “a” and (plays are at least 2 or …)". */
export function specWords(spec: Spec, names: Names): string {
  if (spec.rules.length === 0) return spec.limit != null ? "Every song in your library" : "No rules yet";
  const lines = specParts(spec, names).map((p) => {
    const words = p.words.join(` ${joinWord(p.all)} `);
    return p.bracket ? `(${words})` : words;
  });
  return `Songs where ${lines.join(` ${joinWord(spec.match_all)} `)}`;
}

export function sortWords(spec: Spec): string {
  const base = `${SORT_LABEL[spec.sort].toLowerCase()}, ${spec.descending ? "descending" : "ascending"}`;
  return spec.limit != null ? `${base} · first ${spec.limit}` : base;
}

/** A new group starts with two rows, so its all/any means something. */
export function blankGroup(outerAll: boolean): Group {
  return { match_all: !outerAll, rules: [blankRule("title"), blankRule("title")] };
}

/** A list just made: no rules yet, so no songs until some are added. */
export function blankSpec(): Spec {
  return { match_all: true, rules: [], sort: "title", descending: false, limit: null };
}
