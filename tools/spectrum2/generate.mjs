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
// ---------------------------------------------------------------------------
// Tier 2 (semantic) and Tier 3 (component) tokens.
//
// Every value below is a reference to an official Spectrum 2 token name; the
// generator resolves it through variables.json, so no value is typed by hand.
// Colours exist in light and dark; sizes exist in comfortable and compact
// (density). Tier 3 names the component-scoped decisions and maps onto Tier 2
// (or, a few, Tier 1) so no component reaches past Tier 2.
// ---------------------------------------------------------------------------
function anyColour(tokenName, theme) {
  const e = tokens[tokenName];
  if (!e) throw new Error(`unknown token ${tokenName}`);
  if (e.sets && (e.sets.light || e.sets.dark)) return colourValue(tokenName, theme);
  if (e.ref) return anyColour(e.ref.replace(/[{}]/g, ""), theme);
  if (typeof e.value === "string") return e.value;
  throw new Error(`token ${tokenName} is not a colour`);
}
function anySize(tokenName, scale) {
  const e = tokens[tokenName];
  if (!e) throw new Error(`unknown token ${tokenName}`);
  if (e.sets && (e.sets.desktop || e.sets.mobile)) {
    const s = e.sets[scale];
    if (s && s.value !== undefined) return s.value;
  }
  if (e.ref) return anySize(e.ref.replace(/[{}]/g, ""), scale);
  if (e.value !== undefined) return e.value;
  throw new Error(`token ${tokenName} has no ${scale} value`);
}

// [lightToken, darkToken] or one token for both themes.
const TIER2_COLOURS = {
  "surface-base": "background-base-color",
  "surface-layer-1": "background-layer-1-color",
  "surface-layer-2": "background-layer-2-color",
  "surface-elevated": "background-elevated-color",
  "surface-inset": "gray-100",
  "surface-field": ["gray-25", "gray-75"],
  "surface-hover": "gray-100",
  "surface-down": "gray-200",
  "surface-selected": "gray-100",
  "surface-disabled": "disabled-background-color",
  "surface-inverse": "neutral-background-color-default",
  "surface-accent": "accent-background-color-default",
  "surface-accent-hover": "accent-background-color-hover",
  "surface-accent-down": "accent-background-color-down",
  "surface-accent-subtle": "accent-subtle-background-color-default",
  "surface-negative": "negative-background-color-default",
  "surface-negative-hover": "negative-background-color-hover",
  "surface-negative-subtle": "negative-subtle-background-color-default",
  "surface-positive": "positive-background-color-default",
  "surface-positive-subtle": "positive-subtle-background-color-default",
  "surface-notice": "notice-background-color-default",
  "surface-notice-subtle": "notice-subtle-background-color-default",
  "surface-info": "informative-background-color-default",
  "surface-info-subtle": "informative-subtle-background-color-default",
  "surface-neutral-subtle": "neutral-subtle-background-color-default",
  "ink-default": "neutral-content-color-default",
  "ink-hover": "neutral-content-color-hover",
  "ink-down": "neutral-content-color-down",
  "ink-subdued": "neutral-subdued-content-color-default",
  "ink-disabled": "disabled-content-color",
  "ink-accent": "accent-content-color-default",
  "ink-accent-hover": "accent-content-color-hover",
  "ink-negative": "negative-content-color-default",
  "ink-positive": "positive-background-color-default",
  "ink-notice": "notice-background-color-default",
  "ink-info": "informative-background-color-default",
  "ink-on-accent": "static-white-text-color",
  "ink-on-emphasis": "gray-25",
  "border-subtle": "gray-200",
  "border-default": "gray-300",
  "border-strong": "gray-500",
  "border-hover": "gray-600",
  "border-disabled": "disabled-border-color",
  "border-selected": "gray-400",
  "border-accent": "accent-background-color-default",
  "focus-ring": "focus-indicator-color",
  "overlay-backdrop": "transparent-black-600",
};

