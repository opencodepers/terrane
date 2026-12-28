#!/usr/bin/env node
// Generate the Terrane Spectrum 2 token layer from the pinned official sources.
//
// Sources (pinned in tools/spectrum2/package.json):
//   @adobe/spectrum-tokens 15.9.1 (Apache-2.0)  -> dist/json/variables.json
//   @react-spectrum/s2 1.9.0 (Apache-2.0)        -> style/spectrum-theme.ts, src/*.tsx (motion)
//
// Outputs (never edited by hand):
//   web/src/spectrum-tokens.css
//   crates/terrane-app/src/spectrum_tokens.rs
//
// Usage:
//   node tools/spectrum2/generate.mjs          write both files
//   node tools/spectrum2/generate.mjs --check  fail if committed files differ
//
// Nothing in this script types a token value by hand: every value is read from
// the JSON or extracted from the S2 source with a parser.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "..", "..");
const TOKENS_PKG = path.join(HERE, "node_modules/@adobe/spectrum-tokens");
const S2_PKG = path.join(HERE, "node_modules/@react-spectrum/s2");

function readJson(file) {
  return JSON.parse(fs.readFileSync(file, "utf8"));
}

const tokensVersion = readJson(path.join(TOKENS_PKG, "package.json")).version;
const s2Version = readJson(path.join(S2_PKG, "package.json")).version;
const tokens = readJson(path.join(TOKENS_PKG, "dist/json/variables.json"));

// ---------------------------------------------------------------------------
// Token resolution. The token package stores three kinds of entries:
//   - colour tokens: sets.light / sets.dark (often with a nested ref set)
//   - scale tokens:  sets.desktop / sets.mobile
//   - plain tokens:  value only
// ---------------------------------------------------------------------------
function resolveRef(name, seen = 0) {
  if (seen > 16) throw new Error(`token ref loop at ${name}`);
  const entry = tokens[name];
  if (!entry) throw new Error(`unknown token ${name}`);
  if (entry.value !== undefined) return entry.value;
  if (entry.ref) return resolveRef(entry.ref.replace(/[{}]/g, ""), seen + 1);
  throw new Error(`token ${name} has no value or ref`);
}

function colourValue(name, theme) {
  let entry = tokens[name];
  let depth = 0;
  while (depth++ < 16) {
    const s = entry.sets && entry.sets[theme];
    if (!s) {
      if (entry.ref) {
        entry = tokens[entry.ref.replace(/[{}]/g, "")];
        continue;
      }
      throw new Error(`colour token ${name} has no ${theme} set`);
    }
    if (s.sets && s.sets[theme]) {
      const v = s.sets[theme];
      if (v.value !== undefined) return v.value;
      if (v.ref) {
        entry = tokens[v.ref.replace(/[{}]/g, "")];
        continue;
      }
    }
    if (s.value !== undefined) return s.value;
    if (s.ref) {
      entry = tokens[s.ref.replace(/[{}]/g, "")];
      continue;
    }
    throw new Error(`colour token ${name} ${theme} is empty`);
  }
  throw new Error(`colour token ${name} ${theme} did not resolve`);
}

function scaleValue(name, scale) {
  let entry = tokens[name];
  let depth = 0;
  while (depth++ < 16) {
    if (!entry.sets || !entry.sets[scale]) {
      if (entry.ref) {
        entry = tokens[entry.ref.replace(/[{}]/g, "")];
        continue;
      }
      throw new Error(`scale token ${name} has no ${scale} set`);
    }
    const v = entry.sets[scale];
    if (v.value !== undefined) return v.value;
    if (v.ref) {
      entry = tokens[v.ref.replace(/[{}]/g, "")];
      continue;
    }
    throw new Error(`scale token ${name} ${scale} is empty`);
  }
  throw new Error(`scale token ${name} ${scale} did not resolve`);
}

// ---------------------------------------------------------------------------
// Classify tokens.
// ---------------------------------------------------------------------------
const names = Object.keys(tokens).sort();
const colourNames = [];
const scaleNames = [];
const plainNames = [];
for (const name of names) {
  const sets = tokens[name].sets || {};
  if (sets.light || sets.dark) colourNames.push(name);
  else if (sets.desktop || sets.mobile) scaleNames.push(name);
  else plainNames.push(name);
}

