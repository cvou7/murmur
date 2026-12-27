// Builds "Murmur Trial": an installer for trying Murmur on a computer that
// already runs it. It installs beside the real one and shares nothing with it:
// its own program, settings, database, port and music folder
// (`Music/Murmur Trial`, so nothing in it changes real files unless added).
//
// Usage: npm run build:trial

import { execFileSync } from "node:child_process";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const app = join(dirname(fileURLToPath(import.meta.url)), "..");
const tauri = join(dirname(createRequire(import.meta.url).resolve("@tauri-apps/cli/package.json")), "tauri.js");

execFileSync(process.execPath, [tauri, "build", "--config", "src-tauri/tauri.trial.conf.json"], {
  cwd: app,
  stdio: "inherit",
  env: { ...process.env, MURMUR_TRIAL: "1" },
});