// [comfortableToken, compactToken] or one token for both densities.
const TIER2_SIZES = {
  "control-height": ["component-height-100", "component-height-75"],
  "control-height-small": ["component-height-75", "component-height-50"],
  "control-height-large": ["component-height-200", "component-height-100"],
  "control-edge": ["component-edge-to-text-100", "component-edge-to-text-75"],
  "pill-edge": ["component-pill-edge-to-text-100", "component-pill-edge-to-text-75"],
  "gap-xs": "spacing-25",
  "gap-s": "spacing-50",
  "gap-m": "spacing-75",
  "gap-l": "spacing-100",
  "gap-xl": ["spacing-200", "spacing-100"],
  "pad-panel": ["spacing-200", "spacing-100"],
  "pad-card": ["spacing-100", "spacing-75"],
  "row-height": ["component-height-100", "component-height-75"],
  "label-row": ["component-height-75", "component-height-50"],
  "icon-size": "size-300",
  "radius-small": "corner-radius-small-default",
  "radius-control": "corner-radius-medium-default",
  "radius-large": "corner-radius-large-default",
  "radius-pill": "spacing-700",
  "border-hairline": "border-width-100",
  "border-thick": "border-width-200",
  "focus-width": "focus-indicator-thickness",
  "focus-gap": "focus-indicator-gap",
  "slider-track": "slider-track-height-medium",
  "slider-handle": "slider-handle-size-medium",
  "switch-width": "switch-control-width-medium",
  "switch-height": "switch-control-height-medium",
  "switch-handle": "switch-handle-size-medium",
  "check-size": "checkbox-control-size-medium",
  "tab-indicator": "tab-selection-indicator-thickness",
  "list-item-height": ["list-item-height-medium", "list-item-height-small"],
  "font-ui": "body-size-s",
  "font-small": "detail-size-s",
  "font-label": "detail-size-m",
  "font-title": "heading-size-xs",
  // Node card width: one fixed width at both densities (Tier 1 size-1400).
  "node-width": "size-1400",
};
const TIER2_PLAIN = {
  "line-ui": "body-line-height",
  "line-tight": "heading-line-height",
};

// Tier 3 component names map onto a Tier 2 name (density and theme flow
// through) or a Tier 1 raw token for the few fixed values S2 defines once.
const TIER3 = {
  "button-height": "t2:control-height",
  "button-height-small": "t2:control-height-small",
  "button-height-large": "t2:control-height-large",
  "button-pad-x": "t2:pill-edge",
  "button-gap": "t2:gap-s",
  "button-radius": "t2:radius-pill",
  "button-font": "t2:font-ui",
  "button-border": "t2:border-thick",
  "iconbutton-size": "t2:control-height",
  "iconbutton-size-small": "t2:control-height-small",
  "iconbutton-radius": "t2:radius-control",
  "field-height": "t2:control-height",
  "field-pad-x": "t2:control-edge",
  "field-radius": "t2:radius-control",
  "field-font": "t2:font-ui",
  "field-border": "t2:border-thick",
  "slider-track": "t2:slider-track",
  "slider-handle": "t2:slider-handle",
  "slider-row": "t2:control-height",
  "switch-width": "t2:switch-width",
  "switch-height": "t2:switch-height",
  "switch-handle": "t2:switch-handle",
  "checkbox-size": "t2:check-size",
  "tab-height": "t2:control-height",
  "tab-pad-x": "t2:control-edge",
  "tab-font": "t2:font-ui",
  "tab-indicator": "t2:tab-indicator",
  "segmented-height": "t2:control-height",
  "segmented-pad": "t2:gap-xs",
  "tooltip-pad-x": "t2:gap-l",
  "tooltip-pad-y": "t2:gap-m",
  "tooltip-radius": "t2:radius-small",
  "tooltip-font": "t2:font-small",
  "badge-height": "t2:control-height-small",
  "badge-pad-x": "t2:gap-m",
  "badge-radius": "t2:radius-pill",
  "badge-font": "t2:font-small",
  "card-pad": "t2:pad-card",
  "card-gap": "t2:pad-card",
  "card-radius": "t2:radius-control",
  "card-title-font": "t2:font-label",
  "card-detail-font": "t2:font-small",
  "card-thumb": "t2:control-height-large",
  "panel-pad-x": "t2:pad-panel",
  "panel-pad-y": "t2:gap-l",
  "panel-header-height": "t2:control-height",
  "panel-header-font": "t2:font-label",
  "toolbar-height": "t2:control-height-large",
  "toolbar-pad-x": "t2:gap-l",
  "toolbar-gap": "t2:gap-m",
  "statusbar-height": "t2:control-height",
  "statusbar-pad-x": "t2:pad-panel",
  "statusbar-font": "t2:font-small",
  "node-width": "t2:node-width",
  "node-title-row": "t2:label-row",
  "node-sub-row": "t2:label-row",
  "node-pad-x": "t2:gap-l",
  "node-radius": "t2:radius-control",
  "node-title-font": "t2:font-label",
  "node-sub-font": "t2:font-small",
  "table-row-height": "t2:row-height",
  "table-cell-pad-x": "t2:gap-l",
  "table-font": "t2:font-small",
  "dialog-radius": "t2:radius-large",
  "dialog-pad": "t2:pad-panel",
  "dialog-title-font": "t2:font-title",
  "toast-pad-x": "t2:gap-xl",
  "toast-pad-y": "t2:gap-m",
  "toast-radius": "t2:radius-pill",
  "toast-font": "t2:font-small",
  "section-pad-x": "t2:pad-panel",
  "section-pad-y": "t2:pad-card",
  "section-header-font": "t2:font-small",
  "splitpane-divider": "t2:gap-l",
  "list-row-gap": "t2:gap-s",
  "list-pad": "t2:gap-m",
  "disclosure-height": "t2:control-height",
  "combobox-height": "t2:control-height",
  "combobox-pad-x": "t2:control-edge",
};

