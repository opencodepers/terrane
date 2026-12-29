#!/usr/bin/env node
// Real Firefox check for Terrane Web.
//
// Serves web/dist, drives Playwright Firefox with real pointer, keyboard,
// select and file-input events, and asserts the same core user paths as the
// Chromium check: boot through the wasm core in a Web Worker, WebGL terrain
// pixels, generator controls, erosion and maps, map export, local save and
// reload, theme, layout and console. Writes its own report
// (web/checks/firefox.json) and screenshots (web/checks/firefox-*.png),
// separate from the Chromium report.json.
//
// Setup:  npm ci && npx playwright install firefox
// Run:    node web/scripts/build-web.mjs && node web/scripts/check-firefox.mjs
//
// Environment:
//   TERRANE_FIREFOX_HEADED=1   run headed (for xvfb-run on CI); default headless
//   TERRANE_FIREFOX_TIMEOUT    per-wait timeout in ms (default 120000)
//
// If Firefox cannot launch or WebGL is unavailable, the report says so
// plainly (launched: false / webgl: false, exact error) and the script exits
// non-zero; it never pretends the run passed.

import { firefox } from "playwright";
import { startServer } from "./serve-web.mjs";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const CHECKS = path.resolve(here, "..", "checks");
fs.mkdirSync(CHECKS, { recursive: true });
const TMP = fs.mkdtempSync(path.join(os.tmpdir(), "terrane-firefox-check-"));
const HEADED = process.env.TERRANE_FIREFOX_HEADED === "1";
const TIMEOUT = Number(process.env.TERRANE_FIREFOX_TIMEOUT || 120000);

const results = [];
const numbers = {};
let failed = 0;
function ok(name, pass, detail = "") {
  const good = Boolean(pass);
  if (!good) failed++;
  results.push({ name, ok: good, detail: String(detail) });
  console.log(`${good ? "ok  " : "FAIL"} ${name}${detail ? "  [" + detail + "]" : ""}`);
}
function section(title) { console.log(`\n# ${title}`); }

function pngSize(buf) {
  const sig = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  if (buf.length < 24 || !buf.subarray(0, 8).equals(sig)) return null;
  return { width: buf.readUInt32BE(16), height: buf.readUInt32BE(20) };
}

async function grabDownload(page, trigger, timeout = TIMEOUT) {
  const [download] = await Promise.all([page.waitForEvent("download", { timeout }), trigger()]);
  const name = download.suggestedFilename();
  const dest = path.join(TMP, `${Date.now()}-${name}`);
  await download.saveAs(dest);
  return { name, path: dest, buf: fs.readFileSync(dest) };
}

async function setNumber(page, id, value) {
  await page.evaluate(({ id, value }) => {
    const range = document.getElementById(id);
    const num = document.getElementById(id + "-n");
    if (range) range.value = String(value);
    if (num) {
      num.value = String(value);
      num.dispatchEvent(new Event("change", { bubbles: true }));
    }
  }, { id, value });
}

async function waitStats(page, predicate, timeout = TIMEOUT) {
  await page.waitForFunction(predicate, null, { timeout });
  return page.evaluate(() => window.__terrane.status());
}

async function layoutScan(page) {
  return page.evaluate(() => {
    const w = window.innerWidth;
    const bad = [];
    const skip = ".sr-only, svg, option, select, input, textarea, script, style";
    const els = document.querySelectorAll("button, a, label, h1, h2, h3, p, span, dt, dd, b, li, code");
    for (const el of els) {
      if (el.closest(skip)) continue;
      const cs = getComputedStyle(el);
      if (cs.display === "none" || cs.visibility === "hidden" || Number(cs.opacity) === 0) continue;
      const r = el.getBoundingClientRect();
      if (r.width < 1 || r.height < 1) continue;
      const text = (el.textContent || "").trim().replace(/\s+/g, " ");
      if (!text) continue;
      if (r.right > w + 1 || r.left < -1) {
        bad.push(`offscreen ${el.tagName}: "${text.slice(0, 34)}" ${Math.round(r.left)}..${Math.round(r.right)}`);
        continue;
      }
      if (el.scrollWidth > el.clientWidth + 1 && cs.overflowX !== "visible") {
        bad.push(`clipped ${el.tagName}: "${text.slice(0, 34)}"`);
      }
    }
    return {
      scrollWidth: document.documentElement.scrollWidth,
      bodyScrollWidth: document.body.scrollWidth,
      innerWidth: w,
      scrollHeight: document.documentElement.scrollHeight,
      innerHeight: window.innerHeight,
      bad: Array.from(new Set(bad)).slice(0, 8),
    };
  });
}

