#!/usr/bin/env node
// Real-browser check for Terrane Web.
//
// Serves web/dist, drives headless Chromium with real pointer, keyboard,
// select and file-input events, and asserts the generator, erosion, brush
// edits, undo/redo, maps, mesh views, exports and layout do real work.
// Writes screenshots and a JSON report into web/checks/.
//
// Setup:  npm ci && npx playwright install chromium
// Run:    node web/scripts/build-web.mjs && node web/scripts/check-web.mjs

import { chromium } from "playwright";
import { startServer } from "./serve-web.mjs";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const CHECKS = path.resolve(here, "..", "checks");
fs.mkdirSync(CHECKS, { recursive: true });
const TMP = fs.mkdtempSync(path.join(os.tmpdir(), "terrane-web-check-"));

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

async function grabDownload(page, trigger, timeout = 180000) {
  const [download] = await Promise.all([page.waitForEvent("download", { timeout }), trigger()]);
  const name = download.suggestedFilename();
  const dest = path.join(TMP, `${Date.now()}-${name}`);
  await download.saveAs(dest);
  return { name, path: dest, buf: fs.readFileSync(dest) };
}

async function boot(browser, url, contextOptions, errors) {
  const context = await browser.newContext({ acceptDownloads: true, ...contextOptions });
  const page = await context.newPage();
  page.setDefaultTimeout(90000);
  page.on("console", (m) => { if (m.type() === "error") errors.push("console: " + m.text().replace(/\s+/g, " ").slice(0, 240)); });
  page.on("pageerror", (e) => errors.push("pageerror: " + String(e.message).slice(0, 240)));
  await page.goto(url, { waitUntil: "load" });
  await page.waitForFunction(() => window.__terrane && window.__terrane.status().ready, null, { timeout: 90000 });
  await page.waitForTimeout(200);
  return { context, page };
}