function t2Number(name, density) {
  if (TIER2_SIZES[name] !== undefined) {
    const spec = TIER2_SIZES[name];
    const tok = Array.isArray(spec) ? spec[density === "compact" ? 1 : 0] : spec;
    const f = parseF32(anySize(tok, "desktop"));
    if (f === null) throw new Error(`Tier 2 size ${name} (${tok}) is not numeric`);
    return f;
  }
  if (TIER2_PLAIN[name] !== undefined) {
    const f = parseF32(String(resolveRef(TIER2_PLAIN[name])));
    if (f === null) throw new Error(`Tier 2 plain ${name} is not numeric`);
    return f;
  }
  throw new Error(`unknown Tier 2 name ${name}`);
}
function t3Number(name, density) {
  const ref = TIER3[name];
  if (!ref) throw new Error(`unknown Tier 3 name ${name}`);
  const [kind, target] = ref.split(":");
  if (kind === "t2") return t2Number(target, density);
  const f = parseF32(String(resolveRef(target)));
  if (f === null) throw new Error(`Tier 1 token ${target} is not numeric`);
  return f;
}
function t3CssRef(name) {
  const [kind, target] = TIER3[name].split(":");
  return kind === "t2" ? `var(--t2-${target})` : `var(--s2-${target})`;
}
const num = (f) => (Number.isInteger(f) ? `${f}.0` : String(f));

