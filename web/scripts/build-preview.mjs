#!/usr/bin/env node
// Builds the separate preview folder from an existing web/dist build.
//
// Output: web/dist-preview/preview/
//   index.html        small preview page: banner, build metadata, stable link
//   app/...           the browser app built by web/scripts/build-web.mjs
//   build-info.json   measured metadata (ref, sha, file count, bytes, hashes)
//
// This never writes to web/dist and never deploys to GitHub Pages. GitHub
// Pages serves one deployment per repository and the stable channel owns it
// (see .github/workflows/pages.yml and docs/DEPLOYMENT.md), so the preview
// channel is a separate workflow artifact containing this folder.

import fs from "node:fs";
import path from "node:path";
import crypto from "node:crypto";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const webRoot = path.resolve(here, "..");
const dist = path.join(webRoot, "dist");
const outRoot = path.join(webRoot, "dist-preview");
const previewDir = path.join(outRoot, "preview");
const appDir = path.join(previewDir, "app");

function git(args, fallback) {
  try { return execFileSync("git", args, { cwd: webRoot, encoding: "utf8" }).trim(); } catch (e) { return fallback; }
}
function hashTree(dir) {
  const files = [];
  const walk = (d, rel = "") => {
    for (const entry of fs.readdirSync(d, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))) {
      const abs = path.join(d, entry.name);
      const r = rel ? `${rel}/${entry.name}` : entry.name;
      if (entry.isDirectory()) walk(abs, r);
      else files.push({ path: r, bytes: fs.statSync(abs).size, sha256: crypto.createHash("sha256").update(fs.readFileSync(abs)).digest("hex") });
    }
  };
  walk(dir);
  return files;
}
function esc(s) {
  return String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
}

if (!fs.existsSync(path.join(dist, "index.html")) || !fs.existsSync(path.join(dist, "terrane_web.wasm"))) {
  console.error("build-preview: web/dist is missing; run node web/scripts/build-web.mjs first");
  process.exit(1);
}
const distBefore = hashTree(dist);
const meta = {
  channel: "preview",
  stableUrl: "https://opencodepers.github.io/terrane/",
  ref: process.env.PREVIEW_REF || "local working tree",
  sha: process.env.PREVIEW_SHA || git(["rev-parse", "HEAD"], "unknown"),
  event: process.env.PREVIEW_EVENT || "local",
  pr: process.env.PREVIEW_PR || "",
  runUrl: process.env.PREVIEW_RUN_URL || "",
  builtAt: process.env.PREVIEW_BUILD_TIME || new Date().toISOString(),
  appVersion: {},
};
try { meta.appVersion = JSON.parse(fs.readFileSync(path.join(dist, "build.json"), "utf8")); } catch (e) { meta.appVersion = {}; }

fs.rmSync(previewDir, { recursive: true, force: true });
fs.mkdirSync(previewDir, { recursive: true });
fs.cpSync(dist, appDir, { recursive: true });
const appFiles = hashTree(appDir);
const appBytes = appFiles.reduce((n, f) => n + f.bytes, 0);

