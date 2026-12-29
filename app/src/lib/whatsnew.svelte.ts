// What changed in this version, shown once after an update and again from
// Settings > About. The words are CHANGELOG.md's, the same ones each GitHub
// release is published with, so there's nothing extra to write.

import changelog from "../../../CHANGELOG.md?raw";
import { get, put } from "./api";
import { appInfo } from "./updates";

export type Block = { kind: "heading" | "text"; text: string } | { kind: "list"; items: string[] };

export interface Release {
  version: string;
  blocks: Block[];
}

export const whatsNew = $state<{ releases: Release[]; updated: boolean }>({ releases: [], updated: false });

/** Every version in the changelog, newest first as written there. */
export function releases(text: string): Release[] {
  const all: Release[] = [];
  let release: Release | undefined;
  for (const line of text.split(/\r?\n/)) {
    const version = /^## +(\d+\.\d+\.\d+)/.exec(line)?.[1];
    if (version) {
      release = { version, blocks: [] };
      all.push(release);
      continue;
    }
    if (!release || !line.trim()) continue;
    const last = release.blocks.at(-1);
    if (line.startsWith("### ")) release.blocks.push({ kind: "heading", text: line.slice(4) });
    else if (line.startsWith("- ")) {
      if (last?.kind === "list") last.items.push(line.slice(2));
      else release.blocks.push({ kind: "list", items: [line.slice(2)] });
    } else release.blocks.push({ kind: "text", text: line.trim() });
  }
  return all;
}

function newer(a: string, b: string): boolean {
  const x = a.split(".").map((n) => parseInt(n, 10));
  const y = b.split(".").map((n) => parseInt(n, 10));
  const at = [0, 1, 2].find((i) => x[i] !== y[i]);
  return at !== undefined && x[at] > y[at];
}

/**
 * The versions to show someone on `version` who last saw `seen`: every one in
 * between, so a skipped version isn't lost. With nothing seen (the install is
 * older than this screen) just this one.
 */
export function unseen(all: Release[], version: string, seen: string | null): Release[] {
  return all.filter((r) => (seen === null ? r.version === version : newer(r.version, seen) && !newer(r.version, version)));
}

const remember = (version: string) => put("/api/whats-new", { version }).catch(() => {});

let running: string | null = null;

/** At start: opens the screen if Murmur was updated since it was last shown. */
export async function offerWhatsNew(text: string = changelog) {
  try {
    const version = (await appInfo())?.version;
    if (!version) return; // a plain browser has no version
    running = version;
    const { seen, fresh } = await get<{ seen: string | null; fresh: boolean }>("/api/whats-new");
    if (seen === version) return;
    const missed = fresh ? [] : unseen(releases(text), version, seen);
    if (!missed.length) return void (await remember(version));
    whatsNew.releases = missed;
    whatsNew.updated = true;
  } catch {
    /* the app works without it */
  }
}

/** From Settings: this version's changes. */
export function openWhatsNew(version: string, text: string = changelog) {
  running = version;
  whatsNew.releases = releases(text).filter((r) => r.version === version);
  whatsNew.updated = false;
}

/** Only closing it counts as seen: quit with it open and it comes back. */
export function closeWhatsNew() {
  whatsNew.releases = [];
  if (running) void remember(running);
}
