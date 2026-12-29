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
const files = ["index.html", "gallery.html", "workbench.html", "src/s2.css", "src/app.css", "src/gallery.css", "src/workbench.css", "src/paths.css", "src/app.js", "src/workbench.js", "src/paths.js", "src/icons.js", "src/persist.js", "src/wasm.js", "src/engine-client.js", "src/engine-worker.js"]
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
const S2_CONTROL = /\bs2-(Button|ActionButton|Tab|Card|TextField|NumberField|SearchField|Slider|Switch|Checkbox|Picker-input|Combobox-input|SegmentedControl-item|Link|CloseButton)\b/;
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
for (const f of ["index.html", "gallery.html", "workbench.html", "src/app.js", "src/paths.js", "src/workbench.js"]) scanControls(f, fs.readFileSync(path.join(WEB, f), "utf8"));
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

// 6. Tier 2 / Tier 3 token layers exist in both the web and desktop generated files.
const tierCssPath = path.join(WEB, "src/spectrum-tokens.css");
const tierCss = fs.readFileSync(tierCssPath, "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
const tierRs = fs.readFileSync(path.join(ROOT, "crates/terrane-app/src/spectrum_tokens.rs"), "utf8");
const tierProblems = [];
const t2Roles = ["surface-base", "surface-layer-1", "surface-layer-2", "surface-accent", "surface-negative", "ink-default", "ink-subdued", "ink-disabled", "ink-accent", "ink-positive", "ink-negative", "border-default", "border-subtle", "focus-ring", "focus-gap", "focus-width", "font-ui", "control-height"];
for (const r of t2Roles) if (!tierCss.includes(`--t2-${r}:`)) tierProblems.push(`CSS missing Tier 2 role --t2-${r}`);
for (const r of ["button-height", "button-radius", "iconbutton-size", "node-title-row", "node-sub-row", "node-title-font", "tab-height", "slider-row", "table-row-height", "toast-radius", "dialog-radius", "splitpane-divider"]) {
  if (!tierCss.includes(`--t3-${r}:`)) tierProblems.push(`CSS missing Tier 3 token --t3-${r}`);
  if (!/T3_/.test(tierRs)) tierProblems.push("Rust token file has no T3 constants");
}
if (!tierCss.includes('[data-density="compact"]')) tierProblems.push("CSS has no compact density block");
if (!tierCss.includes("prefers-reduced-motion: reduce")) tierProblems.push("CSS has no reduced-motion block");
for (const c of ["TIER2_COLOUR_COUNT: usize = 47", "TIER2_SIZE_COUNT: usize = 36", "TIER3_COUNT: usize = 79"]) {
  if (!tierRs.includes(c)) tierProblems.push(`Rust token file missing ${c}`);
}
if (!/pub const T2_SURFACE_BASE/.test(tierRs)) tierProblems.push("Rust token file has no Tier 2 colour constants");
if (!/pub const T3_BUTTON_HEIGHT/.test(tierRs)) tierProblems.push("Rust token file has no Tier 3 constants");
check("Tier 2 semantic and Tier 3 component tokens generated for web and desktop (dark/light, comfortable/compact, reduced motion)", tierProblems);

// 7. Desktop: no hard-coded colour in the app UI sources; primitives draw only from tokens.
const rustProblems = [];
const rustColour = /(?:0x[0-9a-fA-F]{6}\b)|\brgba?\s*\(|Color32::from_rgba?\s*\(|Color::from_rgba?\s*\(/;
for (const rel of ["crates/terrane-app/src/main.rs", "crates/terrane-app/src/editor.rs", "crates/terrane-app/src/primitives.rs", "crates/terrane-app/src/theme.rs"]) {
  const src = fs.readFileSync(path.join(ROOT, rel), "utf8");
  src.split("\n").forEach((line, i) => {
    if (/^\s*(\/\/|\*)/.test(line)) return;
    if (rustColour.test(line)) rustProblems.push(`${rel}:${i + 1} hard-coded colour: ${line.trim().slice(0, 80)}`);
  });
}
const primRs = fs.readFileSync(path.join(ROOT, "crates/terrane-app/src/primitives.rs"), "utf8");
const t2Uses = (primRs.match(/\bT2_[A-Z0-9_]+/g) || []).length;
const t3Uses = (primRs.match(/\bT3_[A-Z0-9_]+/g) || []).length + (primRs.match(/\bMetrics\b/g) || []).length;
if (t2Uses < 20) rustProblems.push(`primitives.rs uses only ${t2Uses} Tier 2 colour tokens`);
if (t3Uses < 20) rustProblems.push(`primitives.rs uses only ${t3Uses} Tier 3/Metrics references`);
check(`desktop: no hard-coded colour in main/editor/primitives/theme; primitives use ${t2Uses} Tier 2 and ${t3Uses} Tier 3/Metrics references`, rustProblems);

// 8. Workbench coverage: every primitive name appears in both the web and desktop workbench.
const PRIMITIVES = {
  "button": ["s2-Button", "fn button"], "icon button": ["s2-ActionButton", "fn icon_button"], "tabs": ["s2-Tab", "fn tabs"],
  "segmented control": ["s2-SegmentedControl", "fn segmented"], "slider + number field": ["s2-Slider", "fn slider"],
  "number field": ["s2-NumberField", "fn number_field"], "text field": ["s2-TextField", "fn text_field"],
  "picker": ["s2-Picker", "fn picker"], "combobox": ["s2-Combobox", "fn combobox"], "switch": ["s2-Switch", "fn switch"],
  "checkbox": ["s2-Checkbox", "fn checkbox"], "tooltip": ["s2-Tooltip", "fn tooltip"], "section": ["s2-Section", "fn section"],
  "disclosure": ["s2-Disclosure", "fn disclosure"], "split pane": ["s2-SplitPane", "fn split_pane"], "table": ["s2-Table", "fn table_row"],
  "badge": ["s2-Badge", "fn badge"], "toast": ["s2-Toast", "fn toast"], "dialog": ["s2-Dialog", "fn dialog_frame"],
  "scrollable list": ["s2-List", "fn layer_card"], "status bar": ["s2-StatusBar", "fn status_item"], "toolbar": ["s2-Toolbar", "fn toolbar"],
  "panel header": ["s2-PanelHeader", "fn panel_header"], "node card": ["s2-NodeCard", "fn node_card"],
};
const wbProblems = [];
const wbJs = fs.readFileSync(path.join(WEB, "src/workbench.js"), "utf8");
const wbRs = fs.readFileSync(path.join(ROOT, "crates/terrane-app/src/primitives.rs"), "utf8");
for (const [name, [webNeed, rsNeed]] of Object.entries(PRIMITIVES)) {
  if (!wbJs.includes(webNeed)) wbProblems.push(`web workbench has no ${name} (${webNeed})`);
  if (!wbRs.includes(rsNeed)) wbProblems.push(`desktop workbench/primitives has no ${name} (${rsNeed})`);
}
for (const state of ["is-hover", "is-focus", "disabled", "aria-selected=\"true\"", "is-invalid", "EmptyState", "Generating"]) {
  if (!wbJs.includes(state)) wbProblems.push(`web workbench has no ${state} state`);
}
for (const density of ['data-color-mode="dark"', 'data-color-mode="light"', 'data-density="comfortable"', 'data-density="compact"']) {
  if (!wbJs.includes(density.slice(density.indexOf("=") + 1))) wbProblems.push(`web workbench missing ${density}`);
}
check(`workbench covers ${Object.keys(PRIMITIVES).length} primitives in web and desktop, all states, both modes and densities`, wbProblems);

// 9. Desktop snapshot goldens for the workbench and main window.
const goldenDir = path.join(ROOT, "crates/terrane-app/tests/golden");
const goldens = ["workbench-dark-comfortable.png", "workbench-light-comfortable.png", "workbench-dark-compact.png", "workbench-light-compact.png", "app-dark-1440.png", "app-light-1440.png", "panel-materials-dark.png", "panel-map-dark.png", "panel-objects-dark.png", "panel-mask-dark.png", "panel-export-dialog-dark.png"];
const goldenProblems = [];
for (const g of goldens) {
  const f = path.join(goldenDir, g);
  if (!fs.existsSync(f)) goldenProblems.push(`missing golden ${g}`);
  else if (fs.statSync(f).size < 4096) goldenProblems.push(`golden ${g} is suspiciously small`);
}
if (!fs.existsSync(path.join(ROOT, "crates/terrane-app/tests/workbench_snapshot.rs"))) goldenProblems.push("missing workbench_snapshot.rs");
check(`${goldens.length} desktop snapshot goldens present (workbench 4 variants, app dark/light, 5 panel/dialog cases)`, goldenProblems);

if (failed) {
  console.log(`\nSpectrum 2 check failed: ${failed} problem(s).`);
  process.exit(1);
}
console.log(`\nSpectrum 2 check passed: ${declared.size} generated tokens, ${files.length} source files scanned.`);
