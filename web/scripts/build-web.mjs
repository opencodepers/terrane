// Build web/dist for Terrane Web.
// Usage:
//   cargo build --release -p terrane-web --target wasm32-unknown-unknown
//   node web/scripts/build-web.mjs
// Finds the wasm in the shared Cargo target dir (TERRANE_WASM overrides the path).

import fs from "node:fs";
import path from "node:path";
import crypto from "node:crypto";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const WEB = path.resolve(here, "..");
const ROOT = path.resolve(WEB, "..");
const DIST = path.join(WEB, "dist");

function readJson(file) { return JSON.parse(fs.readFileSync(file, "utf8")); }
function findWasm() {
  const candidates = [
    process.env.TERRANE_WASM,
    process.env.CARGO_TARGET_DIR && path.join(process.env.CARGO_TARGET_DIR, "wasm32-unknown-unknown/release/terrane_web.wasm"),
    path.join(ROOT, "target/wasm32-unknown-unknown/release/terrane_web.wasm"),
  ].filter(Boolean);
  for (const c of candidates) if (fs.existsSync(c)) return c;
  throw new Error("terrane_web.wasm not found. Build it first:\n  cargo build --release -p terrane-web --target wasm32-unknown-unknown");
}
function gitShort() {
  try {
    const sha = process.env.GITHUB_SHA || execFileSync("git", ["rev-parse", "HEAD"], { cwd: ROOT, encoding: "utf8" }).trim();
    return sha.slice(0, 7);
  } catch (err) { return "local"; }
}
function workspaceVersion() {
  const toml = fs.readFileSync(path.join(ROOT, "Cargo.toml"), "utf8");
  const m = /\[workspace\.package\][\s\S]*?version\s*=\s*"([^"]+)"/.exec(toml);
  return m ? m[1] : "0.0.0";
}

const pkg = readJson(path.join(WEB, "package.json"));
const wasmPath = findWasm();
const wasm = fs.readFileSync(wasmPath);

fs.rmSync(DIST, { recursive: true, force: true });
fs.mkdirSync(DIST, { recursive: true });

fs.cpSync(path.join(WEB, "index.html"), path.join(DIST, "index.html"));
fs.cpSync(path.join(WEB, "gallery.html"), path.join(DIST, "gallery.html"));
fs.cpSync(path.join(WEB, "workbench.html"), path.join(DIST, "workbench.html"));
fs.cpSync(path.join(WEB, "src"), path.join(DIST, "src"), { recursive: true });
fs.cpSync(path.join(WEB, "vendor"), path.join(DIST, "vendor"), { recursive: true });
fs.cpSync(path.join(WEB, "assets"), path.join(DIST, "assets"), { recursive: true });
fs.copyFileSync(wasmPath, path.join(DIST, "terrane_web.wasm"));

const build = {
  name: pkg.name,
  version: pkg.version,
  coreVersion: workspaceVersion(),
  commit: gitShort(),
  builtAt: new Date().toISOString(),
  wasmBytes: wasm.byteLength,
  wasmSha256: crypto.createHash("sha256").update(wasm).digest("hex"),
  solver: "terrane-core generators, erosion, brush, maps and exporters, Rust to wasm32-unknown-unknown",
};
fs.writeFileSync(path.join(DIST, "build.json"), JSON.stringify(build, null, 2) + "\n");

console.log(`Built web/dist: wasm ${(wasm.byteLength / 1024).toFixed(1)} KB, version ${build.version} (${build.commit}), core ${build.coreVersion}`);
