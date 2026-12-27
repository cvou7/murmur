// Writes THIRD-PARTY-NOTICES.md: everything inside the Windows installer or
// downloaded by the app that isn't Murmur's own, with the license texts its
// terms ask us to pass on. Run it again whenever dependencies change:
//
//   cd app && npm ci && node scripts/notices.mjs
//
// The crates and npm packages are read from the lock files. The programs and
// models are listed by hand in notices-header.md.
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(process.argv[2] ?? join(here, "../.."));
const LICENSE_FILE = /^(licen[sc]e|copying|notice|copyright|unlicense)/i;

function licenseFiles(dir) {
  return readdirSync(dir)
    .filter((f) => LICENSE_FILE.test(f) && statSync(join(dir, f)).isFile())
    .sort()
    .map((f) => readFileSync(join(dir, f), "utf8").replace(/\r\n/g, "\n").trim());
}

// Crates reached through normal dependencies (not build or test ones).
function crates(manifestDir) {
  const meta = JSON.parse(
    execFileSync(
      "cargo",
      ["metadata", "--format-version", "1", "--locked", "--filter-platform", "x86_64-pc-windows-msvc"],
      { cwd: manifestDir, encoding: "utf8", maxBuffer: 1 << 28 },
    ),
  );
  const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
  const seen = new Set();
  const queue = [...meta.workspace_members];
  while (queue.length) {
    const id = queue.pop();
    if (seen.has(id)) continue;
    seen.add(id);
    for (const dep of nodes.get(id).deps) {
      if (dep.dep_kinds.some((k) => k.kind === null)) queue.push(dep.pkg);
    }
  }
  return meta.packages
    .filter((p) => seen.has(p.id) && p.source)
    .map((p) => ({
      name: p.name,
      version: p.version,
      license: p.license ?? "see its license file",
      url: p.repository ?? `https://crates.io/crates/${p.name}`,
      texts: licenseFiles(dirname(p.manifest_path)),
    }));
}

// npm packages in the built UI: the app's dependencies and Svelte, whose
// runtime is compiled into it, with everything they depend on.
function npmPackages(appDir) {
  const own = JSON.parse(readFileSync(join(appDir, "package.json"), "utf8"));
  const lock = JSON.parse(readFileSync(join(appDir, "package-lock.json"), "utf8")).packages;
  const seen = new Set();
  const queue = [...Object.keys(own.dependencies), "svelte"];
  const out = [];
  while (queue.length) {
    const name = queue.pop();
    const key = `node_modules/${name}`;
    if (seen.has(name) || !lock[key]) continue;
    seen.add(name);
    queue.push(...Object.keys(lock[key].dependencies ?? {}));
    // Type declarations only: nothing of theirs ends up in the app.
    if (name.startsWith("@types/")) continue;
    const dir = join(appDir, key);
    if (!existsSync(dir)) throw new Error(`${name} isn't installed; run npm ci in app/ first`);
    out.push({
      name,
      version: lock[key].version,
      license: lock[key].license ?? "see its license file",
      url: `https://www.npmjs.com/package/${name}`,
      texts: licenseFiles(dir),
    });
  }
  return out;
}

const byKey = new Map();
for (const p of [...crates(root), ...crates(join(root, "app/src-tauri")), ...npmPackages(join(root, "app"))]) {
  byKey.set(`${p.name} ${p.version}`, p);
}
const all = [...byKey.keys()].sort().map((k) => byKey.get(k));

// Identical license texts are printed once.
const texts = new Map();
for (const p of all) {
  for (const t of p.texts) {
    if (!texts.has(t)) texts.set(t, { n: texts.size + 1, users: [] });
    texts.get(t).users.push(`${p.name} ${p.version}`);
  }
}

const header = readFileSync(join(here, "notices-header.md"), "utf8").trimEnd();
const rows = all.map((p) => {
  const refs = p.texts.map((t) => texts.get(t).n).join(", ");
  return `| [${p.name}](${p.url}) | ${p.version} | ${p.license} | ${refs || "none in the package"} |`;
});
const bodies = [...texts].map(
  ([t, { n, users }]) => `### Text ${n}\n\nFor: ${users.join(", ")}\n\n\`\`\`\`text\n${t}\n\`\`\`\``,
);

// The Japanese dictionary (romaji lyrics) carries its own license.
const naist = join(root, "crates/lyrics/NAIST-JDIC-COPYING.txt");
const dictionary = existsSync(naist)
  ? `\n## NAIST Japanese Dictionary\n\n\`\`\`\`text\n${readFileSync(naist, "utf8").replace(/\r\n/g, "\n").trim()}\n\`\`\`\`\n`
  : "";

writeFileSync(
  join(root, "THIRD-PARTY-NOTICES.md"),
  `${header}
${dictionary}
## Rust crates and npm packages (${all.length})

Some packages publish no license file; for those the table names the license they declare.

| Package | Version | License | Texts below |
|---|---|---|---|
${rows.join("\n")}

## License texts

${bodies.join("\n\n")}
`,
);
console.log(`${all.length} packages, ${texts.size} license texts`);
const bare = all.filter((p) => !p.texts.length);
if (bare.length) console.log(`No license file: ${bare.map((p) => `${p.name} (${p.license})`).join(", ")}`);
