// Fetches the external tools the Windows installer bundles (mpv, ffmpeg,
// yt-dlp and Deno) into src-tauri/binaries/tools/, which Tauri adds to the
// installer as a resource next to the backend.
//
// Versions, download links and SHA-256 hashes are pinned in tools.json.
// Every download is checked against its hash before anything is unpacked,
// so a build never ships a file nobody checked. Downloads are cached in
// src-tauri/binaries/.tools-cache/; nothing here is committed.
//
// Usage: node scripts/fetch-tools.mjs [--force]

import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const binaries = join(here, "..", "src-tauri", "binaries");
const out = join(binaries, "tools");
const cache = join(binaries, ".tools-cache");
const force = process.argv.includes("--force");
const { tools } = JSON.parse(readFileSync(join(here, "tools.json"), "utf8"));

if (process.platform !== "win32") {
  console.log("tools: bundled tools are Windows builds; skipping on this platform");
  process.exit(0);
}

// The files each tool's folder ends up with.
const expected = (t) => [
  ...Object.values(t.archive?.extract ?? {}),
  ...t.files.map((f) => f.as),
];
const stamp = join(out, "versions.json");
const wanted = JSON.stringify(Object.fromEntries(tools.map((t) => [t.name, t.version])), null, 2);
const complete =
  existsSync(stamp) &&
  readFileSync(stamp, "utf8") === wanted &&
  tools.every((t) => expected(t).every((f) => existsSync(join(out, t.name, f))));
if (complete && !force) {
  console.log(`tools: up to date in ${out}`);
  process.exit(0);
}

const sha256 = (path) => createHash("sha256").update(readFileSync(path)).digest("hex");

/** Downloads `url` into the cache (once) and checks its hash. */
async function fetchChecked(url, hash) {
  mkdirSync(cache, { recursive: true });
  const name = url.split("/").pop();
  const path = join(cache, `${hash.slice(0, 16)}-${name}`);
  if (existsSync(path) && sha256(path) === hash) return path;
  console.log(`tools: downloading ${url}`);
  const res = await fetch(url, { redirect: "follow" });
  if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`);
  const body = Buffer.from(await res.arrayBuffer());
  const got = createHash("sha256").update(body).digest("hex");
  if (got !== hash) {
    throw new Error(`${url}: SHA-256 is ${got}, expected ${hash}. Not using it.`);
  }
  writeFileSync(path, body);
  return path;
}

// Windows' own tar (libarchive) reads .zip and .7z.
const tar = join(process.env.SystemRoot ?? "C:\\Windows", "System32", "tar.exe");

rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
for (const t of tools) {
  const dir = join(out, t.name);
  mkdirSync(dir, { recursive: true });
  if (t.archive) {
    const archive = await fetchChecked(t.archive.url, t.archive.sha256);
    // Unpack only the listed members, into a fresh folder of their own.
    const tmp = join(cache, `unpack-${t.name}`);
    rmSync(tmp, { recursive: true, force: true });
    mkdirSync(tmp, { recursive: true });
    const members = Object.keys(t.archive.extract);
    execFileSync(tar, ["-xf", archive, "-C", tmp, ...members], { stdio: "inherit" });
    for (const [from, to] of Object.entries(t.archive.extract)) {
      copyFileSync(join(tmp, ...from.split("/")), join(dir, to));
    }
    rmSync(tmp, { recursive: true, force: true });
  }
  for (const f of t.files) {
    copyFileSync(await fetchChecked(f.url, f.sha256), join(dir, f.as));
  }
  console.log(`tools: ${t.name} ${t.version}`);
}

const readme = [
  "Programs bundled with Murmur",
  "",
  "Murmur runs these as separate programs. Each keeps its own license, which is",
  "in its folder here. Murmur keeps its own copy of yt-dlp up to date in its",
  "data folder; the copy here is only the starting point.",
  "",
  ...tools.flatMap((t) => [
    `${t.name} ${t.version}`,
    `  License: ${t.license}`,
    `  Home:    ${t.homepage}`,
    `  Source:  ${t.source}`,
    `  From:    ${(t.archive?.url ?? t.files[0].url)}`,
    "",
  ]),
].join("\r\n");
writeFileSync(join(out, "README.txt"), readme);
writeFileSync(stamp, wanted);
console.log(`tools: ready in ${out}`);
