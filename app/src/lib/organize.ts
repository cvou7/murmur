// Auto-organize: what the backend says about a preview and its
// runs, and how the screen shows paths.

export type Scope = { kind: "library" } | { kind: "folder"; path: string } | { kind: "songs"; ids: number[] };

export interface Preset {
  pattern: string;
  label: string;
}

export interface Item {
  track_id: number;
  title: string;
  artist: string | null;
  root: string | null;
  from: string;
  to: string | null;
  status: "move" | "in_place" | "left";
  reason: string | null;
}

export interface Plan {
  items: Item[];
  to_move: number;
  in_place: number;
  left: number;
}

export interface Problem {
  title: string;
  path: string;
  reason: string;
}

export interface Run {
  id: number;
  started_at: string;
  finished_at: string | null;
  pattern: string;
  scope: string;
  moved: number;
  failed: Problem[];
  folders_removed: number;
  undone_at: string | null;
  moved_back: number;
  undo_left: Problem[];
  /** Songs a run on its own left where they were. */
  left_in_place?: Problem[];
}

export interface Status {
  presets: Preset[];
  pattern: string;
  remove_empty: boolean;
  /** New downloads and edited songs move into the layout on their own. */
  auto: boolean;
  folders: string[];
  runs: Run[];
}

/** A path from inside its library folder ("Otuka\Mirror Lake\03 Glass.mp3"). */
export function relative(path: string, root: string | null): string {
  if (!root) return path;
  const norm = (s: string) => s.replace(/\//g, "\\").replace(/\\+$/, "");
  const p = norm(path);
  const r = norm(root);
  if (p.toLowerCase().startsWith(r.toLowerCase() + "\\")) return p.slice(r.length + 1);
  return p;
}

/** "Whole library", a folder's name, or "3 selected songs". */
export function scopeLabel(s: Scope, roots: string[]): string {
  if (s.kind === "library") return "Whole library";
  if (s.kind === "songs") return s.ids.length === 1 ? "1 selected song" : `${s.ids.length.toLocaleString()} selected songs`;
  const root = roots.find((r) => r.toLowerCase().replace(/\//g, "\\") === s.path.toLowerCase().replace(/\//g, "\\"));
  return root ?? s.path;
}

/** One line about a run for the history list. */
export function runSummary(r: Run): string {
  const parts = [`${r.moved.toLocaleString()} ${r.moved === 1 ? "file" : "files"} moved`];
  if (r.failed.length) parts.push(`${r.failed.length} couldn't be`);
  const stayed = r.left_in_place?.length ?? 0;
  if (stayed) parts.push(`${stayed} stayed where ${stayed === 1 ? "it was" : "they were"}`);
  if (r.folders_removed) parts.push(`${r.folders_removed} empty ${r.folders_removed === 1 ? "folder" : "folders"} removed`);
  if (r.undone_at) {
    parts.push(`undone: ${r.moved_back.toLocaleString()} moved back`);
    if (r.undo_left.length) parts.push(`${r.undo_left.length} left where ${r.undo_left.length === 1 ? "it was" : "they were"}`);
  }
  return parts.join(" · ");
}
