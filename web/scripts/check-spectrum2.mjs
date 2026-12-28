#!/usr/bin/env node
// Spectrum 2 enforcement check for Terrane Web.
//
// Fails when:
//   1. the generated token layer is stale against the pinned official sources
//      (runs tools/spectrum2/generate.mjs --check; needs tools/spectrum2/node_modules)
//   2. any CSS, HTML or JS outside web/src/spectrum-tokens.css hard-codes a
//      colour, a px/rem font size, a px/rem spacing length or a px/rem radius
//   3. any var(--s2-*) reference is not defined by the generated token file
//   4. any interactive control (button, input, select, link) lacks an S2
//      component class
//   5. the bundled fonts or their OFL licence files are missing, or the font
//      stack no longer asks for Adobe Clean, then Source Sans 3, then Inter
//
// Run: node web/scripts/check-spectrum2.mjs

import fs from "node:fs";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const WEB = path.resolve(here, "..");
const ROOT = path.resolve(WEB, "..");
const TOKENS = path.join(WEB, "src/spectrum-tokens.css");

let failed = 0;
function check(name, problems) {
  if (problems.length) {
    failed += problems.length;
    console.log(`FAIL ${name}`);
    for (const p of problems.slice(0, 25)) console.log(`  - ${p}`);
    if (problems.length > 25) console.log(`  - ... and ${problems.length - 25} more`);
  } else {
    console.log(`ok   ${name}`);
  }
}

// 1. Generated token file is current and complete.
const genProblems = [];
try {
  execFileSync(process.execPath, [path.join(ROOT, "tools/spectrum2/generate.mjs"), "--check"], { cwd: ROOT, stdio: "pipe" });
} catch (err) {
  genProblems.push("generated token files are stale or the generator failed: " + String(err.stderr || err.message || err).trim().split("\n").slice(0, 3).join(" | "));
}
const tokenCss = fs.readFileSync(TOKENS, "utf8");
if (!/Source: @adobe\/spectrum-tokens 15\.9\.1/.test(tokenCss)) genProblems.push("web/src/spectrum-tokens.css is not generated from @adobe/spectrum-tokens 15.9.1");
if (!/@react-spectrum\/s2 1\.9\.0/.test(tokenCss)) genProblems.push("motion values are not attributed to @react-spectrum/s2 1.9.0");
const declared = new Set([...tokenCss.matchAll(/(--s2-[a-z0-9-]+)\s*:/g)].map((m) => m[1]));
for (const need of [
  "--s2-accent-background-color-default", "--s2-neutral-background-color-default", "--s2-negative-background-color-default",
  "--s2-informative-background-color-default", "--s2-notice-background-color-default", "--s2-positive-background-color-default",
  "--s2-background-base-color", "--s2-background-layer-1-color", "--s2-background-layer-2-color",
  "--s2-neutral-content-color-default", "--s2-focus-indicator-color", "--s2-disabled-background-color",
  "--s2-component-height-100", "--s2-component-height-200", "--s2-corner-radius-medium-default", "--s2-border-width-100",
  "--s2-ease-default", "--s2-duration-150", "--s2-body-size-s", "--s2-heading-size-xs",
]) if (!declared.has(need)) genProblems.push(`missing required token ${need}`);
// light and dark, desktop and mobile blocks must all be present
for (const block of [':root, [data-color-mode="light"]', '[data-color-mode="dark"]', "@media (max-width: 899px)", "prefers-color-scheme: dark", "prefers-color-scheme: light"]) {
  if (!tokenCss.includes(block)) genProblems.push(`token file has no ${block} block`);
}
check(`generated Spectrum 2 token layer (${declared.size} custom properties, version 15.9.1, motion from @react-spectrum/s2 1.9.0)`, genProblems);

// 2. No hard-coded colour, font size, spacing or radius outside the token file.
const files = ["index.html", "gallery.html", "src/s2.css", "src/app.css", "src/gallery.css", "src/app.js", "src/icons.js", "src/persist.js", "src/wasm.js", "src/engine-client.js", "src/engine-worker.js"]
  .map((f) => path.join(WEB, f)).filter((f) => fs.existsSync(f));