// ---------------------------------------------------------------------------
// Motion values from @react-spectrum/s2 1.9.0 (the token package has none).
//   - easing curves: the timingFunction map in style/spectrum-theme.ts
//   - durations: every numeric transitionDuration / animationDuration in the
//     S2 style source and component sources (deduplicated, sorted)
// ---------------------------------------------------------------------------
const themeSrc = fs.readFileSync(path.join(S2_PKG, "style/spectrum-theme.ts"), "utf8");
const timingBlock = /const timingFunction = \{([\s\S]*?)\};/.exec(themeSrc);
if (!timingBlock) throw new Error("timingFunction map not found in @react-spectrum/s2 style/spectrum-theme.ts");
const easings = [];
for (const m of timingBlock[1].matchAll(/(['"]?)([a-z-]+)\1\s*:\s*'([^']+)'/g)) {
  easings.push({ name: m[2], value: m[3] });
}
if (!easings.length) throw new Error("no easing values parsed from @react-spectrum/s2");

const durationSet = new Set();
function scanDurations(src) {
  for (const m of src.matchAll(/(?:transitionDuration|animationDuration)\s*:\s*(\d+)/g)) durationSet.add(Number(m[1]));
}
scanDurations(themeSrc);
const srcDir = path.join(S2_PKG, "src");
for (const f of fs.readdirSync(srcDir)) {
  if (f.endsWith(".tsx") || f.endsWith(".ts")) scanDurations(fs.readFileSync(path.join(srcDir, f), "utf8"));
}
const durations = [...durationSet].sort((a, b) => a - b);
if (!durations.length) throw new Error("no motion durations parsed from @react-spectrum/s2");

// ---------------------------------------------------------------------------
// CSS output.
// ---------------------------------------------------------------------------
const cssName = (n) => `--s2-${n}`;
function cssBlock(selector, decls, indent = "  ") {
  return `${selector} {\n${decls.map(([k, v]) => `${indent}${k}: ${v};`).join("\n")}\n}\n`;
}
const hex = (s) => s; // CSS colours are written verbatim from the token JSON.

const css = [];
css.push("/* GENERATED FILE - DO NOT EDIT.");
css.push(` * Terrane Spectrum 2 token layer.`);
css.push(` * Source: @adobe/spectrum-tokens ${tokensVersion} (Apache-2.0), dist/json/variables.json`);
css.push(` * Motion: @react-spectrum/s2 ${s2Version} (Apache-2.0), style/spectrum-theme.ts + src`);
css.push(` * Regenerate: cd tools/spectrum2 && npm ci && node generate.mjs`);
css.push(` * Tokens: ${colourNames.length} colour x 2 themes, ${scaleNames.length} scale x 2 scales, ${plainNames.length} plain, ${easings.length} easings, ${durations.length} durations.`);
css.push(" */");
css.push("");
css.push("/* Motion (no motion values exist in @adobe/spectrum-tokens; read from @react-spectrum/s2). */");
css.push(cssBlock(":root", [
  ...easings.map((e) => [`--s2-ease-${e.name}`, e.value]),
  ...durations.map((d) => [`--s2-duration-${d}`, `${d}ms`]),
]));
css.push("/* Plain tokens (value only). */");
css.push(cssBlock(":root", plainNames.map((n) => [cssName(n), tokens[n].value])));
css.push("/* Desktop scale tokens (default). */");
css.push(cssBlock(":root", scaleNames.map((n) => [cssName(n), scaleValue(n, "desktop")])));
css.push("/* Mobile scale tokens (viewport 899px and narrower). */");
css.push("@media (max-width: 899px) {\n" + cssBlock(":root", scaleNames.map((n) => [cssName(n), scaleValue(n, "mobile")]), "    ") + "}\n");
css.push("/* Light colours (default and explicit light). */");
css.push(cssBlock(':root, [data-color-mode="light"]', colourNames.map((n) => [cssName(n), hex(colourValue(n, "light"))])));
css.push("/* Dark colours. */");
css.push(cssBlock('[data-color-mode="dark"]', colourNames.map((n) => [cssName(n), hex(colourValue(n, "dark"))])));
css.push("/* Auto mode follows the system colour scheme. */");
css.push("@media (prefers-color-scheme: dark) {\n" + cssBlock('[data-color-mode="auto"]', colourNames.map((n) => [cssName(n), hex(colourValue(n, "dark"))]), "    ") + "}\n");
css.push("/* Explicit light selector also wins over auto when both apply. */");
css.push("@media (prefers-color-scheme: light) {\n" + cssBlock('[data-color-mode="auto"]', colourNames.map((n) => [cssName(n), hex(colourValue(n, "light"))]), "    ") + "}\n");
const cssOut = css.join("\n");

// ---------------------------------------------------------------------------
// Rust output.
// ---------------------------------------------------------------------------
const rsName = (n) => "S2_" + n.toUpperCase().replace(/[^A-Z0-9]+/g, "_").replace(/^_+|_+$/g, "");
const seen = new Map();
function uniqueRs(n, suffix) {
  let key = rsName(n) + suffix;
  if (!seen.has(key)) {
    seen.set(key, 1);
    return key;
  }
  const c = seen.get(key) + 1;
  seen.set(key, c);
  return `${key}_${c}`;
}

// Emit one Rust const so that rustfmt leaves it unchanged: lines longer than
// 100 columns wrap after the `=`, with the trailing comment on the value line.
function rsLine(name, type, value, comment) {
  const head = `pub const ${name}: ${type} =`;
  const tail = comment !== undefined ? ` // ${comment}` : "";
  const full = `${head} ${value};${tail}`;
  // rustfmt counts the code without the trailing comment: a line stays on one
  // line when the code fits in 100 columns, however long the comment is.
  if (`${head} ${value};`.length <= 100) return full;
  return `${head}\n    ${value};${tail}`;
}

function parseColour(v) {
  let m = /^rgb\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)\s*\)$/.exec(v);
  if (m) return [Math.round(+m[1]), Math.round(+m[2]), Math.round(+m[3]), 255];
  m = /^rgba\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)\s*\)$/.exec(v);
  if (m) return [Math.round(+m[1]), Math.round(+m[2]), Math.round(+m[3]), Math.round(+m[4] * 255)];
  m = /^#([0-9a-fA-F]{6})$/.exec(v);
  if (m) {
    const n = parseInt(m[1], 16);
    return [(n >> 16) & 255, (n >> 8) & 255, n & 255, 255];
  }
  m = /^#([0-9a-fA-F]{3})$/.exec(v);
  if (m) {
    const n = parseInt(m[1], 16);
    return [((n >> 8) & 15) * 17, ((n >> 4) & 15) * 17, (n & 15) * 17, 255];
  }
  return null;
}
function parseF32(v) {
  if (typeof v !== "string") return null;
  const m = /^(-?[\d.]+)(px)?$/.exec(v.trim());
  if (m) return Number(m[1]);
  const r = /^(-?[\d.]+)\/([\d.]+)$/.exec(v.trim());
  if (r) return Number(r[1]) / Number(r[2]);
  return null;
}

