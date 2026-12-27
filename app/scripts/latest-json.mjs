// Writes what a release needs beside its signed installer: latest.json, which
// installed copies read to find the update, and the release notes.
//
// Stops unless the signature is good for the key installed copies hold, so a
// wrong secret can't publish an update nobody can install.
//
// Usage: node scripts/latest-json.mjs <folder with the installer and its .sig>
// Needs MURMUR_UPDATE_PUBKEY, and GITHUB_REPOSITORY for the download address.

import { createHash, createPublicKey, verify } from "node:crypto";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

/** The bytes on the second line of a base64-wrapped minisign file. */
const minisign = (base64) => Buffer.from(Buffer.from(base64.trim(), "base64").toString("utf8").split("\n")[1] ?? "", "base64");

/** Whether `signature` (a .sig file's text) is `pubkey`'s signature of `file`. */
export function signedBy(file, signature, pubkey) {
  // A key is: algorithm (2), key id (8), key (32). A signature: algorithm (2),
  // key id (8), signature (64). "ED" signs the file's BLAKE2b-512 hash.
  const key = minisign(pubkey);
  const sig = minisign(signature);
  if (key.length !== 42 || sig.length !== 74 || sig.toString("latin1", 0, 2) !== "ED") return false;
  if (!key.subarray(2, 10).equals(sig.subarray(2, 10))) return false;
  const x = key.subarray(10).toString("base64url");
  const publicKey = createPublicKey({ key: { kty: "OKP", crv: "Ed25519", x }, format: "jwk" });
  return verify(null, createHash("blake2b512").update(file).digest(), publicKey, sig.subarray(10));
}

/** The changelog's section for `version`, without its heading. */
export function notes(changelog, version) {
  const lines = changelog.split(/\r?\n/);
  const start = lines.findIndex((l) => l === `## ${version}` || l.startsWith(`## ${version} `));
  if (start < 0) return "";
  const end = lines.findIndex((l, i) => i > start && l.startsWith("## "));
  return lines.slice(start + 1, end < 0 ? undefined : end).join("\n").trim();
}

export function manifest({ version, repository, installer, signature, date }) {
  return {
    version,
    notes: `https://github.com/${repository}/releases/tag/v${version}`,
    pub_date: date,
    platforms: {
      "windows-x86_64": {
        url: `https://github.com/${repository}/releases/download/v${version}/${installer}`,
        signature: signature.trim(),
      },
    },
  };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const app = join(dirname(fileURLToPath(import.meta.url)), "..");
  const folder = process.argv[2];
  const fail = (why) => {
    console.error(why);
    process.exit(1);
  };
  const { version } = JSON.parse(readFileSync(join(app, "src-tauri", "tauri.conf.json"), "utf8"));
  const installer = readdirSync(folder).find((f) => f.endsWith("-setup.exe") && f.includes(`_${version}_`));
  if (!installer) fail(`No installer for ${version} in ${folder}.`);
  const signature = readFileSync(join(folder, `${installer}.sig`), "utf8");
  if (!signedBy(readFileSync(join(folder, installer)), signature, process.env.MURMUR_UPDATE_PUBKEY ?? ""))
    fail("The signature doesn't match the public key. Check the signing secrets.");
  const text = notes(readFileSync(join(app, "..", "CHANGELOG.md"), "utf8"), version);
  if (!text) fail(`CHANGELOG.md has no section for ${version}.`);
  const latest = manifest({ version, repository: process.env.GITHUB_REPOSITORY, installer, signature, date: new Date().toISOString() });
  writeFileSync(join(folder, "latest.json"), `${JSON.stringify(latest, null, 2)}\n`);
  writeFileSync(join(folder, "notes.md"), `${text}\n`);
}
