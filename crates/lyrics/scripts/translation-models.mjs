// Writes src/translate/models.json: Mozilla's current translation models for
// the languages Murmur offers, pinned by the SHA-256 of each file as it's
// downloaded. Run it to add a language or take newer models (it downloads
// every file, about 1.1 GB):
//
//   node crates/lyrics/scripts/translation-models.mjs
//
// A new language also needs a row in LANGUAGES (src/translate/mod.rs) and a
// way to be recognized (src/language.rs).
import { createHash } from "node:crypto";
import { writeFileSync } from "node:fs";

const REGISTRY =
  "https://storage.googleapis.com/moz-fx-translations-data--303e-prod-translations-data/db/models.json";
const LANGUAGES =
  "es fr de it pt nl pl cs sv da nb fi hu ro tr id vi ru uk el ar he hi th ja ko zh".split(" ");
// Not the lexical shortlist: it makes translating a third faster and lyrics
// noticeably worse (cut-off words, English left in).
const NAMES = { model: "model", vocab: "vocab", srcVocab: "srcvocab", trgVocab: "trgvocab" };

const { baseUrl, models } = await (await fetch(REGISTRY)).json();

/** The smaller of the released ones, where there are two. */
function released(pair) {
  const all = models[pair].filter((m) => ["Release", "Release Android"].includes(m.releaseStatus));
  if (!all.length) throw new Error(`no released model for ${pair}`);
  return all.find((m) => m.architecture === "base-memory") ?? all[0];
}

async function row(from, into) {
  const { files } = released(`${from}-${into}`);
  const folder = files.model.path.split("/").slice(1, -1).join("/");
  const out = [];
  for (const [kind, name] of Object.entries(NAMES)) {
    if (!files[kind]) continue;
    const { path } = files[kind];
    const res = await fetch(`${baseUrl}/${path}`);
    if (!res.ok) throw new Error(`${path}: ${res.status}`);
    const data = Buffer.from(await res.arrayBuffer());
    const sha256 = createHash("sha256").update(data).digest("hex");
    out.push({ name, remote: path.split("/").at(-1), size: data.length, sha256 });
  }
  return { from, into, folder, files: out };
}

const rows = [];
for (const l of LANGUAGES) rows.push(...(await Promise.all([row(l, "en"), row("en", l)])));
const text = rows
  .map((r) => {
    const files = r.files.map((f) => `    ${JSON.stringify(f)}`).join(",\n");
    return `  {"from": "${r.from}", "into": "${r.into}", "folder": "${r.folder}", "files": [\n${files}\n  ]}`;
  })
  .join(",\n");
writeFileSync(new URL("../src/translate/models.json", import.meta.url), `[\n${text}\n]\n`);
console.log(`${rows.length} models`);