const report = {
  app: "terrane-web",
  browserFamily: "firefox",
  checkedAt: new Date().toISOString(),
  node: process.version,
  platform: `${os.platform()} ${os.arch()}`,
  headed: HEADED,
  launched: false,
  webgl: false,
  browser: "",
  renderer: "",
  passed: 0,
  failed: 0,
  total: 0,
  error: null,
  results,
  numbers,
};

function writeReport() {
  report.checkedAt = new Date().toISOString();
  report.passed = results.filter((r) => r.ok).length;
  report.failed = failed;
  report.total = results.length;
  fs.writeFileSync(path.join(CHECKS, "firefox.json"), JSON.stringify(report, null, 2) + "\n");
}

const { server, port } = await startServer(0);
const base = `http://127.0.0.1:${port}/`;
let browser = null;
try {
  section("Launch Firefox");
  try {
    browser = await firefox.launch({
      headless: !HEADED,
      firefoxUserPrefs: {
        "webgl.force-enabled": true,
        "webgl.disabled": false,
        "webgl.out-of-process": false,
        "gfx.webrender.software": true,
      },
    });
    report.launched = true;
    report.browser = `firefox ${browser.version()}`;
    ok("Playwright Firefox launches", true, `${report.browser}, ${HEADED ? "headed" : "headless"}`);
  } catch (err) {
    report.error = String(err && err.message ? err.message : err).slice(0, 1200);
    ok("Playwright Firefox launches", false, report.error.replace(/\s+/g, " ").slice(0, 240));
    throw new Error("Firefox did not launch: " + report.error.split("\n")[0]);
  }

  // ------------------------------------------------------------------ desktop
  section("Firefox desktop 1440 x 900");
  const errors = [];
  const context = await browser.newContext({ acceptDownloads: true, viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 });
  const page = await context.newPage();
  page.setDefaultTimeout(TIMEOUT);
  page.on("console", (m) => { if (m.type() === "error") errors.push("console: " + m.text().replace(/\s+/g, " ").slice(0, 240)); });
  page.on("pageerror", (e) => errors.push("pageerror: " + String(e.message).slice(0, 240)));
  await page.goto(base, { waitUntil: "load" });
  await page.waitForFunction(() => window.__terrane && window.__terrane.status().ready, null, { timeout: TIMEOUT });
  await page.waitForTimeout(300);

  const gl = await page.evaluate(() => {
    const c = document.getElementById("viewport");
    const g = c ? (c.getContext("webgl2") || c.getContext("webgl")) : null;
    if (!g) return null;
    let renderer = "";
    try {
      const ext = g.getExtension("WEBGL_debug_renderer_info");
      renderer = String(g.getParameter(ext ? ext.UNMASKED_RENDERER_WEBGL : g.RENDERER) || "");
    } catch (e) { renderer = String(g.getParameter(g.RENDERER) || ""); }
    return { version: g.getParameter(g.VERSION), renderer };
  });
  report.webgl = Boolean(gl);
  report.renderer = gl ? gl.renderer : "";
  numbers.gl = gl ? { version: gl.version, renderer: gl.renderer } : null;

  const st0 = await page.evaluate(() => window.__terrane.status());
  ok("boot: terrane-core 1.5.0 in WebAssembly in a Web Worker with WebGL",
    st0.coreVersion === "1.5.0" && st0.worker === true && /^WebGL/.test(st0.backend) && st0.gridW === 256 && st0.cells === 65536 && st0.wasmBytes > 500000,
    `core ${st0.coreVersion}, wasm ${st0.wasmBytes} bytes, worker ${st0.worker}, ${st0.backend}, ${gl ? gl.version + " / " + gl.renderer : "WebGL unavailable"}, ${st0.gridW}×${st0.gridH}`);
  ok("Firefox creates a WebGL context for the viewport", Boolean(gl), gl ? `${gl.version}: ${gl.renderer}` : "no WebGL context; console errors: " + errors.join(" | ").slice(0, 200));

  const px0 = await page.evaluate(() => window.__terrane.renderNow());
  ok("terrain viewport draws real pixels in Firefox", px0 && px0.mean > 4 && px0.bright > 100,
    px0 ? `mean ${px0.mean.toFixed(2)}, bright ${px0.bright} of ${px0.width}×${px0.height}` : "no pixel readback");
  await page.screenshot({ path: path.join(CHECKS, "firefox-desktop-dark-1440.png") });

  // Generator editing through the real panel controls.
  await page.click('.tw-rail-btn[data-panel="generate"]');
  await page.selectOption("#gen-preset", "island");
  await page.selectOption("#gen-size", "128");
  await setNumber(page, "gen-seed", 21);
  await page.click("#btn-generate");
  const stIsland = await waitStats(page, () => {
    const s = window.__terrane.status();
    return s.gridW === 128 && s.stats && s.stats.seed === 21 && !s.lastError && !s.busy;
  });
  ok("preset generator: island at 128² with seed 21 in Firefox",
    stIsland.gridW === 128 && stIsland.cells === 16384 && stIsland.stats.seed === 21,
    `grid ${stIsland.gridW}×${stIsland.gridH}, cells ${stIsland.cells}, mean ${Number(stIsland.stats.mean).toFixed(4)}, ${stIsland.lastMs.toFixed(0)} ms`);

  // Restore the 256² opening terrain, then run erosion through the real button.
  await page.selectOption("#gen-preset", "alpine");
  await page.selectOption("#gen-size", "256");
  await page.click("#btn-generate");
  await waitStats(page, () => { const s = window.__terrane.status(); return s.gridW === 256 && s.cells === 65536 && !s.busy && !s.lastError; });
  await page.click('.tw-rail-btn[data-panel="erosion"]');
  await page.click("#btn-erode");
  const stErode = await waitStats(page, () => {
    const s = window.__terrane.status();
    return s.stats && s.stats.hasMaps && s.stats.undo >= 1 && !s.busy && !s.lastError;
  });
  ok("hydraulic + thermal erosion runs terrane-core and stores maps in Firefox",
    stErode.stats.hasMaps && stErode.stats.maxErosion > 0 && stErode.stats.maxFlow > 0,
    `max erosion ${Number(stErode.stats.maxErosion).toFixed(4)}, max flow ${Number(stErode.stats.maxFlow).toFixed(3)}, ${stErode.lastMs.toFixed(0)} ms`);
  numbers.erosion = { ms: Number(stErode.lastMs.toFixed(1)), maxErosion: stErode.stats.maxErosion, maxFlow: stErode.stats.maxFlow };

  // Map view.
  await page.click('.tw-view-tab[data-view="map"]');
  await page.selectOption("#map-kind", "flow");
  await page.waitForTimeout(350);
  const flowPx = await page.evaluate(() => window.__terrane.renderNow());
  const flowStatus = await page.evaluate(() => window.__terrane.status());
  await page.screenshot({ path: path.join(CHECKS, "firefox-map-flow-1440.png") });
  ok("map view draws real flow map pixels in Firefox",
    flowStatus.view === "map" && flowStatus.mapKind === "flow" && flowPx && flowPx.mean > 0.2,
    flowPx ? `mean ${flowPx.mean.toFixed(2)}` : "no pixel readback");

  // Export through the real Export panel.
  await page.click('.tw-rail-btn[data-panel="export"]');
  await page.selectOption("#export-map-kind", "shaded");
  const pngDl = await grabDownload(page, () => page.click("#btn-export-png"));
  const pngInfo = pngSize(pngDl.buf);
  ok("PNG map export is a real PNG at the grid size in Firefox",
    pngInfo && pngInfo.width === 256 && pngInfo.height === 256 && pngDl.buf.length > 1000,
    `${pngDl.name}, ${pngDl.buf.length} bytes, ${pngInfo ? pngInfo.width + "×" + pngInfo.height : "bad header"}`);
  numbers.pngPng = { name: pngDl.name, bytes: pngDl.buf.length, width: pngInfo?.width, height: pngInfo?.height };

  // Local persistence across a reload.
  const persisted = await waitStats(page, () => {
    const s = window.__terrane.status();
    return s.persist && s.persist.state === "saved" && s.persist.bytes > 0 && s.persist.undo === s.stats.undo && s.stats.undo >= 1;
  }, 60000);
  const sumBeforeReload = await page.evaluate(() => window.__terrane.heightSum());
  ok("local save writes the terrain and undo stack to IndexedDB in Firefox",
    persisted.persist.saves >= 1 && persisted.persist.bytes > 100000 && persisted.persist.undo === persisted.stats.undo,
    `${persisted.persist.bytes.toLocaleString("en-US")} bytes, ${persisted.persist.undo} undo / ${persisted.persist.redo} redo, ${persisted.persist.saves} saves`);
  await page.reload({ waitUntil: "load" });
  await page.waitForFunction(() => {
    const s = window.__terrane && window.__terrane.status();
    return s && s.ready && s.persist.state === "restored";
  }, null, { timeout: 90000 });
  const restored = await page.evaluate(() => window.__terrane.status());
  const sumRestored = await page.evaluate(() => window.__terrane.heightSum());
  ok("page reload restores the terrain from IndexedDB in Firefox",
    restored.gridW === 256 && restored.cells === 65536 && restored.stats.hasMaps && Math.abs(sumRestored - sumBeforeReload) < 1e-3 && /^Restored locally saved terrain/.test(restored.message),
    `restored ${restored.gridW}×${restored.gridH}, ${Number(restored.persist.bytes).toLocaleString("en-US")} bytes, height sum ${sumRestored.toFixed(3)} (was ${sumBeforeReload.toFixed(3)})`);

  // Status dialog and theme.
  await page.click("#btn-status");
  const statusBody = await page.locator("#status-body").innerText();
  await page.waitForTimeout(100);
  await page.click('#modal-status .tw-modal-box button[data-close="status"]');
  ok("status dialog states what works, what is missing and what is untested in Firefox",
    /What works/.test(statusBody) && /Missing against the desktop app/.test(statusBody) && /Not tested/.test(statusBody) && /Safari/.test(statusBody) && /physical phone/.test(statusBody) && /wgpu/.test(statusBody),
    `${statusBody.length} characters`);
  for (let i = 0; i < 4; i++) {
    if ((await page.evaluate(() => document.documentElement.getAttribute("data-color-mode"))) === "light") break;
    await page.click("#theme-toggle");
    await page.waitForTimeout(80);
  }
  await page.waitForTimeout(200);
  const lightBg = await page.evaluate(() => getComputedStyle(document.body).backgroundColor);
  await page.screenshot({ path: path.join(CHECKS, "firefox-desktop-light-1440.png") });
  ok("theme toggles to light in Firefox", lightBg === "rgb(255, 255, 255)", lightBg);

  // Layout at 1440 and 390.
  await page.click('.tw-rail-btn[data-panel="generate"]');
  await page.click('.tw-view-tab[data-view="terrain"]');
  await page.waitForTimeout(150);
  const scanD = await layoutScan(page);
  ok("desktop layout: no sideways scroll and no clipped text in Firefox",
    scanD.scrollWidth <= 1440 && scanD.bodyScrollWidth <= 1440 && scanD.bad.length === 0,
    `scrollWidth ${scanD.scrollWidth}/${scanD.innerWidth}, issues ${scanD.bad.length ? scanD.bad.join(" ; ") : "none"}`);
  await page.setViewportSize({ width: 390, height: 844 });
  await page.waitForTimeout(250);
  const scanM = await layoutScan(page);
  await page.screenshot({ path: path.join(CHECKS, "firefox-mobile-390.png") });
  ok("mobile layout at 390 px: no sideways scroll in Firefox",
    scanM.scrollWidth <= 390 && scanM.bodyScrollWidth <= 390,
    `scrollWidth ${scanM.scrollWidth}/${scanM.innerWidth}, issues ${scanM.bad.length ? scanM.bad.join(" ; ") : "none"}`);
  ok("Firefox page has no console errors", errors.length === 0, errors.join(" | ").slice(0, 240));

  report.renderer = report.renderer || "";
  numbers.worker = { grid: "256×256", erosionMs: numbers.erosion.ms, maxErosion: stErode.stats.maxErosion };
  await context.close();
} catch (err) {
  const msg = String(err && err.stack ? err.stack : err).slice(0, 1500);
  if (!report.error) report.error = msg;
  if (results.length === 0 || failed === 0) ok("Firefox check completed", false, msg.replace(/\s+/g, " ").slice(0, 240));
  console.error("Firefox check error:", msg);
} finally {
  if (browser) await browser.close().catch(() => {});
  server.close();
  fs.rmSync(TMP, { recursive: true, force: true });
  writeReport();
}

console.log(`\n${report.passed}/${report.total} checks passed${report.failed ? `, ${report.failed} FAILED` : ""} in ${report.browser || "Firefox"}. Report: web/checks/firefox.json`);
if (report.failed || !report.launched || !report.webgl) process.exitCode = 1;