async function setTheme(page, want) {
  for (let i = 0; i < 4; i++) {
    const cur = await page.evaluate(() => document.documentElement.getAttribute("data-color-mode"));
    if (cur === want) return cur;
    await page.click("#theme-toggle");
    await page.waitForTimeout(60);
  }
  return page.evaluate(() => document.documentElement.getAttribute("data-color-mode"));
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

async function waitStats(page, predicate, timeout = 120000) {
  await page.waitForFunction(predicate, null, { timeout });
  return page.evaluate(() => window.__terrane.status());
}

const { server, port } = await startServer(0);
const base = `http://127.0.0.1:${port}/`;
const browser = await chromium.launch({
  args: [
    "--no-sandbox",
    "--disable-dev-shm-usage",
    "--enable-unsafe-swiftshader",
    "--ignore-gpu-blocklist",
  ],
});

try {
  // ------------------------------------------------------------------ desktop
  section("Desktop 1440 x 900");
  const dErrors = [];
  const { context: dCtx, page } = await boot(browser, base, { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }, dErrors);

  const st0 = await page.evaluate(() => window.__terrane.status());
  const px0 = await page.evaluate(() => window.__terrane.renderNow());
  const statusLine = await page.locator("#status-line").innerText();
  ok("boot: terrane-core 1.3.0 in WebAssembly, WebGL 2, 256×256 opening terrain",
    st0.coreVersion === "1.3.0" && st0.backend === "WebGL 2" && st0.gridW === 256 && st0.cells === 65536 && st0.wasmBytes > 500000,
    `core ${st0.coreVersion}, wasm ${st0.wasmBytes} bytes, ${st0.backend}, ${st0.gridW}×${st0.gridH}, cells ${st0.cells}`);
  ok("status line names solver version, grid, renderer backend and limits",
    /Terrane core 1\.3\.0/.test(statusLine) && /256×256/.test(statusLine) && /WebGL 2/.test(statusLine) && /limits: grid 64–2048/.test(statusLine) && /Web Worker/.test(statusLine) && /saved locally \(IndexedDB/.test(statusLine),
    statusLine.replace(/\s+/g, " ").slice(0, 240));
  ok("terrain viewport draws real pixels", px0 && px0.mean > 4 && px0.bright > 100, px0 ? `mean ${px0.mean.toFixed(2)}, bright ${px0.bright} of ${px0.width}×${px0.height}` : "no pixels");
  await page.screenshot({ path: path.join(CHECKS, "desktop-dark-1440.png") });

  // Generator editing through the real panel controls.
  await page.selectOption("#gen-preset", "island");
  await page.selectOption("#gen-size", "128");
  await setNumber(page, "gen-seed", 21);
  await page.click("#btn-generate");
  const stIsland = await waitStats(page, () => {
    const s = window.__terrane.status();
    return s.gridW === 128 && s.stats && s.stats.seed === 21 && !s.lastError;
  });
  ok("preset generator: island at 128² with seed 21", stIsland.gridW === 128 && stIsland.cells === 16384 && stIsland.stats.seed === 21,
    `grid ${stIsland.gridW}×${stIsland.gridH}, cells ${stIsland.cells}, mean ${Number(stIsland.stats.mean).toFixed(4)}, ${stIsland.lastMs.toFixed(0)} ms`);

  await page.selectOption("#gen-preset", "custom");
  await page.selectOption("#gen-kind", "ridged");
  await page.selectOption("#gen-size", "128");
  await setNumber(page, "gen-seed", 5);
  await setNumber(page, "gen-octaves", 5);
  await page.click("#btn-generate");
  const stCustom = await waitStats(page, () => {
    const s = window.__terrane.status();
    return s.stats && s.stats.seed === 5 && !s.lastError && s.panel === "generate";
  });
  ok("custom generator: ridged fBm at 128²", stCustom.gridW === 128 && stCustom.stats.seed === 5 && stCustom.stats.mean > 0 && stCustom.stats.mean < 1,
    `mean ${Number(stCustom.stats.mean).toFixed(4)}, min ${Number(stCustom.stats.min).toFixed(3)}, max ${Number(stCustom.stats.max).toFixed(3)}, ${stCustom.lastMs.toFixed(0)} ms`);

  // Back to the 256² alpine preset for erosion and exports.
  await page.selectOption("#gen-preset", "alpine");
  await page.selectOption("#gen-size", "256");
  await setNumber(page, "gen-seed", 7);
  await page.click("#btn-generate");
  const stAlpine = await waitStats(page, () => {
    const s = window.__terrane.status();
    return s.gridW === 256 && s.stats && s.stats.seed === 7 && !s.lastError;
  });
  ok("alpine preset restored at 256²", stAlpine.cells === 65536, `${stAlpine.lastMs.toFixed(0)} ms, mean ${Number(stAlpine.stats.mean).toFixed(4)}`);

  // Erosion through the real controls.
  await page.click('.tw-rail-btn[data-panel="erosion"]');
  await setNumber(page, "ero-droplets", 4000);
  await setNumber(page, "ero-titer", 4);
  await setNumber(page, "ero-seed", 3);
  await page.click("#btn-erode");
  const stErode = await waitStats(page, () => {
    const s = window.__terrane.status();
    return s.stats && s.stats.hasMaps && s.stats.undo >= 1 && !s.lastError;
  });
  const erosionMs = stErode.lastMs;
  const reportText = await page.locator("#erosion-report").innerText();
  ok("hydraulic + thermal erosion runs terrane-core and stores maps",
    stErode.stats.hasMaps && stErode.stats.maxErosion > 0 && stErode.stats.maxFlow > 0 && /hydraulic/.test(reportText) && /thermal/.test(reportText),
    `max erosion ${Number(stErode.stats.maxErosion).toFixed(4)}, max flow ${Number(stErode.stats.maxFlow).toFixed(3)}, max sediment ${Number(stErode.stats.maxSediment).toFixed(4)}, ${erosionMs.toFixed(0)} ms`);
  numbers.erosion = { droplets: 4000, thermalIterations: 4, ms: Number(erosionMs.toFixed(1)), maxErosion: stErode.stats.maxErosion, maxFlow: stErode.stats.maxFlow };

  // Map view: flow then sediment.
  await page.click('.tw-view-tab[data-view="map"]');
  await page.selectOption("#map-kind", "flow");
  await page.waitForTimeout(250);
  const flowPx = await page.evaluate(() => window.__terrane.renderNow());
  const flowStatus = await page.evaluate(() => window.__terrane.status());
  await page.screenshot({ path: path.join(CHECKS, "desktop-map-flow-1440.png") });
  await page.selectOption("#map-kind", "sediment");
  await page.waitForTimeout(250);
  const sedPx = await page.evaluate(() => window.__terrane.renderNow());
  ok("map view draws real flow and sediment maps from the core",
    flowStatus.view === "map" && flowStatus.mapKind === "flow" && flowPx.mean > 0.2 && sedPx.mean > 0.2 && flowPx.bright >= 0,
    `flow mean ${flowPx.mean.toFixed(2)}, sediment mean ${sedPx.mean.toFixed(2)}`);
  await page.screenshot({ path: path.join(CHECKS, "desktop-map-sediment-1440.png") });

  // Mesh view.
  await page.click('.tw-view-tab[data-view="mesh"]');
  await page.waitForTimeout(200);
  const meshPx = await page.evaluate(() => window.__terrane.renderNow());
  await page.screenshot({ path: path.join(CHECKS, "desktop-mesh-1440.png") });
  ok("mesh view draws the wireframe", meshPx && meshPx.mean > 0.5 && meshPx.bright > 20,
    meshPx ? `mean ${meshPx.mean.toFixed(2)}, bright ${meshPx.bright}` : "no pixels");

  // Brush edit through real pointer events on the Map view.
  await page.click('.tw-rail-btn[data-panel="brush"]');
  await page.click('.tw-view-tab[data-view="map"]');
  await page.selectOption("#map-kind", "shaded");
  await page.waitForTimeout(250);
  await page.selectOption("#brush-tool", "raise");
  await setNumber(page, "brush-radius", 0.12);
  await setNumber(page, "brush-strength", 0.9);
  const before = await page.evaluate(() => window.__terrane.heightSum());
  const pA = await page.evaluate(() => window.__terrane.viewportPoint(0.42, 0.5));
  const pB = await page.evaluate(() => window.__terrane.viewportPoint(0.58, 0.54));
  await page.mouse.move(pA.x, pA.y);
  await page.mouse.down();
  for (let i = 1; i <= 6; i++) {
    await page.mouse.move(pA.x + ((pB.x - pA.x) * i) / 6, pA.y + ((pB.y - pA.y) * i) / 6);
    await page.waitForTimeout(70);
  }
  await page.mouse.up();
  await page.waitForTimeout(120);
  const afterPaint = await page.evaluate(() => window.__terrane.status());
  const afterSum = await page.evaluate(() => window.__terrane.heightSum());
  const brushText = await page.locator("#brush-report").innerText().catch(() => "");
  ok("brush raise drag changes heights through apply_brush and adds undo steps",
    Math.abs(afterSum - before) > 0.01 && afterPaint.stats.undo >= 1 && /raise/.test(brushText),
    `height sum ${before.toFixed(2)} → ${afterSum.toFixed(2)}, undo ${afterPaint.stats.undo}, ${afterPaint.lastMs.toFixed(0)} ms`);
  const u0 = afterPaint.stats.undo;
  await page.click("#btn-undo");
  await page.waitForFunction((p) => { const st = window.__terrane.status(); return st.stats.undo === p - 1 && !st.busy; }, u0);
  const undon = await page.evaluate(() => window.__terrane.status());
  const undoneSum = await page.evaluate(() => window.__terrane.heightSum());
  ok("undo restores the pre-brush heights", undoneSum === before || Math.abs(undoneSum - before) < 1e-4,
    `height sum back to ${undoneSum.toFixed(2)} (undo ${undon.stats.undo}, redo ${undon.stats.redo})`);
  while (true) {
    const s = await page.evaluate(() => window.__terrane.status());
    if (s.stats.undo <= 0) break;
    const prev = s.stats.undo;
    await page.click("#btn-undo");
    await page.waitForFunction((p) => { const st = window.__terrane.status(); return st.stats.undo < p && !st.busy; }, prev);
    await page.waitForTimeout(30);
  }
  ok("repeated undo reaches the start of history", (await page.evaluate(() => window.__terrane.status())).stats.undo === 0,
    `redo stack ${(await page.evaluate(() => window.__terrane.status())).stats.redo}`);
  const r0 = (await page.evaluate(() => window.__terrane.status())).stats.redo;
  await page.click("#btn-redo");
  await page.waitForFunction((p) => { const st = window.__terrane.status(); return st.stats.redo === p - 1 && !st.busy; }, r0);
  const redo1 = await page.evaluate(() => window.__terrane.heightSum());
  await page.click("#btn-redo");
  await page.waitForFunction((p) => { const st = window.__terrane.status(); return st.stats.redo === p - 2 && !st.busy; }, r0);
  const redo2 = await page.evaluate(() => window.__terrane.heightSum());
  ok("redo replays history in order: erosion state, then the brush stroke", Math.abs(redo1 - before) < 1e-4 && Math.abs(redo2 - afterSum) < 1e-4 && Math.abs(redo2 - before) > 1e-4,
    `height sum ${redo1.toFixed(2)} → ${redo2.toFixed(2)} (painted was ${afterSum.toFixed(2)})`);

  // -------------------------------------- Local persistence across a reload
  section("Local persistence (IndexedDB) across a page reload");
  const persisted = await waitStats(page, () => {
    const s = window.__terrane.status();
    return s.persist.state === "saved" && s.persist.bytes > 0 && s.persist.undo === s.stats.undo && s.persist.redo === s.stats.redo && s.stats.undo >= 1;
  }, 30000);
  const sumBeforeReload = await page.evaluate(() => window.__terrane.heightSum());
  const undoBeforeReload = persisted.stats.undo;
  ok("local save writes the terrain and undo/redo stacks to IndexedDB",
    persisted.persist.saves >= 1 && persisted.persist.bytes > 100000 && persisted.persist.undo === persisted.stats.undo && persisted.persist.redo === persisted.stats.redo && persisted.persist.undo >= 1,
    `${persisted.persist.bytes.toLocaleString("en-US")} bytes, ${persisted.persist.undo} undo / ${persisted.persist.redo} redo snapshots, encode ${persisted.persist.saveMs.toFixed(1)} ms, IndexedDB put ${persisted.persist.idbMs.toFixed(1)} ms, ${persisted.persist.saves} saves so far`);
  const persistSmall = { ...persisted.persist };
  await page.reload({ waitUntil: "load" });
  await page.waitForFunction(() => {
    const s = window.__terrane && window.__terrane.status();
    return s && s.ready && s.persist.state === "restored";
  }, null, { timeout: 60000 });
  const restored = await page.evaluate(() => window.__terrane.status());
  const sumRestored = await page.evaluate(() => window.__terrane.heightSum());
  ok("page reload restores the terrain from IndexedDB",
    restored.gridW === 256 && restored.cells === 65536 && restored.stats.name === "Terrane" && restored.stats.hasMaps && Math.abs(sumRestored - sumBeforeReload) < 1e-3 && /^Restored locally saved terrain/.test(restored.message),
    `restored ${restored.gridW}×${restored.gridH}, ${restored.persist.bytes.toLocaleString("en-US")} bytes in ${restored.persist.restoreMs.toFixed(0)} ms, height sum ${sumRestored.toFixed(3)} (was ${sumBeforeReload.toFixed(3)}), message: ${restored.message.slice(0, 80)}`);
  ok("page reload restores the undo and redo history",
    restored.persist.undo === persistSmall.undo && restored.persist.redo === persistSmall.redo && restored.stats.undo === undoBeforeReload,
    `${restored.stats.undo} undo / ${restored.stats.redo} redo after reload (had ${persistSmall.undo} / ${persistSmall.redo})`);
  const beforeUndoReload = await page.evaluate(() => window.__terrane.heightSum());
  await page.click("#btn-undo");
  await page.waitForFunction((p) => { const s = window.__terrane.status(); return s.stats.undo === p - 1 && !s.busy; }, undoBeforeReload);
  const afterUndoReload = await page.evaluate(() => window.__terrane.heightSum());
  ok("undo after reload works on the restored undo stack",
    Math.abs(afterUndoReload - beforeUndoReload) > 1e-4 && Math.abs(afterUndoReload - redo1) < 1e-2,
    `height sum ${beforeUndoReload.toFixed(2)} → ${afterUndoReload.toFixed(2)} (redo state was ${redo1.toFixed(2)}), undo now ${(await page.evaluate(() => window.__terrane.status())).stats.undo}`);
  numbers.persist256 = {
    bytes: persistSmall.bytes,
    undo: persistSmall.undo,
    redo: persistSmall.redo,
    encodeMs: Number(persistSmall.saveMs.toFixed(1)),
    idbPutMs: Number(persistSmall.idbMs.toFixed(1)),
    restoreMs: Number(restored.persist.restoreMs.toFixed(1)),
  };

  // Exports through the real Export panel.
  await page.click('.tw-rail-btn[data-panel="export"]');
  await page.selectOption("#export-map-kind", "shaded");
  const pngDl = await grabDownload(page, () => page.click("#btn-export-png"));
  const pngInfo = pngSize(pngDl.buf);
  ok("PNG map export is a real PNG at the grid size", pngInfo && pngInfo.width === 256 && pngInfo.height === 256 && pngDl.buf.length > 1000,
    `${pngDl.name}, ${pngDl.buf.length} bytes, ${pngInfo ? pngInfo.width + "×" + pngInfo.height : "bad header"}`);
  numbers.pngPng = { name: pngDl.name, bytes: pngDl.buf.length, width: pngInfo?.width, height: pngInfo?.height };

  const viewDl = await grabDownload(page, () => page.click("#btn-export-view"));
  ok("PNG viewport snapshot downloads a PNG", pngSize(viewDl.buf) !== null, `${viewDl.name}, ${viewDl.buf.length} bytes`);

  await page.selectOption("#export-mesh-max", "65536");
  const objDl = await grabDownload(page, () => page.click("#btn-export-obj"));
  const objText = objDl.buf.toString("utf8");
  ok("OBJ mesh export comes from terrane-core's OBJ writer", objDl.name === "terrane.obj" && objText.includes("o terrain") && objText.includes("v ") && objText.includes("f ") && objText.includes("Terrane 1.3.0"),
    `${objDl.buf.length.toLocaleString("en-US")} bytes, ${objText.split("\n").filter((l) => l.startsWith("v ")).length} vertices`);
  numbers.obj = { bytes: objDl.buf.length };

  const stlDl = await grabDownload(page, () => page.click("#btn-export-stl"));
  const stlTris = stlDl.buf.length >= 84 ? stlDl.buf.readUInt32LE(80) : 0;
  ok("STL mesh export is a valid binary STL", stlDl.name === "terrane.stl" && stlDl.buf.length === 84 + stlTris * 50 && stlTris > 100,
    `${stlDl.buf.length.toLocaleString("en-US")} bytes, ${stlTris.toLocaleString("en-US")} triangles`);
  numbers.stl = { bytes: stlDl.buf.length, triangles: stlTris };

  const projDl = await grabDownload(page, () => page.click("#btn-save-project"));
  const projMagic = projDl.buf.subarray(0, 5).toString("latin1");
  ok("project save writes a .terrane file", projDl.name.endsWith(".terrane") && projMagic === "TERRA" && projDl.buf.length > 100000,
    `${projDl.name}, ${projDl.buf.length.toLocaleString("en-US")} bytes, magic ${projMagic}`);
  numbers.project = { name: projDl.name, bytes: projDl.buf.length };

  await page.setInputFiles("#file-open", projDl.path);
  const loaded = await waitStats(page, () => {
    const s = window.__terrane.status();
    return /Opened /.test(s.message) && !s.lastError;
  });
  ok("saved .terrane project opens again through the core project reader", loaded.gridW === 256 && loaded.cells === 65536 && loaded.stats.name === "Terrane" && loaded.stats.hasMaps,
    `message: ${loaded.message}`);

  // Status dialog and theme.
  await page.click("#btn-status");
  const statusBody = await page.locator("#status-body").innerText();
  await page.waitForTimeout(100);
  await page.screenshot({ path: path.join(CHECKS, "desktop-status-1440.png") });
  await page.click('#modal-status .tw-modal-box button[data-close="status"]');
  ok("status dialog states what works, what is missing and what is untested",
    /What works/.test(statusBody) && /Missing against the desktop app/.test(statusBody) && /Not tested/.test(statusBody) && /wgpu/.test(statusBody),
    `${statusBody.length} characters`);

  const darkBg = await page.evaluate(() => getComputedStyle(document.body).backgroundColor);
  await setTheme(page, "light");
  await page.waitForTimeout(150);
  const lightBg = await page.evaluate(() => getComputedStyle(document.body).backgroundColor);
  await page.screenshot({ path: path.join(CHECKS, "desktop-light-1440.png") });
  ok("theme toggles dark and light Primer colours", darkBg !== lightBg && lightBg === "rgb(255, 255, 255)", `${darkBg} → ${lightBg}`);
  await setTheme(page, "dark");
  await page.waitForTimeout(100);

  // Layout at 1440.
  await page.click('.tw-rail-btn[data-panel="generate"]');
  await page.click('.tw-view-tab[data-view="terrain"]');
  await page.waitForTimeout(120);
  const scanD = await layoutScan(page);
  ok("desktop layout: no sideways scroll and no clipped text", scanD.scrollWidth <= 1440 && scanD.bodyScrollWidth <= 1440 && scanD.bad.length === 0,
    `scrollWidth ${scanD.scrollWidth}/${scanD.innerWidth}, page height ${scanD.scrollHeight}/${scanD.innerHeight}, issues ${scanD.bad.length ? scanD.bad.join(" ; ") : "none"}`);
  ok("desktop page has no console errors", dErrors.length === 0, dErrors.join(" | ").slice(0, 220));
  // --------------------------------------- Web Worker: big run, page stays live
  section("Web Worker: 512 × 512 run off the main thread");
  await page.click('.tw-rail-btn[data-panel="generate"]');
  await page.selectOption("#gen-preset", "alpine");
  await page.selectOption("#gen-size", "512");
  await setNumber(page, "gen-seed", 7);
  await page.click("#btn-generate");
  const st512 = await waitStats(page, () => /^Generated 512/.test(window.__terrane.status().message) && window.__terrane.status().gridW === 512, 180000);
  ok("terrane-core runs in a Web Worker and generates 512²", st512.worker === true && st512.cells === 262144 && st512.stats.seed === 7,
    `worker ${st512.worker}, 512×512, ${st512.lastMs.toFixed(0)} ms`);
  const workerLine = await page.locator("#status-limits").innerText();
  ok("status line names the Web Worker limit", /Web Worker/.test(workerLine), workerLine.slice(0, 120));
  // rAF sampler: counts frames and the longest gap on the main thread.
  await page.evaluate(() => {
    window.__probe = { frames: 0, maxGap: 0, last: performance.now() };
    const loop = () => {
      const p = window.__probe; const now = performance.now();
      p.frames++; const gap = now - p.last; if (gap > p.maxGap) p.maxGap = gap; p.last = now;
      requestAnimationFrame(loop);
    };
    requestAnimationFrame(loop);
  });
  await page.click('.tw-rail-btn[data-panel="erosion"]');
  await setNumber(page, "ero-droplets", 20000);
  await setNumber(page, "ero-maxsteps", 64);
  await setNumber(page, "ero-wave", 512);
  await setNumber(page, "ero-brush", 3);
  await setNumber(page, "ero-seed", 7);
  await setNumber(page, "ero-titer", 12);
  await page.evaluate(() => { window.__probe.frames = 0; window.__probe.maxGap = 0; window.__probe.last = performance.now(); });
  await page.click("#btn-erode");
  await page.waitForTimeout(60);
  const busyText = await page.locator("#busy-msg").innerText();
  const busyVisible = await page.locator("#busy-msg").isVisible();
  await page.screenshot({ path: path.join(CHECKS, "desktop-worker-512-1440.png") });
  // The page must still handle input while the worker runs: toggle the theme.
  const themeBefore = await page.evaluate(() => document.documentElement.getAttribute("data-color-mode"));
  await page.click("#theme-toggle");
  await page.waitForTimeout(80);
  const themeDuring = await page.evaluate(() => document.documentElement.getAttribute("data-color-mode"));
  ok("busy label is shown and the theme button still works during erosion", busyVisible && /elapsed/.test(busyText) && /Web Worker/.test(busyText) && themeDuring !== themeBefore,
    `busy "${busyText.slice(0, 80)}", theme ${themeBefore} → ${themeDuring}`);
  const stErode512 = await waitStats(page, () => /^Erosion done/.test(window.__terrane.status().message), 240000);
  const probe = await page.evaluate(() => ({ frames: window.__probe.frames, maxGap: window.__probe.maxGap }));
  // back to dark
  for (let i = 0; i < 4; i++) {
    if ((await page.evaluate(() => document.documentElement.getAttribute("data-color-mode"))) === "dark") break;
    await page.click("#theme-toggle");
    await page.waitForTimeout(60);
  }
  const log512 = stErode512.progressLog || [];
  const hydLog = log512.filter((p) => p.hydraulic);
  const monotonic = hydLog.every((p, i) => i === 0 || (p.dropletsDone >= hydLog[i - 1].dropletsDone && p.wavesDone >= hydLog[i - 1].wavesDone));
  const progressOk = hydLog.length >= 40 && hydLog[0].dropletsDone === 0 && hydLog[0].dropletsTotal === 20000 && monotonic
    && hydLog[hydLog.length - 1].finished === true && hydLog[hydLog.length - 1].dropletsDone === 20000
    && hydLog[hydLog.length - 1].wavesTotal === 40 && hydLog[hydLog.length - 1].wavesDone === 40
    && log512[log512.length - 1].thermalPending === true;
  ok("core progress is real: monotonic droplet/wave counts from HydraulicErosion reach 20,000 droplets in 40 waves",
    progressOk, `${hydLog.length} progress updates from the worker; first ${hydLog[0] ? hydLog[0].dropletsDone + "/" + hydLog[0].dropletsTotal : "none"} droplets, last ${hydLog.length ? hydLog[hydLog.length - 1].dropletsDone + "/" + hydLog[hydLog.length - 1].dropletsTotal : "none"} in ${hydLog.length ? hydLog[hydLog.length - 1].wavesDone + "/" + hydLog[hydLog.length - 1].wavesTotal : "0"} waves; monotonic ${monotonic}`);
  ok("erosion at 512² (20,000 droplets, 12 thermal iterations) keeps the page responsive", stErode512.stats.erosion.hydraulic.droplets === 20000 && stErode512.stats.erosion.hydraulic.waves === 40 && probe.frames >= 8 && probe.maxGap < 500,
    `${stErode512.lastMs.toFixed(0)} ms wall, ${probe.frames} animation frames during the run, longest main-thread gap ${probe.maxGap.toFixed(0)} ms, max erosion ${Number(stErode512.stats.maxErosion).toFixed(4)}`);
  // Same terrain, same parameters: one blocking core call (the old path) vs the chunked worker path above.
  await page.click('.tw-rail-btn[data-panel="generate"]');
  await page.selectOption("#gen-size", "512");
  await setNumber(page, "gen-seed", 7);
  await page.click("#btn-generate");
  await waitStats(page, () => /^Generated 512/.test(window.__terrane.status().message) && window.__terrane.status().gridW === 512, 180000);
  const single = await page.evaluate(() => window.__terrane.benchErode({
    hydraulic: { droplets: 20000, capacity: 4, erosionRate: 0.3, depositionRate: 0.3, inertia: 0.05, gravity: 4, evaporation: 0.01, minSlope: 0.01, brushRadius: 3, maxSteps: 64, waveSize: 512, seed: 7 },
    thermal: { talusAngleDeg: 36, iterations: 12, rate: 0.35 },
  }));
  numbers.worker512 = { grid: "512×512", seed: 7, droplets: 20000, waves: 40, thermalIterations: 12, waveSize: 512, brushRadius: 3, maxSteps: 64, wallMs: Number(stErode512.lastMs.toFixed(1)), singleCallMs: Number(single.ms.toFixed(1)), progressUpdates: log512.length, frames: probe.frames, maxMainThreadGapMs: Number(probe.maxGap.toFixed(1)), maxErosion: stErode512.stats.maxErosion, mean: stErode512.stats.mean };
  // 1024 grid: the raised ceiling.
  await page.click('.tw-rail-btn[data-panel="generate"]');
  await page.selectOption("#gen-size", "1024");
  await page.click("#btn-generate");
  const st1024 = await waitStats(page, () => /^Generated 1024/.test(window.__terrane.status().message) && window.__terrane.status().gridW === 1024, 240000);
  await page.click('.tw-view-tab[data-view="terrain"]');
  await page.waitForTimeout(200);
  const px1024 = await page.evaluate(() => window.__terrane.renderNow());
  await page.screenshot({ path: path.join(CHECKS, "desktop-1024-1440.png") });
  ok("raised ceiling: 1024 × 1024 generation and 3D view work", st1024.worker === true && st1024.cells === 1048576 && st1024.lastMs > 0 && px1024 && px1024.mean > 5,
    `1024×1024 (1,048,576 cells) generated in ${st1024.lastMs.toFixed(0)} ms, view mean ${px1024 ? px1024.mean.toFixed(2) : "?"}`);
  await page.click('.tw-view-tab[data-view="map"]');
  let map1024 = null;
  try {
    await waitStats(page, () => window.__terrane.status().mapW === 1024, 20000);
  } catch (e) {}
  map1024 = await page.evaluate(() => window.__terrane.status());
  ok("1024 × 1024 map raster arrives from the worker", map1024.mapBytes === 1024 * 1024 * 4 && map1024.mapW === 1024,
    `${map1024.mapW}×${map1024.mapW}, ${map1024.mapBytes.toLocaleString("en-US")} bytes, msg "${map1024.message.slice(0, 60)}", err ${map1024.lastError}`);
  numbers.grid1024 = { cells: st1024.cells, generateMs: Number(st1024.lastMs.toFixed(1)), mapBytes: map1024.mapBytes };
  await page.click('.tw-view-tab[data-view="terrain"]');

  // ---------------------------------- 2048 grid: memory plan in web/README.md
  section("Raised ceiling: 2048 × 2048 with the documented memory plan");
  await page.click('.tw-rail-btn[data-panel="generate"]');
  await page.selectOption("#gen-preset", "alpine");
  await page.selectOption("#gen-size", "2048");
  await setNumber(page, "gen-seed", 7);
  await page.click("#btn-generate");
  const st2048 = await waitStats(page, () => /^Generated 2048/.test(window.__terrane.status().message) && window.__terrane.status().gridW === 2048, 240000);
  await page.click('.tw-view-tab[data-view="terrain"]');
  await page.waitForTimeout(250);
  const px2048 = await page.evaluate(() => window.__terrane.renderNow());
  await page.screenshot({ path: path.join(CHECKS, "desktop-2048-1440.png") });
  ok("2048 × 2048 generation and 3D view work", st2048.worker === true && st2048.cells === 4194304 && st2048.stats.seed === 7 && px2048 && px2048.mean > 5,
    `2048×2048 (4,194,304 cells) generated in ${st2048.lastMs.toFixed(0)} ms, view mean ${px2048 ? px2048.mean.toFixed(2) : "?"}`);
  await page.click('.tw-view-tab[data-view="map"]');
  let map2048 = null;
  try {
    await waitStats(page, () => window.__terrane.status().mapW === 2048, 60000);
  } catch (e) {}
  map2048 = await page.evaluate(() => window.__terrane.status());
  ok("2048 × 2048 map raster arrives from the worker", map2048.mapBytes === 2048 * 2048 * 4 && map2048.mapW === 2048,
    `${map2048.mapW}×${map2048.mapW}, ${map2048.mapBytes.toLocaleString("en-US")} bytes, msg "${map2048.message.slice(0, 60)}", err ${map2048.lastError}`);
  // One brush dab and one small erosion run on 2048².
  await page.click('.tw-rail-btn[data-panel="brush"]');
  await page.selectOption("#map-kind", "shaded");
  await page.waitForTimeout(300);
  const b2048Before = await page.evaluate(() => window.__terrane.heightSum());
  const p2048 = await page.evaluate(() => window.__terrane.viewportPoint(0.5, 0.5));
  await page.mouse.move(p2048.x, p2048.y);
  await page.mouse.down();
  await page.mouse.up();
  await page.waitForFunction((b) => {
    const s = window.__terrane.status();
    return s.stats.undo >= 1 && Math.abs(window.__terrane.heightSum() - b) > 0.001 && !s.lastError;
  }, b2048Before, { timeout: 30000 });
  const b2048 = await page.evaluate(() => window.__terrane.status());
  const b2048After = await page.evaluate(() => window.__terrane.heightSum());
  ok("2048 × 2048 brush dab edits heights and adds an undo step", Math.abs(b2048After - b2048Before) > 0.001 && b2048.stats.undo >= 1,
    `height sum ${b2048Before.toFixed(2)} → ${b2048After.toFixed(2)}, undo ${b2048.stats.undo}, ${b2048.lastMs.toFixed(0)} ms`);
  await page.click('.tw-rail-btn[data-panel="erosion"]');
  await setNumber(page, "ero-droplets", 2000);
  await setNumber(page, "ero-titer", 2);
  await setNumber(page, "ero-seed", 7);
  await page.click("#btn-erode");
  const ero2048 = await waitStats(page, () => /^Erosion done/.test(window.__terrane.status().message) && window.__terrane.status().stats.hasMaps, 240000);
  const sum2048 = await page.evaluate(() => window.__terrane.heightSum());
  ok("2048 × 2048 erosion runs terrane-core and stores maps", ero2048.stats.hasMaps && ero2048.stats.erosion.hydraulic.droplets === 2000 && ero2048.stats.undo >= 2,
    `2,000 droplets + 2 thermal iterations in ${ero2048.lastMs.toFixed(0)} ms, max erosion ${Number(ero2048.stats.maxErosion).toFixed(4)}, undo ${ero2048.stats.undo}`);
  // Persist the 2048² session: the 128 MiB cap drops the oldest snapshot.
  let saved2048 = null;
  try {
    saved2048 = await waitStats(page, () => {
      const s = window.__terrane.status();
      return s.persist.state === "saved" && s.persist.grid && s.persist.grid[0] === 2048 && s.persist.undo === s.stats.undo && s.persist.redo === s.stats.redo && s.stats.hasMaps;
    }, 120000);
  } catch (e) { saved2048 = await page.evaluate(() => window.__terrane.status()); }
  ok("2048 × 2048 session saves under the 128 MiB cap with undo and redo intact",
    saved2048.persist.state === "saved" && saved2048.persist.bytes > 100 * 1024 * 1024 && saved2048.persist.bytes <= 128 * 1024 * 1024 && saved2048.persist.undo === saved2048.stats.undo && saved2048.persist.droppedUndo === 0,
    `${saved2048.persist.state}, ${Number(saved2048.persist.bytes).toLocaleString("en-US")} bytes, ${saved2048.persist.undo} undo kept, ${saved2048.persist.droppedUndo} oldest undo dropped, encode ${saved2048.persist.saveMs.toFixed(0)} ms, IndexedDB put ${saved2048.persist.idbMs.toFixed(0)} ms`);
  await page.reload({ waitUntil: "load" });
  await page.waitForFunction(() => {
    const s = window.__terrane && window.__terrane.status();
    return s && s.ready && s.persist.state === "restored";
  }, null, { timeout: 120000 });
  const restored2048 = await page.evaluate(() => window.__terrane.status());
  const sumRestored2048 = await page.evaluate(() => window.__terrane.heightSum());
  ok("2048 × 2048 reload restores the terrain from the local save",
    restored2048.gridW === 2048 && restored2048.stats.hasMaps && Math.abs(sumRestored2048 - sum2048) < 1e-2 && restored2048.persist.undo === saved2048.persist.undo,
    `restored ${restored2048.gridW}×${restored2048.gridH} with ${restored2048.stats.undo} undo in ${restored2048.persist.restoreMs.toFixed(0)} ms, height sum ${sumRestored2048.toFixed(2)} (was ${sum2048.toFixed(2)})`);
  // A brush dab after reload snapshots the map-bearing terrain (80 MiB); with
  // the 80 MiB current terrain that is 160 MiB, over the 128 MiB cap, so older
  // undo snapshots must be dropped and reported.
  await page.click('.tw-rail-btn[data-panel="brush"]');
  await page.click('.tw-view-tab[data-view="map"]');
  await page.selectOption("#map-kind", "shaded");
  try {
    await waitStats(page, () => window.__terrane.status().mapW === 2048 && window.__terrane.status().mapBytes === 2048 * 2048 * 4, 60000);
  } catch (e) {}
  await page.waitForTimeout(300);
  const capBefore = await page.evaluate(() => window.__terrane.heightSum());
  const pCap = await page.evaluate(() => window.__terrane.viewportPoint(0.45, 0.5));
  await page.mouse.move(pCap.x, pCap.y);
  await page.mouse.down();
  await page.mouse.up();
  await page.waitForFunction((b) => {
    const s = window.__terrane.status();
    return s.stats.undo >= 3 && Math.abs(window.__terrane.heightSum() - b) > 0.001 && !s.lastError;
  }, capBefore, { timeout: 30000 });
  const afterCapDab = await page.evaluate(() => window.__terrane.heightSum());
  let capped = null;
  try {
    capped = await waitStats(page, () => {
      const s = window.__terrane.status();
      return s.persist.state === "saved" && s.persist.grid && s.persist.grid[0] === 2048 && s.persist.undo === s.stats.undo && s.persist.droppedUndo >= 1;
    }, 120000);
  } catch (e) { capped = await page.evaluate(() => window.__terrane.status()); }
  ok("2048 × 2048 session over the 128 MiB cap drops older undo snapshots and says so",
    capped.persist.state === "saved" && capped.persist.bytes <= 128 * 1024 * 1024 && capped.persist.droppedUndo >= 1 && capped.persist.bytes >= 80 * 1024 * 1024,
    `${Number(capped.persist.bytes).toLocaleString("en-US")} bytes, ${capped.persist.undo} undo kept, ${capped.persist.droppedUndo} oldest undo dropped, encode ${capped.persist.saveMs.toFixed(0)} ms, IndexedDB put ${capped.persist.idbMs.toFixed(0)} ms`);
  await page.reload({ waitUntil: "load" });
  await page.waitForFunction(() => {
    const s = window.__terrane && window.__terrane.status();
    return s && s.ready && s.persist.state === "restored";
  }, null, { timeout: 120000 });
  const restoredCap = await page.evaluate(() => window.__terrane.status());
  const sumCap = await page.evaluate(() => window.__terrane.heightSum());
  ok("2048 × 2048 reload after the cap drop restores the terrain",
    restoredCap.gridW === 2048 && restoredCap.persist.undo === capped.persist.undo && Math.abs(sumCap - afterCapDab) < 1e-2,
    `restored with ${restoredCap.stats.undo} undo in ${restoredCap.persist.restoreMs.toFixed(0)} ms, height sum ${sumCap.toFixed(2)} (was ${afterCapDab.toFixed(2)})`);
  numbers.grid2048 = {
    cells: st2048.cells,
    generateMs: Number(st2048.lastMs.toFixed(1)),
    brushMs: Number(b2048.lastMs.toFixed(1)),
    erodeMs: Number(ero2048.lastMs.toFixed(1)),
    droplets: 2000,
    thermalIterations: 2,
    mapBytes: map2048.mapBytes,
    persistBytes: saved2048.persist.bytes,
    persistKeptUndo: saved2048.persist.undo,
    persistDroppedUndo: saved2048.persist.droppedUndo,
    persistEncodeMs: Number(saved2048.persist.saveMs.toFixed(1)),
    persistIdbPutMs: Number(saved2048.persist.idbMs.toFixed(1)),
    restoreMs: Number(restored2048.persist.restoreMs.toFixed(1)),
    capDropBytes: capped.persist.bytes,
    capDropKeptUndo: capped.persist.undo,
    capDropDroppedUndo: capped.persist.droppedUndo,
    capDropRestoreMs: Number(restoredCap.persist.restoreMs.toFixed(1)),
  };
  await page.click('.tw-view-tab[data-view="terrain"]');
  numbers.desktop = { wasmBytes: st0.wasmBytes, coreVersion: st0.coreVersion, openingGrid: `${st0.gridW}×${st0.gridH}`, cells: st0.cells };
  await dCtx.close();

  // ------------------------------------------------------------------ phone
  section("Phone 390 x 844");
  const pErrors = [];
  const { context: pCtx, page: phone } = await boot(browser, base, { viewport: { width: 390, height: 844 }, deviceScaleFactor: 1 }, pErrors);
  const ps0 = await phone.evaluate(() => window.__terrane.status());
  const pp0 = await phone.evaluate(() => window.__terrane.renderNow());
  const scanP0 = await layoutScan(phone);
  await phone.screenshot({ path: path.join(CHECKS, "phone-dark-390.png"), fullPage: true });
  ok("phone: boots at 390 px with WebGL and a real terrain", ps0.ready && ps0.backend === "WebGL 2" && ps0.cells === 65536 && pp0.mean > 4,
    `${ps0.backend}, ${ps0.gridW}×${ps0.gridH}, mean ${pp0.mean.toFixed(2)}`);
  ok("phone layout: no sideways scroll and no clipped text", scanP0.scrollWidth <= 390 && scanP0.bodyScrollWidth <= 390 && scanP0.bad.length === 0,
    `scrollWidth ${scanP0.scrollWidth}/${scanP0.innerWidth}, issues ${scanP0.bad.length ? scanP0.bad.join(" ; ") : "none"}`);

  // Phone brush edit through real touch-like pointer events on the Map view.
  await phone.click('.tw-rail-btn[data-panel="brush"]');
  await phone.click('.tw-view-tab[data-view="map"]');
  await phone.waitForTimeout(250);
  const phoneBefore = await phone.evaluate(() => window.__terrane.heightSum());
  const qA = await phone.evaluate(() => window.__terrane.viewportPoint(0.42, 0.45));
  const qB = await phone.evaluate(() => window.__terrane.viewportPoint(0.58, 0.55));
  await phone.mouse.move(qA.x, qA.y);
  await phone.mouse.down();
  await phone.mouse.move(qB.x, qB.y, { steps: 4 });
  await phone.mouse.up();
  await phone.waitForTimeout(100);
  const phoneAfter = await phone.evaluate(() => window.__terrane.heightSum());
  const psEdit = await phone.evaluate(() => window.__terrane.status());
  const pu0 = psEdit.stats.undo;
  await phone.click("#btn-undo");
  await phone.waitForFunction((p) => { const st = window.__terrane.status(); return st.stats.undo === p - 1 && !st.busy; }, pu0);
  const phoneUndo = await phone.evaluate(() => window.__terrane.heightSum());
  ok("phone: real brush drag and undo work", Math.abs(phoneAfter - phoneBefore) > 0.01 && psEdit.stats.undo >= 1 && Math.abs(phoneUndo - phoneBefore) < 1e-4,
    `height sum ${phoneBefore.toFixed(2)} → ${phoneAfter.toFixed(2)} → undo ${phoneUndo.toFixed(2)}`);

  await phone.click('.tw-view-tab[data-view="terrain"]');
  await phone.click('.tw-rail-btn[data-panel="generate"]');
  await phone.waitForTimeout(200);
  await setTheme(phone, "light");
  await phone.waitForTimeout(150);
  await phone.screenshot({ path: path.join(CHECKS, "phone-light-390.png"), fullPage: true });
  const scanPLight = await layoutScan(phone);
  ok("phone layout in light theme: still no sideways scroll", scanPLight.scrollWidth <= 390 && scanPLight.bad.length === 0,
    `scrollWidth ${scanPLight.scrollWidth}, issues ${scanPLight.bad.length ? scanPLight.bad.join(" ; ") : "none"}`);
  await setTheme(phone, "dark");
  ok("phone page has no console errors", pErrors.length === 0, pErrors.join(" | ").slice(0, 220));
  await pCtx.close();

  // ------------------------------------------------------------------ WebGL 1
  section("WebGL 1 fallback (?gl=1)");
  const gErrors = [];
  const { context: gCtx, page: gpage } = await boot(browser, base + "?gl=1", { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }, gErrors);
  const gs0 = await gpage.evaluate(() => window.__terrane.status());
  const gp0 = await gpage.evaluate(() => window.__terrane.renderNow());
  await gpage.click('.tw-view-tab[data-view="map"]');
  await gpage.waitForTimeout(250);
  const gpMap = await gpage.evaluate(() => window.__terrane.renderNow());
  await gpage.screenshot({ path: path.join(CHECKS, "desktop-webgl1-1440.png") });
  ok("WebGL 1 fallback renders the 3D terrain and a map", gs0.backend === "WebGL 1" && gs0.ready && gp0.mean > 4 && gpMap.mean > 0.2,
    `${gs0.backend}, terrain mean ${gp0.mean.toFixed(2)}, map mean ${gpMap.mean.toFixed(2)}`);
  await gpage.click('.tw-view-tab[data-view="terrain"]');
  await gpage.waitForTimeout(100);
  ok("WebGL 1 page has no console errors", gErrors.length === 0, gErrors.join(" | ").slice(0, 220));
  await gCtx.close();
  numbers.backend = { webgl2: "ANGLE SwiftShader in this check", webgl1Fallback: true };
} finally {
  await browser.close();
  server.close();
}

const passed = results.filter((r) => r.ok).length;
const report = {
  app: "terrane-web",
  checkedAt: new Date().toISOString(),
  node: process.version,
  platform: `${os.platform()} ${os.arch()}`,
  browser: `chromium ${browser.version()}`,
  passed,
  failed,
  total: results.length,
  results,
  numbers,
};
fs.writeFileSync(path.join(CHECKS, "report.json"), JSON.stringify(report, null, 2) + "\n");
console.log(`\n${passed}/${results.length} checks passed${failed ? `, ${failed} FAILED` : ""}. Report: web/checks/report.json`);
if (failed) process.exitCode = 1;