const rows = [
  ["Channel", "PREVIEW (not the stable release)"],
  ["Source ref", meta.ref],
  ["Commit", meta.sha],
  ["Trigger", meta.event + (meta.pr ? ` (PR #${meta.pr})` : "")],
  ["Built at", meta.builtAt],
  ["App version", meta.appVersion.version || meta.appVersion.release || meta.appVersion.coreVersion || "unknown"],
  ["App files", `${appFiles.length} files, ${appBytes.toLocaleString("en-US")} bytes`],
];
const html = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Terrane preview build — not stable</title>
<style>
  :root { color-scheme: dark; }
  body { margin: 0; font-family: system-ui, -apple-system, "Segoe UI", sans-serif; background: #14161a; color: #eef1f5; line-height: 1.5; }
  main { max-width: 760px; margin: 0 auto; padding: 32px 20px 48px; }
  .banner { background: #6b3a00; border: 1px solid #ffb648; color: #fff4de; border-radius: 10px; padding: 14px 16px; font-weight: 700; letter-spacing: 0.02em; }
  h1 { font-size: 1.55rem; margin: 24px 0 6px; }
  p { margin: 10px 0; color: #c8ced8; }
  a.button { display: inline-block; margin: 14px 12px 6px 0; padding: 10px 16px; border-radius: 8px; background: #4b8bff; color: #08111f; font-weight: 700; text-decoration: none; }
  a.button.secondary { background: #2a303a; color: #eef1f5; }
  table { width: 100%; border-collapse: collapse; margin-top: 18px; font-size: 0.92rem; }
  th, td { text-align: left; padding: 7px 8px; border-bottom: 1px solid #2d333d; vertical-align: top; }
  th { width: 34%; color: #9aa4b2; font-weight: 600; }
  code { background: #20252d; padding: 1px 5px; border-radius: 4px; overflow-wrap: anywhere; }
  footer { margin-top: 26px; color: #8f98a6; font-size: 0.85rem; }
</style>
</head>
<body>
<main>
  <div class="banner" role="status">PREVIEW BUILD — this is not the stable Terrane Web release.</div>
  <h1>Terrane Web preview channel</h1>
  <p>This folder is a separate preview build for an approved change. It is not deployed over the stable GitHub Pages site and does not change the stable build. The stable app stays at <a href="${esc(meta.stableUrl)}">${esc(meta.stableUrl)}</a>.</p>
  <a class="button" href="./app/index.html">Open the preview app</a>
  <a class="button secondary" href="${esc(meta.stableUrl)}">Open the stable app</a>
  <table>
    <tbody>
      ${rows.map(([k, v]) => `<tr><th>${esc(k)}</th><td>${k === "Commit" ? `<code>${esc(v)}</code>` : esc(v)}</td></tr>`).join("\n      ")}
    </tbody>
  </table>
  <p>How this folder was made: the preview workflow builds the WebAssembly core and browser app from the chosen ref, then runs <code>node web/scripts/build-preview.mjs</code> to copy <code>web/dist</code> into <code>preview/app</code> and write this page. Download the workflow artifact <code>terrane-preview-&lt;run id&gt;</code> and open this <code>preview/index.html</code>, or serve the folder with any static file server.</p>
  <footer>Why a folder and not a second Pages site: GitHub Pages serves one deployment per repository and this repository's stable channel owns it. Publishing a preview there would replace the stable build, so the preview channel is a separate artifact with this page.</footer>
</main>
</body>
</html>
`;
fs.writeFileSync(path.join(previewDir, "index.html"), html);
const info = {
  ...meta,
  folder: "preview",
  entryPage: "preview/index.html",
  appEntry: "preview/app/index.html",
  stableBuildUntouched: true,
  distFiles: distBefore.length,
  distBytes: distBefore.reduce((n, f) => n + f.bytes, 0),
  appFiles: appFiles.length,
  appBytes,
  distSha256: distBefore.find((f) => f.path === "terrane_web.wasm")?.sha256 || "",
  appWasmSha256: appFiles.find((f) => f.path === "terrane_web.wasm")?.sha256 || "",
  previewPageBytes: fs.statSync(path.join(previewDir, "index.html")).size,
};
fs.writeFileSync(path.join(previewDir, "build-info.json"), JSON.stringify(info, null, 2) + "\n");
const distAfter = hashTree(dist);
const unchanged = JSON.stringify(distBefore) === JSON.stringify(distAfter);
if (!unchanged) {
  console.error("build-preview: stable web/dist changed during preview build");
  process.exit(1);
}
console.log(`Built preview folder: ${path.relative(webRoot, previewDir)} (${fs.statSync(path.join(previewDir, "index.html")).size} byte page, ${appFiles.length} app files, ${appBytes} bytes, wasm sha256 ${info.appWasmSha256.slice(0, 12)}…); stable web/dist untouched (${distBefore.length} files, ${info.distBytes} bytes)`);
