// Optional threaded preview check and erosion measurement.
// Requires web/dist-threaded from: node web/scripts/build-threaded.mjs
// Usage: node web/scripts/check-threads.mjs [--runs N]
//
// It starts the same preview folder twice: once with COOP/COEP headers
// (crossOriginIsolated, SharedArrayBuffer) and once without. The isolated
// server must select the threaded module; the plain server must fall back to
// the stable single-threaded module with no console errors. Both builds must
// produce identical erosion output.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { startServer } from "./serve-web.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const WEB = path.resolve(here, "..");
const ROOT = path.resolve(WEB, "..");
const DIST = path.join(WEB, "dist-threaded");
const args = process.argv.slice(2);
const runsIdx = args.indexOf("--runs");
const RUNS = runsIdx >= 0 ? Math.max(1, Number(args[runsIdx + 1]) || 3) : 3;
const dropsIdx = args.indexOf("--droplets");
const DROPLETS = dropsIdx >= 0 ? Math.max(1, Number(args[dropsIdx + 1]) || 20000) : 20000;
if (!fs.existsSync(path.join(DIST, "threaded", "terrane_web.js"))) {
  console.error("web/dist-threaded is missing. Run: node web/scripts/build-threaded.mjs");
  process.exit(1);
}

function fail(msg) { console.error("FAIL: " + msg); process.exitCode = 1; }
function median(xs) {
  const s = [...xs].sort((a, b) => a - b);
  return s[Math.floor(s.length / 2)];
}

const browser = await chromium.launch({
  args: ["--no-sandbox", "--disable-dev-shm-usage", "--enable-unsafe-swiftshader", "--ignore-gpu-blocklist"],
});

async function measure(base, query) {
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const page = await ctx.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  page.on("console", (m) => { if (m.type() === "error") errors.push(m.text()); });
  await page.goto(base + query, { waitUntil: "load" });
  await page.waitForFunction(() => window.__terrane && window.__terrane.status().ready, null, { timeout: 60000 });
  const result = await page.evaluate(async ({ RUNS, DROPLETS }) => {
    const { createEngine } = await import("/src/engine-client.js");
    const ex = await createEngine();
    const mode = { mode: ex.mode, threads: ex.threads, isolated: crossOriginIsolated, sab: typeof SharedArrayBuffer !== "undefined" };
    const sizes = {};
    for (const size of [512, 1024]) {
      const times = [];
      let last = null;
      for (let run = 0; run < RUNS; run++) {
        await ex.generate({ preset: "alpine", size, seed: 7, name: "thread-probe" });
        const t0 = performance.now();
        const stats = await ex.erode({
          hydraulic: { droplets: DROPLETS, capacity: 4, erosionRate: 0.3, depositionRate: 0.3, inertia: 0.05, gravity: 4, evaporation: 0.01, minSlope: 0.01, brushRadius: 3, maxSteps: 64, waveSize: 512, seed: 7 },
        });
        const ms = performance.now() - t0;
        const h = await ex.height();
        let sum = 0, hash = 2166136261;
        for (let i = 0; i < h.length; i++) {
          sum += h[i];
          const v = Math.round(h[i] * 1e6);
          hash = Math.imul(hash ^ (v & 0xffff), 16777619) >>> 0;
        }
        times.push(ms);
        last = { ms, sum, hash: hash.toString(16), maxErosion: stats.maxErosion, mean: stats.mean, cells: h.length };
      }
      const mem = await ex.memory();
      sizes[size] = { times: times.map((t) => Number(t.toFixed(1))), medianMs: Number(times.slice().sort((a, b) => a - b)[Math.floor(times.length / 2)].toFixed(1)), last, peakWasmBytes: mem.peakWasmBytes, wasmBytes: ex.wasmBytes };
    }
    ex.terminate();
    return { mode, sizes };
  }, { RUNS, DROPLETS });
  await page.waitForTimeout(100);
  await ctx.close();
  return { result, errors };
}

try {
  // 1. Same preview folder served without COOP/COEP: clean automatic fallback.
  const plain = await startServer(0, DIST, { coopCoep: false });
  const fallback = await measure(`http://127.0.0.1:${plain.port}/`, "");
  plain.server.close();
  if (fallback.result.mode.mode !== "single-thread" || fallback.result.mode.threads !== 1) fail(`plain server did not fall back to single thread: ${JSON.stringify(fallback.result.mode)}`);
  if (fallback.errors.length) fail(`fallback had console errors: ${fallback.errors.join(" | ")}`);
  console.log(`fallback (no COOP/COEP, no query override): mode=${fallback.result.mode.mode} threads=${fallback.result.mode.threads} isolated=${fallback.result.mode.isolated} sab=${fallback.result.mode.sab} errors=${fallback.errors.length}`);

  // 2. COOP/COEP server without ?threads query selects the threaded build.
  const isolated = await startServer(0, DIST, { coopCoep: true });
  const threaded = await measure(`http://127.0.0.1:${isolated.port}/`, "");
  // Also force single-thread on the isolated server for a same-server baseline.
  const single = await measure(`http://127.0.0.1:${isolated.port}/`, "?threads=single");
  isolated.server.close();
  if (threaded.result.mode.mode !== "threaded" || threaded.result.mode.threads <= 1) fail(`isolated server did not use threads: ${JSON.stringify(threaded.result.mode)}`);
  if (threaded.errors.length) fail(`threaded run had console errors: ${threaded.errors.join(" | ")}`);
  if (single.result.mode.mode !== "single-thread") fail(`forced single-thread failed`);
  console.log(`threaded (COOP/COEP): mode=${threaded.result.mode.mode} threads=${threaded.result.mode.threads} isolated=${threaded.result.mode.isolated} sab=${threaded.result.mode.sab} errors=${threaded.errors.length}`);
  console.log(`single-thread baseline (same server, ?threads=single): mode=${single.result.mode.mode} errors=${single.errors.length}`);

  for (const size of [512, 1024]) {
    const t = threaded.result.sizes[size];
    const s = single.result.sizes[size];
    const f = fallback.result.sizes[size];
    if (t.last.hash !== s.last.hash || t.last.hash !== f.last.hash || t.last.cells !== s.last.cells) fail(`${size}² outputs differ between threaded, single and fallback (${t.last.hash}, ${s.last.hash}, ${f.last.hash})`);
    if (Math.abs(t.last.sum - s.last.sum) > 1e-2) fail(`${size}² height sum differs: ${t.last.sum} vs ${s.last.sum}`);
    console.log(`${size}²: threaded median ${t.medianMs} ms (${t.times.join(", ")}), single median ${s.medianMs} ms (${s.times.join(", ")}), fallback median ${f.medianMs} ms; hash ${t.last.hash}, sum ${t.last.sum.toFixed(3)}, peak wasm threaded ${(t.peakWasmBytes / 1048576).toFixed(1)} MiB / single ${(s.peakWasmBytes / 1048576).toFixed(1)} MiB`);
  }
  const out = { browser: "Chromium (Playwright)", runs: RUNS, droplets: DROPLETS, fallback: fallback.result, threaded: threaded.result, single: single.result, errors: { fallback: fallback.errors, threaded: threaded.errors, single: single.errors } };
  fs.writeFileSync(path.join(WEB, "checks", "threads.json"), JSON.stringify(out, null, 2) + "\n");
  console.log("Wrote web/checks/threads.json");
} finally {
  await browser.close();
}
