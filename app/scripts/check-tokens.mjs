// Fails when a style uses a raw value instead of a design token.
// Checks .css files and the <style> blocks and style="" attributes of .svelte
// files under src/. Only src/lib/tokens.css may hold raw values.
//
// Usage: node scripts/check-tokens.mjs [files...]   (defaults to all of src/)

import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";

const TOKENS_FILE = join("src", "lib", "tokens.css");

const RULES = [
  { name: "hex color", re: /#[0-9a-fA-F]{3,8}\b/g },
  { name: "color function", re: /\b(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch|color)\(/g },
  {
    name: "named color",
    re: /(?<![\w-])(?:white|black|red|green|blue|gray|grey|orange|yellow|purple|pink)(?![\w-])/g,
  },
  { name: "raw length", re: /(?<![\w-])\d*\.?\d+(?:px|rem|em|pt|vh|vw)\b/g },
  { name: "raw duration", re: /(?<![\w-])\d*\.?\d+m?s\b/g },
  { name: "font-family without a token", re: /font-family:(?!\s*var\()/g },
  { name: "box-shadow without a token", re: /box-shadow:(?!\s*(?:var\(|none))/g },
];

function walk(dir) {
  const out = [];
  for (const name of readdirSync(dir)) {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) out.push(...walk(p));
    else if (p.endsWith(".css") || p.endsWith(".svelte")) out.push(p);
  }
  return out;
}

/** The parts of a file that are styles, with their starting line numbers. */
function styleParts(file, text) {
  if (file.endsWith(".css")) return [{ text, line: 1, css: true }];
  const parts = [];
  const lineAt = (i) => text.slice(0, i).split("\n").length;
  for (const m of text.matchAll(/<style[^>]*>([\s\S]*?)<\/style>/g)) {
    parts.push({ text: m[1], line: lineAt(m.index + m[0].indexOf(">") + 1), css: true });
  }
  for (const m of text.matchAll(/\bstyle="([^"]*)"/g)) {
    parts.push({ text: m[1], line: lineAt(m.index) });
  }
  return parts;
}

export function check(file, text) {
  const problems = [];
  for (const part of styleParts(file, text)) {
    // Comments may mention anything.
    const body = part.text.replace(/\/\*[\s\S]*?\*\//g, (c) => c.replace(/[^\n]/g, " "));
    // In a style="" attribute, a Svelte expression ({...}) computes a value at
    // run time, like `{offset}px`; only the literal text is checked.
    const code = part.css ? body : body.replace(/\{[^{}]*\}/g, (c) => c.replace(/[^\n]/g, " "));
    const lines = code.split("\n");
    lines.forEach((l, i) => {
      if (/^\s*@import\b/.test(l)) return;
      for (const rule of RULES) {
        for (const m of l.matchAll(rule.re)) {
          problems.push({ file, line: part.line + i, rule: rule.name, text: m[0] });
        }
      }
    });
  }
  return problems;
}

const isMain = import.meta.url === `file://${process.argv[1]}` || process.argv[1]?.endsWith("check-tokens.mjs");
if (isMain) {
  const files = (process.argv.length > 2 ? process.argv.slice(2) : walk("src")).filter(
    (f) => relative(".", f) !== TOKENS_FILE,
  );
  const problems = files.flatMap((f) => check(f, readFileSync(f, "utf8")));
  for (const p of problems) {
    console.error(`${p.file}:${p.line}: ${p.rule} \`${p.text}\`: use a token from ${TOKENS_FILE}`);
  }
  if (problems.length) {
    console.error(`\n${problems.length} raw style value(s) found.`);
    process.exit(1);
  }
  console.log(`Design tokens: ${files.length} files checked, no raw values.`);
}
