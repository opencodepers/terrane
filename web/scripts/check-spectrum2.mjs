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
const files = ["index.html", "gallery.html", "workbench.html", "src/s2.css", "src/app.css", "src/gallery.css", "src/workbench.css", "src/paths.css", "src/app.js", "src/workbench.js", "src/paths.js", "src/objects.js", "src/icons.js", "src/persist.js", "src/wasm.js", "src/engine-client.js", "src/engine-worker.js", "src/library.js"]
