// Builds the backend and puts it where Tauri bundles it next to the app:
// src-tauri/binaries/murmur-backend-<target triple>[.exe].
//
// Usage: node scripts/build-backend.mjs [--release]

import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const repo = join(here, "..", "..");
const release = process.argv.includes("--release");

const triple = execFileSync("rustc", ["-vV"], { encoding: "utf8" }).match(/^host: (\S+)$/m)?.[1];
if (!triple) throw new Error("couldn't read the Rust target triple from `rustc -vV`");
const ext = process.platform === "win32" ? ".exe" : "";

// An installed backend carries Microsoft's C runtime inside itself, so it
// starts on a computer that never had it installed. (The app itself already
// does: the Tauri CLI sets this up for it.)
const env = { ...process.env };
if (release && process.platform === "win32") {
  env.RUSTFLAGS = `${env.RUSTFLAGS ?? ""} -C target-feature=+crt-static`.trim();
}

execFileSync("cargo", ["build", "-p", "murmur", ...(release ? ["--release"] : [])], {
  cwd: repo,
  stdio: "inherit",
  env,
});

const from = join(repo, "target", release ? "release" : "debug", `murmur${ext}`);
const toDir = join(here, "..", "src-tauri", "binaries");
mkdirSync(toDir, { recursive: true });
const to = join(toDir, `murmur-backend-${triple}${ext}`);
copyFileSync(from, to);
console.log(`backend: ${to}`);

// The installer bundles mpv, ffmpeg, yt-dlp and Deno from binaries/tools/
// (`npm run tools` fetches them; `tauri build` runs it). Tauri needs the
// folder to exist even for builds without them, such as dev builds and CI.
const tools = join(toDir, "tools");
if (!existsSync(tools)) {
  mkdirSync(tools, { recursive: true });
  writeFileSync(join(tools, "README.txt"), "No bundled tools in this build. Run `npm run tools` to fetch them.\r\n");
}