const literalProblems = [];
const hexRe = /#[0-9a-fA-F]{3,8}\b/;
const rgbRe = /\b(?:rgba?|hsla?)\s*\(/;
const pxRe = /-?(?:\d+\.?\d*|\.\d+)(?:px|rem|pt)\b/;
const SPACING_PROPS = /^(?:padding|margin|gap|row-gap|column-gap|font-size|border-radius|letter-spacing|inset|top|left|right|bottom|outline-offset|width|height|min-width|max-width|min-height|max-height|flex-basis)/;
for (const file of files) {
  const rel = path.relative(WEB, file);
  const isCss = file.endsWith(".css");
  const isHtml = file.endsWith(".html");
  const src = fs.readFileSync(file, "utf8");
  if (isCss) {
    const lines = src.split("\n");
    lines.forEach((line, i) => {
      const code = line.replace(/\/\*.*?\*\//g, "");
      if (/^\s*\/\*/.test(code) || code.trim().startsWith("*")) return;
      if (hexRe.test(code)) literalProblems.push(`${rel}:${i + 1} hard-coded colour: ${code.trim().slice(0, 80)}`);
      if (rgbRe.test(code)) literalProblems.push(`${rel}:${i + 1} hard-coded colour function: ${code.trim().slice(0, 80)}`);
      if (/@media/.test(code)) return; // breakpoints only
      for (const decl of code.split(";")) {
        const idx = decl.indexOf(":");
        if (idx < 0) continue;
        const prop = decl.slice(0, idx).trim().replace(/^[^a-z-]+/, "");
        const val = decl.slice(idx + 1);
        if (prop.startsWith("--")) continue;
        if (SPACING_PROPS.test(prop) && pxRe.test(val)) {
          literalProblems.push(`${rel}:${i + 1} hard-coded length in ${prop}: ${val.trim().slice(0, 60)}`);
        }
      }
    });
  } else {
    if (isHtml && /<style[\s>]/i.test(src)) {
      literalProblems.push(`${rel} has an inline <style> block outside the token file`);
    }
    const lines = src.split("\n");
    lines.forEach((line, i) => {
      const trimmed = line.trim();
      if (/^\s*(\/\/|\*|\/\*)/.test(trimmed)) return;
      if (hexRe.test(trimmed) && /colou?r|background|fill|stroke|border|style=/i.test(trimmed)) {
        literalProblems.push(`${rel}:${i + 1} hard-coded colour literal: ${trimmed.slice(0, 90)}`);
      }
      if (rgbRe.test(trimmed) && /style|background|colou?r|stroke|fill/i.test(trimmed)) {
        literalProblems.push(`${rel}:${i + 1} hard-coded colour function: ${trimmed.slice(0, 90)}`);
      }
      if (/style="/.test(trimmed) && pxRe.test(trimmed)) {
        literalProblems.push(`${rel}:${i + 1} hard-coded length in inline style: ${trimmed.slice(0, 90)}`);
      }
    });
  }
}
check("no hard-coded colour, font size, spacing or radius outside spectrum-tokens.css", literalProblems);

// 3. Every var(--s2-*) reference resolves to a generated token or a local role listed here.
const localVars = new Set(["--s2-font-family", "--s2-font-family-mono", "--s2-workspace-max", "--s2-slider-fill", "--s2-floatbar-offset", "--s2-radius-pill"]);
const refProblems = [];
for (const file of files) {
  const rel = path.relative(WEB, file);
  const src = fs.readFileSync(file, "utf8");
  for (const m of src.matchAll(/var\((--s2-[a-z0-9-]+)/g)) {
    if (!declared.has(m[1]) && !localVars.has(m[1])) refProblems.push(`${rel}: undefined token ${m[1]}`);
  }
}
check("every var(--s2-*) reference resolves to the generated token layer", [...new Set(refProblems)]);

// 4. Every interactive control carries an S2 component class.
const S2_CONTROL = /\bs2-(Button|ActionButton|Tab|Card|TextField|NumberField|SearchField|Slider|Switch|Checkbox|Picker-input|Link|CloseButton)\b/;
const controlProblems = [];
function scanControls(rel, src, startLine = 1) {
  const lines = src.split("\n");
  lines.forEach((line, i) => {
    if (/^\s*(\/\/|\*|\/\*)/.test(line.trim())) return;
    for (const tag of line.matchAll(/<(button|input|select|a)\b([^>]*)>/g)) {
      const attrs = tag[2];
      const cls = /class="([^"]*)"/.exec(attrs);
      if (!cls || !S2_CONTROL.test(cls[1])) {
        controlProblems.push(`${rel}:${startLine + i} <${tag[1]}> has no S2 component class: ${tag[0].slice(0, 110)}`);
      }
    }
  });
}
for (const f of ["index.html", "gallery.html", "src/app.js"]) scanControls(f, fs.readFileSync(path.join(WEB, f), "utf8"));
check("every interactive control carries its S2 component class", [...new Set(controlProblems)]);

// 5. Fonts: free two bundled with OFL, stack order Adobe Clean -> Source Sans 3 -> Inter.
const fontProblems = [];
for (const f of ["vendor/fonts/SourceSans3-latin-var.woff2", "vendor/fonts/Inter-latin-var.woff2", "vendor/fonts/SourceSans3-OFL.txt", "vendor/fonts/Inter-OFL.txt", "vendor/fonts.css"]) {
  if (!fs.existsSync(path.join(WEB, f))) fontProblems.push(`missing ${f}`);
}
for (const f of ["vendor/primer.css", "vendor/primer-primitives-dark.css", "vendor/primer-primitives-light.css"]) {
  if (fs.existsSync(path.join(WEB, f))) fontProblems.push(`leftover Primer stylesheet ${f}`);
}
const appCss = fs.readFileSync(path.join(WEB, "src/app.css"), "utf8");
const stack = /--s2-font-family:\s*([^;]+);/.exec(appCss);
if (!stack) fontProblems.push("no --s2-font-family stack in src/app.css");
else {
  const s = stack[1].replace(/\s+/g, " ");
  const iClean = s.indexOf('"Adobe Clean"');
  const iSource = s.indexOf('"Source Sans 3"');
  const iInter = s.indexOf('"Inter"');
  if (!(iClean >= 0 && iSource > iClean && iInter > iSource)) fontProblems.push(`font stack order must be Adobe Clean, Source Sans 3, Inter (got: ${s})`);
}
check("fonts: Adobe Clean first, then bundled Source Sans 3, then Inter, with OFL files", fontProblems);

if (failed) {
  console.log(`\nSpectrum 2 check failed: ${failed} problem(s).`);
  process.exit(1);
}
console.log(`\nSpectrum 2 check passed: ${declared.size} generated tokens, ${files.length} source files scanned.`);
