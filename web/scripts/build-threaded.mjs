// Build the optional threaded WASM erosion preview into web/dist-threaded.
//
// The stable channel (web/dist, GitHub Pages) stays single-threaded. This
// preview keeps a single-threaded terrane_web.wasm for fallback and adds a
// nightly atomics/build-std module under threaded/ that needs COOP/COEP
// headers (SharedArrayBuffer). Serve it with:
//   node web/scripts/serve-web.mjs 4175 --coop-coep --root web/dist-threaded
//
// Requirements: rustup toolchain nightly with rust-src and wasm32 target, plus
// wasm-bindgen-cli 0.2.130 (set WASM_BINDGEN to its path if it is not on PATH).

import fs from "node:fs";
import path from "node:path";
import crypto from "node:crypto";
import { execFileSync, spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const WEB = path.resolve(here, "..");
const ROOT = path.resolve(WEB, "..");
const DIST = path.join(WEB, "dist");
const OUT = path.join(WEB, "dist-threaded");
const targetDir = process.env.CARGO_TARGET_DIR || path.join(ROOT, "target");
const wasmPath = path.join(targetDir, "wasm32-unknown-unknown/release/terrane_web.wasm");

function run(cmd, args, env = {}) {
  const res = spawnSync(cmd, args, { cwd: ROOT, stdio: "inherit", env: { ...process.env, ...env } });
  if (res.status !== 0) throw new Error(`${cmd} ${args.join(" ")} failed with status ${res.status}`);
}
function findWasmBindgen() {
  const candidates = [
    process.env.WASM_BINDGEN,
    "wasm-bindgen",
    path.join(WEB, "node_modules/.bin/wasm-bindgen"),
  ].filter(Boolean);
  for (const c of candidates) {
    const probe = spawnSync(c, ["--version"], { stdio: "ignore" });
    if (probe.status === 0) return c;
  }
  throw new Error("wasm-bindgen-cli 0.2.130 not found. Install it with: cargo install wasm-bindgen-cli --version 0.2.130");
}

// 1. Stable single-threaded build and app. This is also the fallback module.
run("cargo", ["build", "--release", "--locked", "-p", "terrane-web", "--target", "wasm32-unknown-unknown"], { RUSTFLAGS: "" });
run("node", [path.join(here, "build-web.mjs")], { CARGO_TARGET_DIR: targetDir });

// 2. Nightly threaded build (shared memory + atomics + rayon pool).
const rustflags = [
  "-C target-feature=+atomics,+bulk-memory,+mutable-globals",
  "-C link-arg=--shared-memory",
  "-C link-arg=--import-memory",
  "-C link-arg=--max-memory=1073741824",
  "-C link-arg=--export=__wasm_init_tls",
  "-C link-arg=--export=__tls_size",
  "-C link-arg=--export=__tls_align",
  "-C link-arg=--export=__tls_base",
].join(" ");
run("cargo", ["+nightly", "build", "--release", "--locked", "-p", "terrane-web", "--target", "wasm32-unknown-unknown", "--features", "threads", "-Z", "build-std=panic_abort,std"], { RUSTFLAGS: rustflags });
// 3. wasm-bindgen glue only for the rayon init export; raw tw_* exports stay.
fs.rmSync(OUT, { recursive: true, force: true });
fs.cpSync(DIST, OUT, { recursive: true });
const bindgen = findWasmBindgen();
run(bindgen, ["--target", "web", "--out-dir", path.join(OUT, "threaded"), "--out-name", "terrane_web", wasmPath]);
const threadedOut = path.join(OUT, "threaded/terrane_web_bg.wasm");
const threadedBytes = fs.readFileSync(threadedOut);

// The worker helper resolves the main module with import('../../..'), which
// works with bundlers but not a plain static server. Point it at the glue file.
const snippets = path.join(OUT, "threaded/snippets");
for (const ent of fs.readdirSync(snippets)) {
  const helper = path.join(snippets, ent, "src/workerHelpers.js");
  if (!fs.existsSync(helper)) continue;
  let text = fs.readFileSync(helper, "utf8");
  text = text.replace("import('../../..')", "import('../../../terrane_web.js')");
  text = text.replace('import("../../..")', 'import("../../../terrane_web.js")');
  fs.writeFileSync(helper, text);
}
for (const f of ["terrane_web.d.ts", "terrane_web_bg.wasm.d.ts", "terrane_web.js.d.ts"]) {
  fs.rmSync(path.join(OUT, "threaded", f), { force: true });
}

// 4. Mark the preview folder as carrying the threaded artifact. The worker
// loads it only when crossOriginIsolated and SharedArrayBuffer are present;
// otherwise it uses the stable single-threaded wasm in this same folder.
const buildPath = path.join(OUT, "build.json");
const build = JSON.parse(fs.readFileSync(buildPath, "utf8"));
build.threaded = {
  glue: "threaded/terrane_web.js",
  wasm: "threaded/terrane_web_bg.wasm",
  wasmBytes: threadedBytes.byteLength,
  wasmSha256: crypto.createHash("sha256").update(threadedBytes).digest("hex"),
  toolchain: execFileSync("rustc", ["+nightly", "--version"], { cwd: ROOT, encoding: "utf8" }).trim(),
  features: "+atomics,+bulk-memory,+mutable-globals, build-std=panic_abort,std",
  note: "Preview only: needs COOP/COEP headers for SharedArrayBuffer; falls back to the stable single-threaded module otherwise.",
};
fs.writeFileSync(buildPath, JSON.stringify(build, null, 2) + "\n");
console.log(`Built web/dist-threaded: stable wasm ${(build.wasmBytes / 1024).toFixed(1)} KB, threaded wasm ${(threadedBytes.byteLength / 1024).toFixed(1)} KB`);