const rs = [];
rs.push("// GENERATED FILE - DO NOT EDIT.");
rs.push("// Terrane Spectrum 2 token layer for the desktop editor (wgpu/winit).");
rs.push(`// Source: @adobe/spectrum-tokens ${tokensVersion} (Apache-2.0), dist/json/variables.json`);
rs.push(`// Motion: @react-spectrum/s2 ${s2Version} (Apache-2.0), style/spectrum-theme.ts + src`);
rs.push("// Regenerate: cd tools/spectrum2 && npm ci && node generate.mjs");
rs.push("#![allow(dead_code)]");
rs.push("");
rs.push(`/// Version of the @adobe/spectrum-tokens package that produced this file.`);
rs.push(`pub const SPECTRUM_TOKENS_VERSION: &str = "${tokensVersion}";`);
rs.push(`/// Version of the @react-spectrum/s2 package that produced the motion values.`);
rs.push(`pub const SPECTRUM_S2_VERSION: &str = "${s2Version}";`);
rs.push(`/// Number of colour tokens (each has a light and a dark constant).`);
rs.push(`pub const COLOUR_TOKEN_COUNT: usize = ${colourNames.length};`);
rs.push(`/// Number of scale tokens (each has a desktop and a mobile constant).`);
rs.push(`pub const SCALE_TOKEN_COUNT: usize = ${scaleNames.length};`);
rs.push(`/// Number of value-only tokens.`);
rs.push(`pub const PLAIN_TOKEN_COUNT: usize = ${plainNames.length};`);
rs.push("");
rs.push("// Motion: easing curves and durations (ms).");
for (const e of easings) {
  rs.push(`/// S2 timing function \`${e.name}\`: ${e.value}`);
  rs.push(`pub const S2_EASE_${e.name.toUpperCase().replace(/[^A-Z0-9]+/g, "_")}: &str = "${e.value}";`);
}
for (const d of durations) {
  rs.push(`/// S2 duration ${d} ms.`);
  rs.push(`pub const S2_DURATION_${d}MS: f32 = ${d}.0;`);
}
rs.push("");
rs.push("// Semantic colour tokens as [r, g, b, a]. Light and dark for every token.");
for (const n of colourNames) {
  for (const theme of ["LIGHT", "DARK"]) {
    const v = colourValue(n, theme.toLowerCase());
    const px = parseColour(v);
    if (!px) {
      // A few light/dark tokens are unitless values (for example opacity); emit them as text.
      rs.push(rsLine(uniqueRs(n, "_" + theme), "&str", `"${String(v).replace(/"/g, '\\"')}"`, String(v)));
      continue;
    }
    rs.push(rsLine(uniqueRs(n, "_" + theme), "[u8; 4]", `[${px.join(", ")}]`, String(v)));
  }
}
rs.push("");
rs.push("// Scale tokens (px) for the desktop and mobile scales.");
for (const n of scaleNames) {
  for (const scale of ["DESKTOP", "MOBILE"]) {
    const v = scaleValue(n, scale.toLowerCase());
    const f = parseF32(v);
    if (f === null) {
      rs.push(rsLine(uniqueRs(n, "_" + scale), "&str", `"${String(v).replace(/"/g, '\\"')}"`, String(v)));
    } else {
      const lit = Number.isInteger(f) ? `${f}.0` : String(f);
      rs.push(rsLine(uniqueRs(n, "_" + scale), "f32", lit, String(v)));
    }
  }
}
rs.push("");
rs.push("// Value-only tokens: numeric ones as f32 (px or unitless), others as &str.");
for (const n of plainNames) {
  const v = tokens[n].value;
  const f = parseF32(v);
  if (f === null) {
    rs.push(`pub const ${uniqueRs(n, "")}: &str = "${String(v).replace(/\\/g, "\\\\").replace(/"/g, '\\"')}";`);
  } else {
    const lit = Number.isInteger(f) ? `${f}.0` : String(f);
    rs.push(rsLine(uniqueRs(n, ""), "f32", lit, String(v)));
  }
}
rs.push("");
const rsOut = rs.join("\n");

// ---------------------------------------------------------------------------
// Write or check.
// ---------------------------------------------------------------------------
const outputs = [
  [path.join(ROOT, "web/src/spectrum-tokens.css"), cssOut],
  [path.join(ROOT, "crates/terrane-app/src/spectrum_tokens.rs"), rsOut],
];
const check = process.argv.includes("--check");
let stale = 0;
for (const [file, content] of outputs) {
  const rel = path.relative(ROOT, file);
  if (check) {
    const cur = fs.existsSync(file) ? fs.readFileSync(file, "utf8") : "";
    if (cur !== content) {
      console.error(`STALE ${rel}: regenerate with "cd tools/spectrum2 && node generate.mjs"`);
      stale++;
    } else {
      console.log(`ok ${rel}`);
    }
  } else {
    fs.writeFileSync(file, content);
    console.log(`wrote ${rel} (${content.length} bytes)`);
  }
}
console.log(`spectrum-tokens ${tokensVersion}, @react-spectrum/s2 ${s2Version}: ${colourNames.length} colour x2, ${scaleNames.length} scale x2, ${plainNames.length} plain, ${easings.length} easings, ${durations.length} durations`);
if (check && stale) process.exit(1);