css.push("/* Tier 2: semantic tokens (surface, ink, border, focus, status, density). */");
css.push(cssBlock(':root, [data-color-mode="light"]', Object.entries(TIER2_COLOURS).map(([role, spec]) => [`--t2-${role}`, anyColour(Array.isArray(spec) ? spec[0] : spec, "light")])));
css.push(cssBlock('[data-color-mode="dark"]', Object.entries(TIER2_COLOURS).map(([role, spec]) => [`--t2-${role}`, anyColour(Array.isArray(spec) ? spec[1] : spec, "dark")])));
css.push("@media (prefers-color-scheme: dark) {\n" + cssBlock('[data-color-mode="auto"]', Object.entries(TIER2_COLOURS).map(([role, spec]) => [`--t2-${role}`, anyColour(Array.isArray(spec) ? spec[1] : spec, "dark")]), "    ") + "}\n");
css.push("@media (prefers-color-scheme: light) {\n" + cssBlock('[data-color-mode="auto"]', Object.entries(TIER2_COLOURS).map(([role, spec]) => [`--t2-${role}`, anyColour(Array.isArray(spec) ? spec[0] : spec, "light")]), "    ") + "}\n");
const t2ScaleCss = (density) => [...Object.keys(TIER2_SIZES).map((n) => [`--t2-${n}`, `var(--s2-${Array.isArray(TIER2_SIZES[n]) ? TIER2_SIZES[n][density === "compact" ? 1 : 0] : TIER2_SIZES[n]})`]), ...Object.entries(TIER2_PLAIN).map(([n, tok]) => [`--t2-${n}`, `var(--s2-${tok})`])];
css.push("/* Tier 2 density: comfortable (default) and compact. */");
css.push(cssBlock(":root", t2ScaleCss("comfortable")));
css.push(cssBlock(':root[data-density="compact"], [data-density="compact"]', t2ScaleCss("compact")));
css.push("/* Tier 3: component-scoped tokens. */");
css.push(cssBlock(":root", Object.keys(TIER3).map((n) => [`--t3-${n}`, t3CssRef(n)])));
css.push(`@media (prefers-reduced-motion: reduce) {\n  :root { --s2-duration-130: 0ms; --s2-duration-150: 0ms; --s2-duration-200: 0ms; --s2-duration-300: 0ms; }\n}\n`);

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
// Tier 2 and Tier 3 Rust constants (same token package, resolved values).
const t2Role = (role) => "T2_" + role.toUpperCase().replace(/[^A-Z0-9]+/g, "_");
const t3Role = (name) => "T3_" + name.toUpperCase().replace(/[^A-Z0-9]+/g, "_");
rs.push("// Tier 2 semantic tokens: colours (light and dark) and density sizes.");
rs.push(`/// Number of Tier 2 semantic colour roles.`);
rs.push(`pub const TIER2_COLOUR_COUNT: usize = ${Object.keys(TIER2_COLOURS).length};`);
rs.push(`/// Number of Tier 2 density sizes.`);
rs.push(`pub const TIER2_SIZE_COUNT: usize = ${Object.keys(TIER2_SIZES).length};`);
rs.push(`/// Number of Tier 3 component tokens.`);
rs.push(`pub const TIER3_COUNT: usize = ${Object.keys(TIER3).length};`);
for (const [role, spec] of Object.entries(TIER2_COLOURS)) {
  for (const theme of ["light", "dark"]) {
    const v = anyColour(Array.isArray(spec) ? spec[theme === "light" ? 0 : 1] : spec, theme);
    const px = parseColour(v);
    if (!px) {
      rs.push(rsLine(`${t2Role(role)}_${theme.toUpperCase()}`, "&str", `"${String(v).replace(/"/g, '\\"')}"`, String(v)));
      continue;
    }
    rs.push(rsLine(`${t2Role(role)}_${theme.toUpperCase()}`, "[u8; 4]", `[${px.join(", ")}]`, String(v)));
  }
}
rs.push("");
rs.push("// Tier 2 sizes: comfortable value and compact value.");
for (const name of Object.keys(TIER2_SIZES)) {
  rs.push(rsLine(t2Role(name), "f32", num(t2Number(name, "comfortable")), `${name} (comfortable)`));
  rs.push(rsLine(`${t2Role(name)}_COMPACT`, "f32", num(t2Number(name, "compact")), `${name} (compact)`));
}
for (const name of Object.keys(TIER2_PLAIN)) {
  rs.push(rsLine(t2Role(name), "f32", num(t2Number(name, "comfortable")), name));
}
rs.push("");
rs.push("// Tier 3 component tokens: comfortable value and compact value.");
for (const name of Object.keys(TIER3)) {
  rs.push(rsLine(t3Role(name), "f32", num(t3Number(name, "comfortable")), `${name} (comfortable)`));
  rs.push(rsLine(`${t3Role(name)}_COMPACT`, "f32", num(t3Number(name, "compact")), `${name} (compact)`));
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
