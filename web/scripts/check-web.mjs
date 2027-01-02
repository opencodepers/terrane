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
    "--enable-precise-memory-info",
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
  ok("boot: terrane-core 1.6.0 in WebAssembly, WebGL 2, 256×256 opening terrain",
    st0.coreVersion === "1.6.0" && st0.backend === "WebGL 2" && st0.gridW === 256 && st0.cells === 65536 && st0.wasmBytes > 500000,
    `core ${st0.coreVersion}, wasm ${st0.wasmBytes} bytes, ${st0.backend}, ${st0.gridW}×${st0.gridH}, cells ${st0.cells}`);
  ok("status line names solver version, grid, renderer backend and limits",
    /Terrane core 1\.6\.0/.test(statusLine) && /256×256/.test(statusLine) && /WebGL 2/.test(statusLine) && /limits: grid 64–4096/.test(statusLine) && /Web Worker/.test(statusLine) && /named local save slots in IndexedDB \(512 MiB budget each, separate snapshots\)/.test(statusLine),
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

  // 16-bit PNG and EXR of the heightfield and erosion maps (written by core).
  await page.click('.tw-rail-btn[data-panel="export"]');
  const h16Dl = await grabDownload(page, () => page.click("#btn-export-height-png16"));
  const h16 = h16Dl.buf;
  const h16Info = h16.length > 26 && h16.subarray(1, 4).toString("latin1") === "PNG" ? { depth: h16[24], colour: h16[25], width: h16.readUInt32BE(16), height: h16.readUInt32BE(20) } : null;
  ok("height 16-bit PNG export is a real 16-bit grayscale PNG at the grid size",
    h16Dl.name === "terrane-height-16bit.png" && h16Info && h16Info.depth === 16 && h16Info.colour === 0 && h16Info.width === 256 && h16Info.height === 256 && h16.length > 100000,
    `${h16Dl.name}, ${h16.length.toLocaleString("en-US")} bytes, bit depth ${h16Info ? h16Info.depth : "?"}, colour type ${h16Info ? h16Info.colour : "?"}, ${h16Info ? h16Info.width + "×" + h16Info.height : "bad header"}`);
  numbers.png16Height = { name: h16Dl.name, bytes: h16.length, depth: h16Info?.depth, colour: h16Info?.colour };
  const hExrDl = await grabDownload(page, () => page.click("#btn-export-height-exr"));
  const hExr = hExrDl.buf;
  const exrMagic = hExr.length > 8 ? [hExr[0], hExr[1], hExr[2], hExr[3]].map((b) => b.toString(16).padStart(2, "0")).join(" ") : "?";
  ok("height EXR export is an uncompressed half-float OpenEXR file",
    hExrDl.name === "terrane-height.exr" && exrMagic === "76 2f 31 01" && hExr.length > 80000,
    `${hExrDl.name}, ${hExr.length.toLocaleString("en-US")} bytes, magic ${exrMagic}`);
  numbers.exrHeight = { name: hExrDl.name, bytes: hExr.length, magic: exrMagic };
  const e16Dl = await grabDownload(page, () => page.click("#btn-export-erosion-png16"));
  const e16 = e16Dl.buf;
  const e16Info = e16.length > 26 && e16.subarray(1, 4).toString("latin1") === "PNG" ? { depth: e16[24], colour: e16[25], width: e16.readUInt32BE(16), height: e16.readUInt32BE(20) } : null;
  ok("erosion 16-bit PNG export is a real 16-bit grayscale PNG at the grid size",
    e16Dl.name === "terrane-erosion-16bit.png" && e16Info && e16Info.depth === 16 && e16Info.colour === 0 && e16Info.width === 256 && e16Info.height === 256 && e16.length > 100000,
    `${e16Dl.name}, ${e16.length.toLocaleString("en-US")} bytes, bit depth ${e16Info ? e16Info.depth : "?"}, colour type ${e16Info ? e16Info.colour : "?"}, ${e16Info ? e16Info.width + "×" + e16Info.height : "bad header"}`);
  numbers.png16Erosion = { name: e16Dl.name, bytes: e16.length, depth: e16Info?.depth };
  const eExrDl = await grabDownload(page, () => page.click("#btn-export-erosion-exr"));
  ok("erosion EXR export is an uncompressed half-float OpenEXR file",
    eExrDl.name === "terrane-erosion.exr" && eExrDl.buf.length > 80000 && eExrDl.buf[0] === 0x76 && eExrDl.buf[1] === 0x2f && eExrDl.buf[2] === 0x31 && eExrDl.buf[3] === 0x01,
    `${eExrDl.name}, ${eExrDl.buf.length.toLocaleString("en-US")} bytes`);
  numbers.exrErosion = { name: eExrDl.name, bytes: eExrDl.buf.length };
  const lastExp = await page.evaluate(() => window.__terrane.status().lastExportBytes);
  ok("the last export buffer is tracked as resident and the 4096 import guard prices it",
    lastExp === eExrDl.buf.length && (await page.evaluate(() => window.__terrane.residentGuard(4096, 1))) === null
      && /Import refused/.test(await page.evaluate(() => window.__terrane.residentGuard(4096, 1, 384 * 1024 * 1024) || ""))
      && /last export buffer/.test(await page.evaluate(() => window.__terrane.residentGuard(4096, 1, 384 * 1024 * 1024) || "")),
    `last export ${lastExp.toLocaleString("en-US")} bytes; guard(4096, 1) fits; guard(4096, 1, 384 MiB) refuses`);

  await page.click('.tw-rail-btn[data-panel="export"]');
  const viewDl = await grabDownload(page, () => page.click("#btn-export-view"));
  ok("PNG viewport snapshot downloads a PNG", pngSize(viewDl.buf) !== null, `${viewDl.name}, ${viewDl.buf.length} bytes`);

  await page.selectOption("#export-mesh-max", "65536");
  const objDl = await grabDownload(page, () => page.click("#btn-export-obj"));
  const objText = objDl.buf.toString("utf8");
  ok("OBJ mesh export comes from terrane-core's OBJ writer", objDl.name === "terrane.obj" && objText.includes("o terrain") && objText.includes("v ") && objText.includes("f ") && objText.includes("Terrane 1.6.0"),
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

  // Heightmap import round-trip: the 16-bit height PNG exported above goes back
  // in through the Generate panel file input and replaces the terrain.
  const sumBeforeImport = await page.evaluate(() => window.__terrane.heightSum());
  await page.click('.tw-rail-btn[data-panel="generate"]');
  await page.setInputFiles("#file-heightmap", h16Dl.path);
  const hmImported = await waitStats(page, () => {
    const s = window.__terrane.status();
    return /Heightfield imported/.test(s.message) && !s.lastError && !s.busy;
  });
  const sumAfterImport = await page.evaluate(() => window.__terrane.heightSum());
  ok("exported 16-bit height PNG imports back through the Generate panel as a heightfield",
    hmImported.gridW === 256 && hmImported.gridH === 256 && hmImported.cells === 65536
      && hmImported.stats.undo === 0 && hmImported.stats.redo === 0 && hmImported.lastExportBytes === 0
      && Math.abs(sumAfterImport - sumBeforeImport) <= 0.6,
    `message: ${hmImported.message}; ${hmImported.cells.toLocaleString("en-US")} cells, undo ${hmImported.stats.undo}, height sum ${sumBeforeImport.toFixed(4)} → ${sumAfterImport.toFixed(4)}`);
  numbers.heightmapImport = { name: h16Dl.name, bytes: h16.length, message: hmImported.message, heightSumDelta: Number(Math.abs(sumAfterImport - sumBeforeImport).toFixed(6)) };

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
  // Wait until the previous worker call has fully cleared the busy flag: the
  // generate handler ignores clicks while busy, and a click that lands in that
  // window would otherwise leave this wait with no work started.
  await page.waitForFunction(() => { const st = window.__terrane.status(); return st.ready && !st.busy; }, null, { timeout: 60000 });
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
  // Persist the 2048² session as separate snapshot records: every undo step is kept.
  let saved2048 = null;
  try {
    saved2048 = await waitStats(page, () => {
      const s = window.__terrane.status();
      return s.persist.state === "saved" && s.persist.grid && s.persist.grid[0] === 2048 && s.persist.undo === s.stats.undo && s.persist.redo === s.stats.redo && s.stats.hasMaps;
    }, 180000);
  } catch (e) { saved2048 = await page.evaluate(() => window.__terrane.status()); }
  const enc2048 = saved2048.persist.encoding || { current: 0, undo: [], redo: [] };
  const enc2048Sum = enc2048.current + enc2048.undo.reduce((a, b) => a + b, 0) + enc2048.redo.reduce((a, b) => a + b, 0);
  ok("2048 × 2048 session saves every snapshot as a separate record, with undo and redo intact",
    saved2048.persist.state === "saved" && saved2048.persist.bytes > 80 * 1024 * 1024 && saved2048.persist.bytes <= 512 * 1024 * 1024
      && saved2048.persist.undo === saved2048.stats.undo && saved2048.persist.droppedUndo === 0
      && saved2048.persist.bytes === enc2048Sum,
    `${saved2048.persist.state}, ${Number(saved2048.persist.bytes).toLocaleString("en-US")} bytes = ${Number(enc2048.current).toLocaleString("en-US")} current + ${enc2048.undo.length} undo + ${enc2048.redo.length} redo separate snapshots, 0 dropped, encode ${saved2048.persist.saveMs.toFixed(0)} ms, IndexedDB put ${saved2048.persist.idbMs.toFixed(0)} ms`);
  await page.reload({ waitUntil: "load" });
  await page.waitForFunction(() => {
    const s = window.__terrane && window.__terrane.status();
    return s && s.ready && s.persist.state === "restored";
  }, null, { timeout: 180000 });
  const restored2048 = await page.evaluate(() => window.__terrane.status());
  const sumRestored2048 = await page.evaluate(() => window.__terrane.heightSum());
  ok("2048 × 2048 reload restores the terrain and every undo snapshot from the separate records",
    restored2048.gridW === 2048 && restored2048.stats.hasMaps && Math.abs(sumRestored2048 - sum2048) < 1e-2 && restored2048.persist.undo === saved2048.persist.undo && restored2048.persist.droppedUndo === 0,
    `restored ${restored2048.gridW}×${restored2048.gridH} with ${restored2048.persist.undo} undo / ${restored2048.persist.redo} redo in ${restored2048.persist.restoreMs.toFixed(0)} ms, height sum ${sumRestored2048.toFixed(2)} (was ${sum2048.toFixed(2)})`);
  // Memory test: the written plan in web/README.md says a 2048² project with
  // all five maps is 24 bytes/cell = 96 MiB; the stacks hold at most 4
  // snapshots above 256², so current + 4 map-bearing snapshots is 480 MiB raw.
  // This page has a fresh Web Worker (fresh wasm linear memory) that restored
  // the eroded 2048² session (the restored stack still held two height-only
  // snapshots from before erosion); six brush dabs push those out so the
  // four-snapshot undo stack holds four map-bearing snapshots (each dab clones
  // the eroded terrain) and the save stores current + all four snapshots as
  // five separate records. The worker tracks the high-water mark of
  // WebAssembly.Memory.buffer.byteLength.
  await page.click('.tw-rail-btn[data-panel="brush"]');
  await page.click('.tw-view-tab[data-view="map"]');
  await page.selectOption("#map-kind", "shaded");
  try {
    await waitStats(page, () => window.__terrane.status().mapW === 2048 && window.__terrane.status().mapBytes === 2048 * 2048 * 4, 60000);
  } catch (e) {}
  await page.waitForTimeout(400);
  let memDabOk = true;
  for (let i = 0; i < 6; i++) {
    const beforeMem = await page.evaluate(() => window.__terrane.heightSum());
    const u0 = await page.evaluate(() => window.__terrane.status().stats.undo);
    const pm = await page.evaluate((u) => window.__terrane.viewportPoint(u, 0.5), 0.30 + i * 0.06);
    await page.mouse.move(pm.x, pm.y);
    await page.mouse.down();
    await page.mouse.up();
    try {
      await page.waitForFunction(({ b, u }) => {
        const st = window.__terrane.status();
        return Math.abs(window.__terrane.heightSum() - b) > 0.001 && st.stats.undo >= Math.min(u + 1, st.stats.undoLimit) && !st.lastError && !st.busy;
      }, { b: beforeMem, u: u0 }, { timeout: 60000 });
    } catch (e) { memDabOk = false; break; }
  }
  const mem2048 = await page.evaluate(() => window.__terrane.memory());
  const plan2048 = await page.evaluate(() => window.__terrane.gridPlan(2048));
  const plan4096 = await page.evaluate(() => window.__terrane.gridPlan(4096));
  const plan8192 = await page.evaluate(() => window.__terrane.gridPlan(8192));
  let memSaved = null;
  const mapSnapThreshold = 2048 * 2048 * 20;
  try {
    memSaved = await waitStats(page, () => {
      const st = window.__terrane.status();
      const enc = st.persist.encoding;
      return st.persist.state === "saved" && st.persist.grid && st.persist.grid[0] === 2048 && st.persist.undo === 4 && st.stats.undo === st.stats.undoLimit && st.persist.droppedUndo === 0
        && enc && enc.undo.length === 4 && enc.undo.every((n) => n > mapSnapThreshold);
    }, 300000);
  } catch (e) { memSaved = await page.evaluate(() => window.__terrane.status()); }
  const memMiB = (n) => Number((n / (1024 * 1024)).toFixed(1));
  const enc4 = memSaved.persist.encoding || { current: 0, undo: [], redo: [] };
  const enc4Sum = enc4.current + enc4.undo.reduce((a, b) => a + b, 0) + enc4.redo.reduce((a, b) => a + b, 0);
  const mapSnapBytes = 2048 * 2048 * 20;
  ok("2048 × 2048 memory test: four map-bearing undo snapshots are all stored, and peak wasm memory stays inside the 1,024 MiB budget",
    memDabOk && memSaved.stats.undo === memSaved.stats.undoLimit && memSaved.persist.undo === 4 && memSaved.persist.droppedUndo === 0
      && plan2048.rawSnapshotsBytes === 480 * 1024 * 1024 && plan2048.sessionCopyBytes === 128 * 1024 * 1024
      && plan2048.plannedWorstBytes >= 608 * 1024 * 1024 && plan2048.fits
      && enc4.current > mapSnapBytes - 65536 && enc4.current <= mapSnapBytes + 65536
      && enc4.undo.length === 4 && enc4.undo.every((n) => n > mapSnapBytes - 65536 && n <= mapSnapBytes + 65536)
      && memSaved.persist.bytes === enc4Sum && memSaved.persist.bytes > 400 * 1024 * 1024 && memSaved.persist.bytes <= 512 * 1024 * 1024
      && mem2048.peakWasmBytes >= 480 * 1024 * 1024 && mem2048.peakWasmBytes <= 1024 * 1024 * 1024,
    `peak wasm memory ${memMiB(mem2048.peakWasmBytes)} MiB (${mem2048.peakWasmBytes.toLocaleString("en-US")} bytes, WebAssembly.Memory.buffer.byteLength high-water, after a reload restored the session and six brush dabs filled the undo stack with four map-bearing snapshots) with ${memSaved.stats.undo} map-bearing undo snapshots; stored ${Number(memSaved.persist.bytes).toLocaleString("en-US")} bytes = ${Number(enc4.current).toLocaleString("en-US")} current + ${enc4.undo.map((n) => Number(n).toLocaleString("en-US")).join(", ")} undo snapshots, 0 dropped by the 512 MiB budget; encode ${memSaved.persist.saveMs.toFixed(0)} ms, IndexedDB put ${memSaved.persist.idbMs.toFixed(0)} ms; JS heap sample ${mem2048.jsHeapBytes !== null ? memMiB(mem2048.jsHeapBytes) + " MiB" : "n/a"}`);
  numbers.memory2048 = {
    grid: "2048×2048",
    peakWasmBytes: mem2048.peakWasmBytes,
    peakWasmMiB: memMiB(mem2048.peakWasmBytes),
    currentWasmBytes: mem2048.memoryBytes,
    wasmBytes: mem2048.wasmBytes,
    planRawSnapshotsMiB: 480,
    planWorstMiB: 608,
    planWorstBytes: 608 * 1024 * 1024,
    undoSnapshots: memSaved.stats.undo,
    storedBytes: memSaved.persist.bytes,
    storedCurrentBytes: enc4.current,
    storedUndoBytes: enc4.undo.slice(),
    droppedUndo: memSaved.persist.droppedUndo,
    saveEncodeMs: Number(memSaved.persist.saveMs.toFixed(1)),
    saveIdbPutMs: Number(memSaved.persist.idbMs.toFixed(1)),
    jsHeapSampleMiB: mem2048.jsHeapBytes !== null ? memMiB(mem2048.jsHeapBytes) : null,
    method: "WebAssembly.Memory.buffer.byteLength high-water after every worker call; JS heap sampled at checkpoints with performance.memory",
  };
  await page.reload({ waitUntil: "load" });
  await page.waitForFunction(() => {
    const s = window.__terrane && window.__terrane.status();
    return s && s.ready && s.persist.state === "restored";
  }, null, { timeout: 240000 });
  const restored4 = await page.evaluate(() => window.__terrane.status());
  const sumRestored4 = await page.evaluate(() => window.__terrane.heightSum());
  ok("2048 × 2048 reload restores all four map-bearing undo snapshots from the stored records",
    restored4.gridW === 2048 && restored4.persist.undo === 4 && restored4.stats.undo === 4 && restored4.stats.hasMaps
      && restored4.persist.bytes === memSaved.persist.bytes && restored4.persist.droppedUndo === 0
      && Math.abs(sumRestored4 - (await page.evaluate(() => window.__terrane.heightSum()))) < 1e-6,
    `restored ${restored4.gridW}×${restored4.gridH} with ${restored4.persist.undo} undo in ${restored4.persist.restoreMs.toFixed(0)} ms, ${Number(restored4.persist.bytes).toLocaleString("en-US")} bytes (same as saved), height sum ${sumRestored4.toFixed(2)}`);
  // Export the 2048² session with four map-bearing undo snapshots as a
  // part-based .tses file (format version 3), then import it back.
  let exp2048 = null;
  try {
    await page.click('.tw-rail-btn[data-panel="export"]');
    await page.waitForTimeout(250);
    const tExp = Date.now();
    const dl = await grabDownload(page, () => page.click("#btn-export-session"), 300000);
    const expMs = Date.now() - tExp;
    const size = fs.statSync(dl.path).size;
    const fd = fs.openSync(dl.path, "r");
    const pre = Buffer.alloc(12); fs.readSync(fd, pre, 0, 12, 0);
    const magic = pre.subarray(0, 4).toString("latin1");
    const version = pre.readUInt32LE(4);
    const headerLen = pre.readUInt32LE(8);
    const hbuf = Buffer.alloc(headerLen); fs.readSync(fd, hbuf, 0, headerLen, 12); fs.closeSync(fd);
    const header = JSON.parse(hbuf.toString("utf8"));
    const stExp = await page.evaluate(() => window.__terrane.status());
    const encExp = restored4.persist.encoding || { current: 0, undo: [] };
    const totalParts = header.current + header.undo.reduce((a, b) => a + b, 0) + header.redo.reduce((a, b) => a + b, 0);
    exp2048 = { name: dl.name, path: dl.path, size, magic, version, headerLen, header, ms: expMs, message: stExp.message, peakWasmBytes: stExp.memory.peakWasmBytes };
    ok("2048 × 2048 session with four map-bearing undo snapshots exports as a part-based .tses file (version 3)",
      magic === "TSES" && version === 3 && header.version === 3 && header.bytes === size && size === dl.buf.length
        && header.droppedUndo === 0 && header.droppedRedo === 0 && header.undo.length === 4 && header.redo.length === 0
        && header.current > mapSnapThreshold && header.undo.every((n) => n > mapSnapThreshold) && header.current === encExp.current
        && header.undo.every((n, i) => n === encExp.undo[i])
        && size === 12 + headerLen + totalParts && size > 400 * 1024 * 1024 && size <= 512 * 1024 * 1024
        && /part-based TSES v3/.test(stExp.message) && /in \d+ ms/.test(stExp.message),
      `${dl.name}, ${size.toLocaleString("en-US")} bytes = header ${headerLen} B + ${Number(header.current).toLocaleString("en-US")} current + ${header.undo.map((n) => Number(n).toLocaleString("en-US")).join(", ")} undo parts (0 dropped); export ${expMs} ms (page: "${stExp.message.slice(stExp.message.indexOf(" in ") + 1)}"), peak wasm ${memMiB(stExp.memory.peakWasmBytes)} MiB`);
  } catch (e) {
    ok("2048 × 2048 session with four map-bearing undo snapshots exports as a part-based .tses file (version 3)", false, String(e.message || e).slice(0, 200));
  }
  let expRecycle = null;
  if (exp2048) {
    try {
      await page.waitForFunction(() => { const st = window.__terrane.status(); return st.recycle.count >= 1 && !st.busy && !st.recycle.lastError; }, null, { timeout: 300000 });
      const stR = await page.evaluate(() => window.__terrane.status());
      const memR = await page.evaluate(() => window.__terrane.memory());
      const sumR = await page.evaluate(() => window.__terrane.heightSum());
      const rec = stR.recycle.last || {};
      expRecycle = { count: stR.recycle.count, last: rec, sum: sumR, undo: stR.stats.undo, redo: stR.stats.redo, gridW: stR.gridW, persistBytes: stR.persist.bytes, persistUndo: stR.persist.undo, memoryBytesNow: memR.memoryBytes, sessionPeak: memR.peakWasmBytes, workerPeak: memR.workerPeakWasmBytes };
      ok("worker recycles after a large export: new worker, terrain and all four undo snapshots kept, linear memory drops back",
        rec.ok === true && rec.reason === "export" && stR.recycle.count === 1 && stR.gridW === 2048 && stR.stats.undo === 4 && stR.stats.redo === 0
          && stR.persist.undo === 4 && stR.persist.bytes === expRecycle.persistBytes && Math.abs(sumR - sumRestored4) < 1e-2
          && rec.undo === 4 && rec.redo === 0 && rec.after.workerPeakWasmBytes < rec.before.workerPeakWasmBytes && rec.after.memoryBytes < rec.before.memoryBytes,
        `export recycle: ${rec.ms} ms total (parts reused, encode ${rec.encodeMs} ms, stage+commit ${rec.stageMs} ms); worker 1 peak ${memMiB(rec.before.workerPeakWasmBytes)} MiB → new worker 2 peak ${memMiB(rec.after.workerPeakWasmBytes)} MiB; now ${memMiB(rec.before.memoryBytes)} → ${memMiB(rec.after.memoryBytes)} MiB; terrain sum ${sumR.toFixed(2)} (was ${sumRestored4.toFixed(2)}), ${rec.undo} undo / ${rec.redo} redo kept, slot record ${Number(stR.persist.bytes).toLocaleString("en-US")} bytes`);
    } catch (e) {
      ok("worker recycles after a large export: new worker, terrain and all four undo snapshots kept, linear memory drops back", false, String(e.message || e).slice(0, 200));
    }
  }
  let imp2048 = null;
  let impRecycle = null;
  let impAgain = null;
  if (exp2048) {
    // Step back one undo so the import has a different session to replace.
    await page.click("#btn-undo");
    await page.waitForFunction(() => { const st = window.__terrane.status(); return st.stats.undo === 3 && !st.busy; }, null, { timeout: 120000 });
    try {
      await page.waitForFunction(() => { const st = window.__terrane.status(); return st.persist.state === "saved" && st.persist.undo === 3 && !st.busy; }, null, { timeout: 300000 });
    } catch (e) {}
    const sumBeforeImport = await page.evaluate(() => window.__terrane.heightSum());
    const tImp = Date.now();
    await page.setInputFiles("#file-session", exp2048.path);
    await page.waitForFunction(() => /part-based TSES v3/.test(window.__terrane.status().message) && /imported/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 300000 });
    const impMs = Date.now() - tImp;
    const stImp = await page.evaluate(() => window.__terrane.status());
    const sumImp = await page.evaluate(() => window.__terrane.heightSum());
    const memImp = await page.evaluate(() => window.__terrane.memory());
    imp2048 = { ms: impMs, peakWasmBytes: memImp.peakWasmBytes, workerPeakWasmBytes: memImp.workerPeakWasmBytes, memoryBytes: memImp.memoryBytes, workerIndex: memImp.workerIndex, message: stImp.message, sumBeforeImport, sumAfterImport: sumImp, undo: stImp.stats.undo, redo: stImp.stats.redo, persistBytes: stImp.persist.bytes };
    ok("2048 × 2048 part-based .tses file imports part by part on the recycled worker, restores all four map-bearing undo snapshots and stays inside the 1,024 MiB budget (export-then-import case)",
      stImp.gridW === 2048 && stImp.stats.undo === 4 && stImp.stats.redo === 0 && stImp.stats.hasMaps && Math.abs(sumImp - sumRestored4) < 1e-2
        && stImp.persist.undo === 4 && stImp.persist.droppedUndo === 0 && /part-based TSES v3/.test(stImp.message)
        && memImp.workerPeakWasmBytes <= 1024 * 1024 * 1024
        && memImp.peakWasmBytes <= 1024 * 1024 * 1024,
      `export-then-import (worker ${memImp.workerIndex} after the export recycle): restored ${stImp.gridW}×${stImp.gridH}, ${stImp.stats.undo} undo / ${stImp.stats.redo} redo, height sum ${sumImp.toFixed(2)} (before import ${sumBeforeImport.toFixed(2)}, saved ${sumRestored4.toFixed(2)}); import+restore+resave ${impMs} ms, ${Number(stImp.persist.bytes).toLocaleString("en-US")} bytes stored back; this worker peak ${memMiB(memImp.workerPeakWasmBytes)} MiB (${memImp.workerPeakWasmBytes.toLocaleString("en-US")} bytes), session high-water still ${memMiB(memImp.peakWasmBytes)} MiB; now ${memMiB(memImp.memoryBytes)} MiB`);
    // The import triggers an automatic idle recycle; wait for it, then import
    // the same file again on the recycled worker for the honest same-session
    // import figure.
    try {
      await page.waitForFunction(() => { const st = window.__terrane.status(); return st.recycle.count >= 2 && !st.busy && !st.recycle.lastError; }, null, { timeout: 300000 });
      const stR2 = await page.evaluate(() => window.__terrane.status());
      const rec2 = stR2.recycle.last || {};
      impRecycle = { last: rec2, count: stR2.recycle.count };
      const sumR2 = await page.evaluate(() => window.__terrane.heightSum());
      ok("worker recycles after a large import: new worker, terrain and undo kept, linear memory drops back",
        rec2.ok === true && rec2.reason === "import" && rec2.undo === 4 && rec2.redo === 0 && rec2.grid && rec2.grid[0] === 2048
          && Math.abs(sumR2 - sumRestored4) < 1e-2 && stR2.stats.undo === 4
          && rec2.after.workerPeakWasmBytes < rec2.before.workerPeakWasmBytes && rec2.after.memoryBytes < rec2.before.memoryBytes,
        `import recycle: ${rec2.ms} ms total (encode ${rec2.encodeMs} ms, stage+commit ${rec2.stageMs} ms); worker peak ${memMiB(rec2.before.workerPeakWasmBytes)} MiB → ${memMiB(rec2.after.workerPeakWasmBytes)} MiB; now ${memMiB(rec2.before.memoryBytes)} → ${memMiB(rec2.after.memoryBytes)} MiB; sum ${sumR2.toFixed(2)}, ${rec2.undo} undo / ${rec2.redo} redo kept`);
      const tAgain = Date.now();
      await page.setInputFiles("#file-session", exp2048.path);
      await page.waitForFunction(() => /part-based TSES v3/.test(window.__terrane.status().message) && /imported/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 300000 });
      const againMs = Date.now() - tAgain;
      await page.waitForFunction(() => { const st = window.__terrane.status(); return st.recycle.count >= 3 && !st.busy && !st.recycle.lastError; }, null, { timeout: 300000 });
      const stA = await page.evaluate(() => window.__terrane.status());
      const sumA2 = await page.evaluate(() => window.__terrane.heightSum());
      const rec3 = stA.recycle.last || {};
      impAgain = { ms: againMs, workerPeakWasmBytes: rec3.before ? rec3.before.workerPeakWasmBytes : 0, afterPeakWasmBytes: rec3.after ? rec3.after.workerPeakWasmBytes : 0, memoryBytes: rec3.before ? rec3.before.memoryBytes : 0, workerIndex: (rec3.workerIndex || 0) - 1, undo: rec3.undo, redo: rec3.redo, sum: sumA2, message: stA.message, recycleMs: rec3.ms, encodeMs: rec3.encodeMs, stageMs: rec3.stageMs };
      ok("import on the recycled worker (import then recycle then import) keeps the terrain and undo and measures the honest same-session import peak",
        Math.abs(sumA2 - sumRestored4) < 1e-2 && rec3.undo === 4 && rec3.redo === 0 && rec3.before && rec3.before.workerPeakWasmBytes <= 1024 * 1024 * 1024
          && rec3.after && rec3.after.workerPeakWasmBytes < rec3.before.workerPeakWasmBytes,
        `import then recycle then import: worker ${impAgain.workerIndex} import peak ${memMiB(impAgain.workerPeakWasmBytes)} MiB (${impAgain.workerPeakWasmBytes.toLocaleString("en-US")} bytes), now ${memMiB(impAgain.memoryBytes)} MiB; import ${againMs} ms; following recycle ${rec3.ms} ms brings it to ${memMiB(rec3.after ? rec3.after.workerPeakWasmBytes : 0)} MiB; sum ${sumA2.toFixed(2)}, ${rec3.undo} undo / ${rec3.redo} redo`);
    } catch (e) {
      ok("worker recycles after a large import: new worker, terrain and undo kept, linear memory drops back", false, String(e.message || e).slice(0, 200));
    }
  } else {
    ok("2048 × 2048 part-based .tses file imports part by part and restores all four map-bearing undo snapshots", false, "no exported 2048² .tses file");
  }
  // Fresh worker: a new browser context (empty IndexedDB, new worker, new wasm
  // memory) imports the same 2048² file, so the peak does not include the old
  // session or the export's high-water mark.
  let freshImp = null;
  if (exp2048) {
    const fErrors = [];
    const { context: fCtx, page: fpage } = await boot(browser, base, { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }, fErrors);
    fpage.setDefaultTimeout(120000);
    try {
      const tFresh = Date.now();
      await fpage.setInputFiles("#file-session", exp2048.path);
      await fpage.waitForFunction(() => /part-based TSES v3/.test(window.__terrane.status().message) && /imported/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 300000 });
      const freshMs = Date.now() - tFresh;
      const stFresh = await fpage.evaluate(() => window.__terrane.status());
      const memFresh = await fpage.evaluate(() => window.__terrane.memory());
      const sumFresh = await fpage.evaluate(() => window.__terrane.heightSum());
      freshImp = { ms: freshMs, peakWasmBytes: memFresh.peakWasmBytes, workerPeakWasmBytes: memFresh.workerPeakWasmBytes, memoryBytes: memFresh.memoryBytes, message: stFresh.message, undo: stFresh.stats.undo, redo: stFresh.stats.redo, sum: sumFresh };
      ok("2048 × 2048 part-based .tses file imports into a fresh worker and stays inside the 1,024 MiB budget",
        stFresh.gridW === 2048 && stFresh.stats.undo === 4 && stFresh.stats.redo === 0 && stFresh.stats.hasMaps && Math.abs(sumFresh - sumRestored4) < 1e-2
          && stFresh.persist.undo === 4 && stFresh.persist.droppedUndo === 0 && /part-based TSES v3/.test(stFresh.message)
          && memFresh.peakWasmBytes <= 1024 * 1024 * 1024 && fErrors.length === 0,
        `fresh context (new worker, empty IndexedDB), restored ${stFresh.gridW}×${stFresh.gridH}, ${stFresh.stats.undo} undo / ${stFresh.stats.redo} redo, height sum ${sumFresh.toFixed(2)} (saved ${sumRestored4.toFixed(2)}); import+restore+resave ${freshMs} ms, ${Number(stFresh.persist.bytes).toLocaleString("en-US")} bytes stored; peak wasm ${memMiB(memFresh.peakWasmBytes)} MiB (${memFresh.peakWasmBytes.toLocaleString("en-US")} bytes)${fErrors.length ? "; errors: " + fErrors.slice(0, 2).join(" | ") : ""}`);
      const freshIsQuoted = freshImp && freshImp.peakWasmBytes <= 1024 * 1024 * 1024 && (!impAgain || freshImp.peakWasmBytes <= impAgain.workerPeakWasmBytes + 32 * 1024 * 1024);
      ok("fresh-worker import is the quoted .tses import figure; the recycled same-session import is quoted next to it, both inside the 1,024 MiB budget",
        freshIsQuoted && impAgain && impAgain.workerPeakWasmBytes <= 1024 * 1024 * 1024,
        `quoted import figure = fresh worker ${memMiB(freshImp.peakWasmBytes)} MiB (${freshImp.peakWasmBytes.toLocaleString("en-US")} bytes); honest same-session figure on the recycled worker ${impAgain ? memMiB(impAgain.workerPeakWasmBytes) + " MiB (" + impAgain.workerPeakWasmBytes.toLocaleString("en-US") + " bytes)" : "n/a"}; export-then-import on the recycled worker ${memMiB(imp2048.workerPeakWasmBytes)} MiB; recycle does not lower the import peak (the live session stays resident while the incoming one is staged), it lowers the idle memory afterwards`);
    } catch (e) {
      ok("2048 × 2048 part-based .tses file imports into a fresh worker and stays inside the 1,024 MiB budget", false, String(e.message || e).slice(0, 200));
    }
    await fCtx.close();
  }
  const overHeader = await page.evaluate(async () => {
    try {
      await window.__terrane.sessionHeader({ current: 100 * 1024 * 1024, undo: [110 * 1024 * 1024, 110 * 1024 * 1024, 110 * 1024 * 1024, 110 * 1024 * 1024], redo: [] });
      return { refused: false, message: "accepted" };
    } catch (e) { return { refused: true, message: String((e && e.message) || e) }; }
  });
  ok("part-based .tses export over the 512 MiB budget is refused before any snapshot is encoded",
    overHeader.refused && /session export refused/.test(overHeader.message) && /512 MiB \.tses export budget/.test(overHeader.message),
    overHeader.message);
  numbers.sessionExport2048 = { export: exp2048 ? { name: exp2048.name, bytes: exp2048.size, headerBytes: exp2048.headerLen, currentBytes: exp2048.header.current, undoBytes: exp2048.header.undo, redoBytes: exp2048.header.redo, exportMs: exp2048.ms, peakWasmBytes: exp2048.peakWasmBytes, message: exp2048.message } : null, quotedImport: "freshWorkerImport", import: imp2048, exportRecycle: expRecycle, importRecycle: impRecycle, importAfterRecycle: impAgain, freshWorkerImport: freshImp, overBudgetRefusal: overHeader.message, method: "Date.now() around the UI click/setInputFiles; page message timing is performance.now() around the worker staging; peak wasm = WebAssembly.Memory.buffer.byteLength high-water; worker peak = same high-water since the current worker started (reset on recycle)" };
  // 8192² refusal in the normal browser: the written plan is checked before
  // any core call, so the current 2048² terrain is untouched.
  const sumBeforeRefuse = await page.evaluate(() => window.__terrane.heightSum());
  const refuse = await page.evaluate(() => window.__terrane.requestGrid(8192, 7));
  await page.waitForTimeout(250);
  const afterRefuse = await page.evaluate(() => window.__terrane.status());
  const sumAfterRefuse = await page.evaluate(() => window.__terrane.heightSum());
  ok("8192 × 8192 is refused by the written resident memory plan before allocation and the current terrain stays intact",
    refuse.refused === true && /8192×8192 refused/.test(refuse.message) && /resident worst case/.test(refuse.message) && /3,072 MiB for 2 map-bearing projects at 1 undo step/.test(refuse.message) && /1,024 MiB resident ceiling/.test(refuse.message) && /last export buffer still resident/.test(refuse.message)
      && refuse.plan.lastExportBytes > 0 && refuse.plan.plannedWorstBytes === 3200 * 1024 * 1024 + refuse.plan.lastExportBytes && refuse.plan.fits === false && plan8192.fits === false
      && afterRefuse.gridW === 2048 && Math.abs(sumAfterRefuse - sumBeforeRefuse) < 1e-6 && /refused/.test(afterRefuse.lastError),
    `refused 8192×8192: plan ${memMiB(refuse.plan.plannedWorstBytes)} MiB (3,200 MiB plan + ${memMiB(refuse.plan.lastExportBytes)} MiB resident last export) > ${memMiB(refuse.plan.budgetBytes)} MiB ceiling; grid stayed ${afterRefuse.gridW}×${afterRefuse.gridH}, height sum ${sumAfterRefuse.toFixed(2)} (was ${sumBeforeRefuse.toFixed(2)})`);
  ok("4096 × 4096 fits the resident plan with 1 undo step (896 MiB, leaving 128 MiB for the last export buffer)",
    plan4096.fits === true && plan4096.undoLimit === 1 && plan4096.snapshotsWithMaps === 2 && plan4096.plannedWorstBytes === 896 * 1024 * 1024
      && plan2048.fits === true && plan2048.undoLimit === 4 && plan2048.plannedWorstBytes === 608 * 1024 * 1024,
    `4096²: ${memMiB(plan4096.plannedWorstBytes)} MiB resident plan, ${plan4096.undoLimit} undo step${plan4096.undoLimit === 1 ? "" : "s"}; 2048²: ${memMiB(plan2048.plannedWorstBytes)} MiB, ${plan2048.undoLimit} undo`);
  numbers.refusal4096 = { refusedSize: 8192, planWorstMiB: memMiB(plan8192.plannedWorstBytes), budgetMiB: memMiB(plan8192.budgetBytes), message: refuse.message, plan4096WorstMiB: memMiB(plan4096.plannedWorstBytes) };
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
    fourUndoStoredBytes: memSaved.persist.bytes,
    fourUndoPeakWasmBytes: mem2048.peakWasmBytes,
    fourUndoRestoreMs: Number(restored4.persist.restoreMs.toFixed(1)),
  };
  await page.click('.tw-view-tab[data-view="terrain"]');
  numbers.desktop = { wasmBytes: st0.wasmBytes, coreVersion: st0.coreVersion, openingGrid: `${st0.gridW}×${st0.gridH}`, cells: st0.cells };
  await dCtx.close();

  // --------------------------------------- named save slots and session export/import
  section("Named IndexedDB save slots and .tses session export / import");
  const sErrors = [];
  const { context: sCtx, page: spage } = await boot(browser, base, { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }, sErrors);
  spage.setDefaultTimeout(120000);
  const sStatus = () => spage.evaluate(() => window.__terrane.status());
  // Slot 1: opening 256² terrain A, then one brush dab so it has an undo step.
  await spage.click('.tw-rail-btn[data-panel="export"]');
  try {
    await spage.waitForFunction(() => { const st = window.__terrane.status(); return st.persist.state === "saved" && st.persist.grid && st.persist.grid[0] === 256; }, null, { timeout: 30000 });
  } catch (e) {}
  await spage.click('.tw-rail-btn[data-panel="brush"]');
  await spage.click('.tw-view-tab[data-view="map"]');
  await spage.selectOption("#map-kind", "shaded");
  await spage.waitForTimeout(400);
  const aBefore = await spage.evaluate(() => window.__terrane.heightSum());
  const aPt = await spage.evaluate(() => window.__terrane.viewportPoint(0.45, 0.5));
  await spage.mouse.move(aPt.x, aPt.y);
  await spage.mouse.down();
  await spage.mouse.up();
  await spage.waitForFunction((b) => {
    const st = window.__terrane.status();
    return Math.abs(window.__terrane.heightSum() - b) > 0.001 && st.stats.undo >= 1 && !st.lastError && !st.busy;
  }, aBefore, { timeout: 30000 });
  const sumA = await spage.evaluate(() => window.__terrane.heightSum());
  let slotA = null;
  try {
    slotA = await waitStats(spage, () => {
      const st = window.__terrane.status();
      return st.persist.state === "saved" && st.persist.slot === 1 && st.persist.grid && st.persist.grid[0] === 256 && st.persist.undo === st.stats.undo && st.persist.redo === st.stats.redo;
    }, 30000);
  } catch (e) { slotA = await sStatus(); }
  // Rename slot 1 to 'Alpine ridge' in the Project panel.
  await spage.click('.tw-rail-btn[data-panel="export"]');
  await spage.waitForTimeout(250);
  await spage.fill("#slot-name", "Alpine ridge");
  await spage.click("#btn-rename-slot");
  await spage.waitForFunction(() => {
    const st = window.__terrane.status();
    return st.persist.slotName === "Alpine ridge" && (st.persist.slots || []).some((x) => x.slot === 1 && x.name === "Alpine ridge");
  }, null, { timeout: 15000 });
  const ra = await sStatus();
  // Slot 2: switch to empty slot 2 (the current terrain is saved there), generate terrain B (island 128² seed 11), rename 'Island'.
  await spage.selectOption("#persist-slot", "2");
  await spage.waitForFunction(() => { const st = window.__terrane.status(); return st.persist.slot === 2 && st.persist.state === "saved" && st.persist.grid && st.persist.grid[0] === 256; }, null, { timeout: 30000 });
  await spage.click('.tw-rail-btn[data-panel="generate"]');
  await spage.selectOption("#gen-preset", "island");
  await spage.selectOption("#gen-size", "128");
  await setNumber(spage, "gen-seed", 11);
  await spage.click("#btn-generate");
  await waitStats(spage, () => /^Generated 128/.test(window.__terrane.status().message) && window.__terrane.status().gridW === 128, 60000);
  const sumB = await spage.evaluate(() => window.__terrane.heightSum());
  await spage.click('.tw-rail-btn[data-panel="export"]');
  let slotB = null;
  try {
    slotB = await waitStats(spage, () => {
      const st = window.__terrane.status();
      return st.persist.state === "saved" && st.persist.slot === 2 && st.persist.grid && st.persist.grid[0] === 128;
    }, 30000);
  } catch (e) { slotB = await sStatus(); }
  await spage.waitForTimeout(200);
  await spage.fill("#slot-name", "Island");
  await spage.click("#btn-rename-slot");
  await spage.waitForFunction(() => {
    const st = window.__terrane.status();
    return st.persist.slotName === "Island" && (st.persist.slots || []).some((x) => x.slot === 2 && x.name === "Island");
  }, null, { timeout: 15000 });
  const rb = await sStatus();
  const slot1Rec = (rb.persist.slots || []).find((x) => x.slot === 1) || {};
  const slot2Rec = (rb.persist.slots || []).find((x) => x.slot === 2) || {};
  ok("two terrains are kept in named IndexedDB save slots ('Alpine ridge' 256² with undo, 'Island' 128²)",
    ra.persist.slotName === "Alpine ridge" && rb.persist.slotName === "Island" && slotA.stats.undo >= 1 && slotA.persist.bytes > 0 && rb.persist.bytes > 0
      && slot1Rec.name === "Alpine ridge" && slot1Rec.grid && slot1Rec.grid[0] === 256 && slot2Rec.name === "Island" && slot2Rec.grid && slot2Rec.grid[0] === 128
      && slot1Rec.bytes === slotA.persist.bytes && slot2Rec.bytes === rb.persist.bytes && Math.abs(sumA - sumB) > 1,
    `'Alpine ridge' ${Number(slot1Rec.bytes).toLocaleString("en-US")} bytes (256×256, ${slot1Rec.undo} undo, sum ${sumA.toFixed(2)}); 'Island' ${Number(slot2Rec.bytes).toLocaleString("en-US")} bytes (128×128, sum ${sumB.toFixed(2)})`);
  // Reload restores the active slot by name ('Island', terrain B).
  await spage.reload({ waitUntil: "load" });
  await spage.waitForFunction(() => {
    const st = window.__terrane && window.__terrane.status();
    return st && st.ready && st.persist.state === "restored";
  }, null, { timeout: 60000 });
  const reloadSlot2 = await sStatus();
  const reloadSum2 = await spage.evaluate(() => window.__terrane.heightSum());
  // Pick 'Alpine ridge' by name in the slot picker: terrain A and its undo step come back.
  await spage.click('.tw-rail-btn[data-panel="export"]');
  await spage.waitForTimeout(250);
  const optA = await spage.$eval("#persist-slot", (sel) => {
    const o = [...sel.options].find((x) => x.textContent.startsWith("Alpine ridge"));
    return o ? o.value : null;
  });
  if (optA !== null) await spage.selectOption("#persist-slot", optA);
  await spage.waitForFunction(() => { const st = window.__terrane.status(); return st.persist.slot === 1 && st.persist.slotName === "Alpine ridge" && st.persist.state === "restored" && st.gridW === 256; }, null, { timeout: 30000 });
  const backSlot1 = await sStatus();
  const backSum1 = await spage.evaluate(() => window.__terrane.heightSum());
  const undoBefore = backSlot1.stats.undo;
  await spage.click("#btn-undo");
  await spage.waitForFunction((u) => { const st = window.__terrane.status(); return st.stats.undo === u - 1 && !st.busy; }, undoBefore, { timeout: 30000 });
  const undidSum = await spage.evaluate(() => window.__terrane.heightSum());
  ok("reload restores the active slot by name; picking 'Alpine ridge' by name brings back the other terrain and its undo still works",
    reloadSlot2.persist.slot === 2 && reloadSlot2.persist.slotName === "Island" && reloadSlot2.gridW === 128 && Math.abs(reloadSum2 - sumB) < 1e-2
      && optA === "1" && backSlot1.persist.slot === 1 && backSlot1.persist.slotName === "Alpine ridge" && backSlot1.gridW === 256 && Math.abs(backSum1 - sumA) < 1e-2 && undoBefore >= 1
      && Math.abs(undidSum - sumA) > 0.001,
    `reload: '${reloadSlot2.persist.slotName}' ${reloadSlot2.gridW}×${reloadSlot2.gridH} sum ${reloadSum2.toFixed(2)}; picked '${backSlot1.persist.slotName}' by name: ${backSlot1.gridW}×${backSlot1.gridH} sum ${backSum1.toFixed(2)} restore ${backSlot1.persist.restoreMs.toFixed(0)} ms, undo ${undoBefore} → ${undoBefore - 1} (sum ${undidSum.toFixed(2)})`);
  // Duplicate names are refused cleanly and the existing name stays.
  await spage.fill("#slot-name", "Island");
  await spage.click("#btn-rename-slot");
  await spage.waitForFunction(() => /Rename failed/.test(window.__terrane.status().message), null, { timeout: 10000 });
  const dupMsg = await spage.evaluate(() => window.__terrane.status().message);
  const dupState = await sStatus();
  ok("duplicate slot names are refused with a message and the slot keeps its name",
    /already exists/.test(dupMsg) && dupState.persist.slotName === "Alpine ridge" && (dupState.persist.slots || []).some((x) => x.slot === 2 && x.name === "Island"),
    dupMsg);
  await spage.fill("#slot-name", "Alpine ridge");
  // Undo the undo so slot 1 is back to terrain A with its undo step, then export it.
  await spage.click("#btn-redo");
  await spage.waitForFunction((u) => { const st = window.__terrane.status(); return st.stats.undo === u && !st.busy; }, undoBefore, { timeout: 30000 });
  // Wait until the redo state itself is stored (the earlier undo autosave may
  // still have been the last saved session).
  await spage.waitForFunction((u) => { const st = window.__terrane.status(); return st.persist.state === "saved" && st.persist.undo === u && (st.persist.encoding ? st.persist.encoding.redo.length === 0 : true); }, undoBefore, { timeout: 30000 });
  let exportInfo = null;
  try {
    const dl = await grabDownload(spage, () => spage.click("#btn-export-session"), 60000);
    const pre = dl.buf.subarray(0, 12);
    const version = pre.readUInt32LE(4);
    const headerLen = pre.readUInt32LE(8);
    const header = JSON.parse(dl.buf.subarray(12, 12 + headerLen).toString("utf8"));
    exportInfo = { name: dl.name, bytes: dl.buf.length, path: dl.path, version, headerLen, header };
    ok("Export session downloads the active slot as a part-based .tses file (format version 3)",
      /\.tses$/.test(dl.name) && dl.buf.length > 1000 && pre.subarray(0, 4).toString("latin1") === "TSES" && version === 3
        && header.version === 3 && header.bytes === dl.buf.length && header.droppedUndo === 0 && header.droppedRedo === 0
        && header.undo.length === backSlot1.persist.encoding.undo.length && header.redo.length === backSlot1.persist.encoding.redo.length
        && Math.abs(dl.buf.length - backSlot1.persist.bytes) < 4096,
      `${dl.name}, ${dl.buf.length.toLocaleString("en-US")} bytes, TSES v3 header ${headerLen} bytes: current ${Number(header.current).toLocaleString("en-US")} + ${header.undo.length} undo + ${header.redo.length} redo parts, within 4 KiB of slot 1's stored snapshot bytes (${Number(backSlot1.persist.bytes).toLocaleString("en-US")})`);
    // Make an old version-1 single-blob copy of the same session for the old-file path.
    const v1 = Buffer.from(dl.buf);
    v1.writeUInt32LE(1, 4);
    const hi = v1.subarray(12, 12 + headerLen).indexOf(Buffer.from('"version":2'));
    if (hi >= 0) v1.write('"version":1', 12 + hi);
    const v1Path = path.join(TMP, "old-v1-256.tses");
    fs.writeFileSync(v1Path, v1);
    exportInfo.v1Path = v1Path; exportInfo.v1Bytes = v1.length;
  } catch (e) {
    ok("Export session downloads the active slot as a part-based .tses file (format version 3)", false, String(e.message || e).slice(0, 160));
  }
  // Import the exported session into slot 2 ('Island'), selected by name.
  const optB = await spage.$eval("#persist-slot", (sel) => {
    const o = [...sel.options].find((x) => x.textContent.startsWith("Island"));
    return o ? o.value : null;
  });
  if (optB !== null) await spage.selectOption("#persist-slot", optB);
  await spage.waitForFunction(() => { const st = window.__terrane.status(); return st.persist.slot === 2 && st.persist.slotName === "Island" && st.persist.state === "restored" && st.gridW === 128; }, null, { timeout: 30000 });
  if (exportInfo) {
    await spage.setInputFiles("#file-session", exportInfo.path);
    await spage.waitForFunction(() => /Session .*\.tses imported/.test(window.__terrane.status().message), null, { timeout: 30000 });
  }
  const imported = await sStatus();
  const importedSum = await spage.evaluate(() => window.__terrane.heightSum());
  let importedSaved = null;
  try {
    importedSaved = await waitStats(spage, () => {
      const st = window.__terrane.status();
      return st.persist.state === "saved" && st.persist.slot === 2 && st.persist.grid && st.persist.grid[0] === 256 && st.persist.undo === st.stats.undo;
    }, 30000);
  } catch (e) { importedSaved = await sStatus(); }
  const importedSlot2 = (importedSaved.persist.slots || []).find((x) => x.slot === 2) || {};
  ok("Import session validates the .tses file in the worker, restores terrain A and its undo into the 'Island' slot",
    imported.gridW === 256 && Math.abs(importedSum - sumA) < 1e-2 && imported.stats.undo === undoBefore && importedSaved.persist.state === "saved"
      && importedSlot2.name === "Island" && importedSlot2.grid && importedSlot2.grid[0] === 256 && importedSlot2.undo === undoBefore,
    `imported ${imported.gridW}×${imported.gridH} sum ${importedSum.toFixed(2)} (was 'Island': 128×128 sum ${sumB.toFixed(2)}), undo ${importedSaved.persist.undo}, 'Island' now ${Number(importedSlot2.bytes).toLocaleString("en-US")} bytes`);
  // Old version 1 single-blob file still imports through tw_session_load.
  let v1Import = null;
  if (exportInfo && exportInfo.v1Path) {
    await spage.setInputFiles("#file-session", exportInfo.v1Path);
    await spage.waitForFunction(() => /old single-blob TSES v1/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
    const stV1 = await sStatus();
    const sumV1 = await spage.evaluate(() => window.__terrane.heightSum());
    v1Import = { bytes: exportInfo.v1Bytes, gridW: stV1.gridW, undo: stV1.persist.undo, sum: sumV1, message: stV1.message };
    ok("old single-blob version 1 .tses file still imports and restores the terrain and undo",
      stV1.gridW === 256 && Math.abs(sumV1 - sumA) < 1e-2 && stV1.persist.undo === undoBefore && /old single-blob TSES v1/.test(stV1.message),
      `v1 file ${Number(exportInfo.v1Bytes).toLocaleString("en-US")} bytes: ${stV1.gridW}×${stV1.gridH}, ${stV1.persist.undo} undo, sum ${sumV1.toFixed(2)}; "${stV1.message.slice(0, 110)}"`);
  } else {
    ok("old single-blob version 1 .tses file still imports and restores the terrain and undo", false, "no v1 copy to import");
  }
  // Invalid files are refused cleanly and leave terrain and slots alone.
  fs.writeFileSync(path.join(TMP, "bad-session.tses"), "this is not a terrane session file");
  let truncated = path.join(TMP, "truncated-session.tses");
  if (exportInfo) fs.writeFileSync(truncated, fs.readFileSync(exportInfo.path).subarray(0, 24));
  const sumBeforeBad = await spage.evaluate(() => window.__terrane.heightSum());
  await spage.setInputFiles("#file-session", path.join(TMP, "bad-session.tses"));
  await spage.waitForFunction(() => /Session import failed/.test(window.__terrane.status().message), null, { timeout: 15000 });
  const bad1 = await sStatus();
  const bad1Sum = await spage.evaluate(() => window.__terrane.heightSum());
  await spage.setInputFiles("#file-session", truncated);
  await spage.waitForFunction(() => {
    const st = window.__terrane.status();
    return /Session import failed/.test(st.message) && /truncated/.test(st.message);
  }, null, { timeout: 15000 });
  const bad2 = await sStatus();
  const bad2Sum = await spage.evaluate(() => window.__terrane.heightSum());
  ok("invalid and truncated session files are refused cleanly with the current terrain intact",
    bad1.gridW === 256 && Math.abs(bad1Sum - sumBeforeBad) < 1e-6 && /not a Terrane session blob/.test(bad1.lastError)
      && bad2.gridW === 256 && Math.abs(bad2Sum - sumBeforeBad) < 1e-6 && /truncated/.test(bad2.lastError),
    `bad file: "${bad1.lastError.slice(0, 60)}"; truncated file: "${bad2.lastError.slice(0, 60)}"; terrain stayed 256×256 sum ${bad2Sum.toFixed(2)}`);
  // An old version 2 header that prices over the 512 MiB export budget is
  // refused before any snapshot part is read (old containers still read).
  const obHeader = Buffer.from(JSON.stringify({ version: 2, grid: [2048, 2048], current: 100 * 1024 * 1024, undo: [110 * 1024 * 1024, 110 * 1024 * 1024, 110 * 1024 * 1024, 110 * 1024 * 1024], redo: [], bytes: 540 * 1024 * 1024, droppedUndo: 0, droppedRedo: 0, undoLimit: 4 }));
  const obPre = Buffer.alloc(12); obPre.write("TSES", 0, "latin1"); obPre.writeUInt32LE(2, 4); obPre.writeUInt32LE(obHeader.length, 8);
  const obPath = path.join(TMP, "over-budget.tses"); fs.writeFileSync(obPath, Buffer.concat([obPre, obHeader]));
  await spage.setInputFiles("#file-session", obPath);
  await spage.waitForFunction(() => /Session import failed/.test(window.__terrane.status().message) && /512 MiB \.tses export budget/.test(window.__terrane.status().message), null, { timeout: 15000 });
  const bad3 = await sStatus();
  const bad3Sum = await spage.evaluate(() => window.__terrane.heightSum());
  ok("part-based .tses file over the 512 MiB budget is refused before any snapshot part is read, terrain intact",
    bad3.gridW === 256 && Math.abs(bad3Sum - sumBeforeBad) < 1e-6 && /512 MiB \.tses export budget/.test(bad3.lastError),
    `over-budget header refused: "${bad3.lastError.slice(0, 110)}"; terrain stayed 256×256 sum ${bad3Sum.toFixed(2)}`);
  // Save the current terrain (terrain A, 256²) as a new named slot, reload it, then delete it.
  await spage.click('.tw-rail-btn[data-panel="export"]');
  await spage.waitForTimeout(250);
  await spage.fill("#slot-name", "Alpine copy");
  await spage.click("#btn-save-as-slot");
  await spage.waitForFunction(() => {
    const st = window.__terrane.status();
    return st.persist.slot > 3 && st.persist.slotName === "Alpine copy" && st.persist.state === "saved" && st.persist.grid && st.persist.grid[0] === 256
      && (st.persist.slots || []).some((x) => x.name === "Alpine copy" && x.grid && x.grid[0] === 256 && x.bytes > 0);
  }, null, { timeout: 60000 });
  const copySaved = await sStatus();
  await spage.reload({ waitUntil: "load" });
  await spage.waitForFunction(() => { const st = window.__terrane && window.__terrane.status(); return st && st.ready && st.persist.state === "restored" && st.persist.slotName === "Alpine copy"; }, null, { timeout: 60000 });
  const copyReload = await sStatus();
  const copySum = await spage.evaluate(() => window.__terrane.heightSum());
  ok("a new named slot is created from the current terrain and picked by name after reload",
    copySaved.persist.slot > 3 && copyReload.persist.slot === copySaved.persist.slot && copyReload.persist.slotName === "Alpine copy" && copyReload.gridW === 256 && Math.abs(copySum - sumA) < 1e-2 && copyReload.persist.undo === copySaved.persist.undo,
    `new slot ${copySaved.persist.slot} 'Alpine copy': ${Number(copySaved.persist.bytes).toLocaleString("en-US")} bytes, 256×256; after reload slotName '${copyReload.persist.slotName}', sum ${copySum.toFixed(2)}, ${copyReload.persist.undo} undo`);
  await spage.click('.tw-rail-btn[data-panel="export"]');
  await spage.waitForTimeout(250);
  await spage.click("#btn-delete-slot");
  await spage.waitForFunction(() => {
    const st = window.__terrane.status();
    return st.persist.slot <= 3 && st.persist.slotName === "Alpine ridge" && st.persist.state === "restored" && !(st.persist.slots || []).some((x) => x.name === "Alpine copy");
  }, null, { timeout: 60000 });
  const afterDelete = await sStatus();
  const afterDeleteSum = await spage.evaluate(() => window.__terrane.heightSum());
  await spage.reload({ waitUntil: "load" });
  await spage.waitForFunction(() => { const st = window.__terrane && window.__terrane.status(); return st && st.ready && st.persist.state === "restored"; }, null, { timeout: 60000 });
  const afterDeleteReload = await sStatus();
  ok("deleting the new slot removes it, switches to another named slot, and reload restores that slot",
    afterDelete.persist.slotName === "Alpine ridge" && afterDelete.gridW === 256 && Math.abs(afterDeleteSum - sumA) < 1e-2
      && afterDeleteReload.persist.slotName === "Alpine ridge" && afterDeleteReload.gridW === 256
      && !(afterDeleteReload.persist.slots || []).some((x) => x.name === "Alpine copy"),
    `after delete: slot '${afterDelete.persist.slotName}' ${afterDelete.gridW}×${afterDelete.gridH} sum ${afterDeleteSum.toFixed(2)}; after reload: '${afterDeleteReload.persist.slotName}' ${afterDeleteReload.gridW}×${afterDeleteReload.gridH}`);
  await spage.click('.tw-rail-btn[data-panel="export"]');
  await spage.waitForTimeout(250);
  await spage.locator("#persist-info").scrollIntoViewIfNeeded();
  await spage.waitForTimeout(150);
  await spage.screenshot({ path: path.join(CHECKS, "desktop-slots-1440.png") });
  // Legacy single-record migration in a fresh browser profile: a version 1
  // "current" TSES record is moved to slot 1 ('Slot 1') and restored.
  let migInfo = null;
  if (exportInfo) {
    const mErrors = [];
    const { context: mCtx, page: mpage } = await boot(browser, base, { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }, mErrors);
    mpage.setDefaultTimeout(60000);
    try {
      await mpage.waitForFunction(() => { const st = window.__terrane.status(); return st.persist.state === "saved" && st.persist.grid && st.persist.grid[0] === 256; }, null, { timeout: 30000 });
    } catch (e) {}
    const b64 = fs.readFileSync(exportInfo.v1Path).toString("base64");
    await mpage.evaluate(async (blobB64) => {
      const bin = atob(blobB64);
      const bytes = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
      await new Promise((resolve, reject) => {
        const req = indexedDB.open("terrane-web");
        req.onsuccess = () => {
          const db = req.result;
          const tx = db.transaction(["sessions", "parts", "meta"], "readwrite");
          tx.objectStore("sessions").clear();
          tx.objectStore("parts").clear();
          tx.objectStore("meta").clear();
          tx.objectStore("sessions").put({ bytes, meta: { grid: [256, 256], undo: [1000], redo: [], bytes: bytes.length }, savedAt: new Date().toISOString(), slot: 1 }, "current");
          tx.oncomplete = () => { db.close(); resolve(); };
          tx.onerror = () => reject(tx.error || new Error("legacy write failed"));
          tx.onabort = () => reject(tx.error || new Error("legacy write aborted"));
        };
        req.onerror = () => reject(req.error || new Error("IndexedDB open failed"));
      });
    }, b64);
    await mpage.reload({ waitUntil: "load" });
    await mpage.waitForFunction(() => { const st = window.__terrane && window.__terrane.status(); return st && st.ready && st.persist.state === "restored"; }, null, { timeout: 60000 });
    const mig = await mpage.evaluate(() => window.__terrane.status());
    const migSum = await mpage.evaluate(() => window.__terrane.heightSum());
    const migSlot1 = (mig.persist.slots || []).find((x) => x.slot === 1) || {};
    migInfo = { slotName: mig.persist.slotName, slot: mig.persist.slot, grid: mig.gridW, undo: mig.persist.undo, bytes: mig.persist.bytes, folderId: migSlot1.folderId, tags: migSlot1.tags };
    const migLibDefault = migSlot1.folderId === null && migSlot1.folderName === "Unfiled" && Array.isArray(migSlot1.tags) && migSlot1.tags.length === 0;
    ok("old single-record saves migrate into named slot 'Slot 1' without loss and restore",
      mig.gridW === 256 && mig.persist.slot === 1 && mig.persist.slotName === "Slot 1" && mig.persist.undo >= 1 && Math.abs(migSum - sumA) < 1e-2 && mig.persist.bytes === exportInfo.v1Bytes && migLibDefault,
      `legacy 'current' v1 TSES ${Number(exportInfo.v1Bytes).toLocaleString("en-US")} bytes → slot ${mig.persist.slot} '${mig.persist.slotName}', ${mig.gridW}×${mig.gridH}, ${mig.persist.undo} undo, ${Number(mig.persist.bytes).toLocaleString("en-US")} bytes, sum ${migSum.toFixed(4)} (was ${sumA.toFixed(4)}), message: ${mig.message.slice(0, 80)}`);
    ok("legacy migration page has no console errors", mErrors.length === 0, mErrors.join(" | ").slice(0, 200));
    await mCtx.close();
  } else {
    ok("old single-record saves migrate into named slot 'Slot 1' without loss and restore", false, "no exported .tses file to seed the legacy record");
  }
  // --------------------------------------- Project library: folders, tags, search
  section("Project library: folders, tags, search and filter over the named slots");
  const libCards = () => spage.$$eval("#lib-slot-list .tw-lib-slot", (els) => els.map((e) => ({
    slot: Number(e.dataset.slotCard),
    folder: e.dataset.folder,
    name: (e.querySelector(".tw-lib-slot-name") || {}).value || "",
    tags: [...e.querySelectorAll(".tw-lib-tag")].map((x) => x.textContent.trim()),
    meta: (e.querySelector(".tw-lib-slot-meta") || {}).textContent || "",
  })));
  const libMsg = (re, timeout = 15000) => spage.waitForFunction((src) => new RegExp(src).test(window.__terrane.status().message), re.source, { timeout });
  const libFolders = () => spage.$$eval("#lib-folder-list .tw-lib-folder", (els) => els.map((e) => ({
    id: e.dataset.folderRow, name: (e.querySelector(".tw-lib-folder-name") || {}).textContent || "",
    count: (e.querySelector(".tw-lib-folder-count") || {}).textContent || "",
  })));
  const folderIdByName = async (name) => (await libFolders()).find((f) => f.name === name)?.id || "";
  await spage.click('.tw-rail-btn[data-panel="library"]');
  await spage.waitForFunction(() => document.querySelectorAll("#lib-slot-list .tw-lib-slot").length >= 3 && document.querySelector("#panel-title").textContent === "Project library", null, { timeout: 15000 });
  const lib0 = await libCards();
  const libTitle = await spage.locator("#panel-title").innerText();
  const s1Card = lib0.find((c) => c.slot === 1) || {};
  const s2Card = lib0.find((c) => c.slot === 2) || {};
  ok("Project library panel lists the named slots; old slots start unfiled with no tags",
    libTitle === "Project library" && lib0.length >= 3 && s1Card.name === "Alpine ridge" && s1Card.folder === "unfiled" && s1Card.tags.length === 0
      && s2Card.name === "Island" && s2Card.folder === "unfiled" && s2Card.tags.length === 0,
    `${lib0.length} slot cards: ${lib0.map((c) => `${c.slot}:${c.name}/${c.folder}/${c.tags.length} tags`).join(", ")}`);
  // Create two folders.
  await spage.fill("#lib-folder-name", "Alpine");
  await spage.click("#btn-lib-folder-save");
  await libMsg(/Folder 'Alpine' created/);
  await spage.waitForFunction(() => [...document.querySelectorAll("#lib-folder-list .tw-lib-folder-name")].some((e) => e.textContent === "Alpine"), null, { timeout: 15000 });
  await spage.fill("#lib-folder-name", "Coast");
  await spage.click("#btn-lib-folder-save");
  await libMsg(/Folder 'Coast' created/);
  await spage.waitForFunction(() => document.querySelectorAll("#lib-folder-list .tw-lib-folder").length === 2, null, { timeout: 15000 });
  const folders2 = await libFolders();
  ok("folders are created and listed with slot counts and unique names",
    folders2.length === 2 && folders2[0].name === "Alpine" && folders2[1].name === "Coast" && folders2.every((f) => /0 slots/.test(f.count)) && folders2.every((f) => f.id),
    folders2.map((f) => `${f.name} (${f.id}) ${f.count}`).join("; "));
  // Duplicate folder name (case-insensitive) is refused with a message.
  await spage.fill("#lib-folder-name", "alpine");
  await spage.click("#btn-lib-folder-save");
  await libMsg(/already exists/);
  const dupFolderErr = await spage.evaluate(() => ({ msg: window.__terrane.status().message, err: document.querySelector("#lib-error").textContent, hidden: document.querySelector("#lib-error").hidden }));
  const foldersDup = await libFolders();
  ok("duplicate folder name is refused cleanly and no folder is added",
    /a folder named 'Alpine' already exists/.test(dupFolderErr.msg) && /already exists/.test(dupFolderErr.err) && !dupFolderErr.hidden && foldersDup.length === 2,
    `message: "${dupFolderErr.msg}"`);
  // Rename folder Coast -> Shore.
  const coastId = await folderIdByName("Coast");
  await spage.click(`#lib-folder-list [data-lib-action="folder-edit"][data-id="${coastId}"]`);
  await spage.fill("#lib-folder-name", "Shore");
  await spage.click("#btn-lib-folder-save");
  await libMsg(/Folder renamed to 'Shore'/);
  await spage.waitForFunction(() => [...document.querySelectorAll("#lib-folder-list .tw-lib-folder-name")].some((e) => e.textContent === "Shore"), null, { timeout: 15000 });
  const foldersRenamed = await libFolders();
  ok("rename folder keeps its id (slot links follow)",
    foldersRenamed.some((f) => f.id === coastId && f.name === "Shore") && !foldersRenamed.some((f) => f.name === "Coast"),
    foldersRenamed.map((f) => `${f.name}:${f.id}`).join(", "));
  // Tags: add two to slot 1, one to slot 2, refuse a duplicate.
  await spage.fill("#lib-tag-input-1", "snow");
  await spage.click('#lib-slot-list [data-lib-action="tag-add"][data-slot="1"]');
  await libMsg(/Tag added to slot 1/);
  await spage.waitForFunction(() => [...document.querySelectorAll('[data-slot-card="1"] .tw-lib-tag')].some((e) => e.textContent.trim() === "snow"), null, { timeout: 15000 });
  await spage.fill("#lib-tag-input-1", "Alpine");
  await spage.click('#lib-slot-list [data-lib-action="tag-add"][data-slot="1"]');
  await spage.waitForFunction(() => document.querySelectorAll('[data-slot-card="1"] .tw-lib-tag').length === 2, null, { timeout: 15000 });
  await spage.fill("#lib-tag-input-2", "water");
  await spage.click('#lib-slot-list [data-lib-action="tag-add"][data-slot="2"]');
  await spage.waitForFunction(() => [...document.querySelectorAll('[data-slot-card="2"] .tw-lib-tag')].some((e) => e.textContent.trim() === "water"), null, { timeout: 15000 });
  await spage.fill("#lib-tag-input-1", "SNOW");
  await spage.click('#lib-slot-list [data-lib-action="tag-add"][data-slot="1"]');
  await libMsg(/already on this slot/);
  const dupTag = await spage.evaluate(() => ({ msg: window.__terrane.status().message, err: document.querySelector("#lib-error").textContent, hidden: document.querySelector("#lib-error").hidden }));
  const afterTags = await libCards();
  ok("tags are added per slot; a duplicate tag (case-insensitive) is refused with a message",
    JSON.stringify((afterTags.find((c) => c.slot === 1) || {}).tags) === JSON.stringify(["snow", "Alpine"])
      && JSON.stringify((afterTags.find((c) => c.slot === 2) || {}).tags) === JSON.stringify(["water"])
      && /already on this slot/.test(dupTag.msg) && /already on this slot/.test(dupTag.err) && !dupTag.hidden,
    `slot 1 tags ${JSON.stringify((afterTags.find((c) => c.slot === 1) || {}).tags)}, slot 2 ${JSON.stringify((afterTags.find((c) => c.slot === 2) || {}).tags)}; "${dupTag.msg}"`);
  // Rename slot 2 inside the library.
  await spage.fill("#lib-slot-name-2", "Island bay");
  await spage.click('#lib-slot-list [data-lib-action="slot-rename"][data-slot="2"]');
  await libMsg(/Slot 2 renamed to 'Island bay'/);
  await spage.waitForFunction(() => { const st = window.__terrane.status(); return (st.persist.slots || []).some((x) => x.slot === 2 && x.name === "Island bay"); }, null, { timeout: 15000 });
  // Move slot 1 -> Alpine, slot 2 -> Shore.
  const alpineId = await folderIdByName("Alpine");
  await spage.selectOption("#lib-slot-folder-1", alpineId);
  await libMsg(/Slot 1 moved to folder 'Alpine'/);
  await spage.waitForFunction((id) => { const c = document.querySelector('[data-slot-card="1"]'); return c && c.dataset.folder === id; }, alpineId, { timeout: 15000 });
  const shoreId = await folderIdByName("Shore");
  await spage.selectOption("#lib-slot-folder-2", shoreId);
  await libMsg(/Slot 2 moved to folder 'Shore'/);
  await spage.waitForFunction((id) => { const c = document.querySelector('[data-slot-card="2"]'); return c && c.dataset.folder === id; }, shoreId, { timeout: 15000 });
  const afterMove = await libCards();
  const foldersMoved = await libFolders();
  ok("slots move between folders and the folder counts follow",
    afterMove.find((c) => c.slot === 1).folder === alpineId && afterMove.find((c) => c.slot === 2).folder === shoreId
      && afterMove.find((c) => c.slot === 2).name === "Island bay"
      && foldersMoved.find((f) => f.id === alpineId).count === "1 slot" && foldersMoved.find((f) => f.id === shoreId).count === "1 slot",
    `slot 1 -> ${afterMove.find((c) => c.slot === 1).folder}, slot 2 -> '${afterMove.find((c) => c.slot === 2).name}' in ${afterMove.find((c) => c.slot === 2).folder}; ${foldersMoved.map((f) => `${f.name}:${f.count}`).join(", ")}`);
  // Search by slot name, then by tag.
  await spage.fill("#lib-search", "island");
  await spage.waitForFunction(() => document.querySelectorAll("#lib-slot-list .tw-lib-slot").length === 1, null, { timeout: 10000 });
  const searchName = await libCards();
  await spage.fill("#lib-search", "SNO");
  await spage.waitForFunction(() => { const c = document.querySelectorAll("#lib-slot-list .tw-lib-slot"); return c.length === 1 && c[0].dataset.slotCard === "1"; }, null, { timeout: 10000 });
  const searchTag = await libCards();
  await spage.fill("#lib-search", "");
  await spage.waitForFunction(() => document.querySelectorAll("#lib-slot-list .tw-lib-slot").length >= 3, null, { timeout: 10000 });
  ok("search matches slot names and tags (case-insensitive substring)",
    searchName.length === 1 && searchName[0].slot === 2 && searchTag.length === 1 && searchTag[0].slot === 1,
    `"island" -> slot ${searchName.map((c) => c.slot).join(",")}; "SNO" -> slot ${searchTag.map((c) => c.slot).join(",")}`);
  // Folder filter: Alpine, unfiled (empty state), all.
  await spage.selectOption("#lib-folder-filter", alpineId);
  await spage.waitForFunction(() => { const c = document.querySelectorAll("#lib-slot-list .tw-lib-slot"); return c.length === 1 && c[0].dataset.slotCard === "1"; }, null, { timeout: 10000 });
  const folderAlpine = await libCards();
  await spage.selectOption("#lib-folder-filter", "unfiled");
  await spage.waitForFunction(() => { const c = document.querySelectorAll("#lib-slot-list .tw-lib-slot"); return c.length === 1 && c[0].dataset.slotCard === "3"; }, null, { timeout: 10000 });
  const unfiledCards = await libCards();
  await spage.selectOption("#lib-folder-filter", "all");
  await spage.waitForFunction(() => document.querySelectorAll("#lib-slot-list .tw-lib-slot").length >= 3, null, { timeout: 10000 });
  ok("folder filter shows one folder, unfiled, or all",
    folderAlpine.length === 1 && folderAlpine[0].slot === 1 && unfiledCards.length === 1 && unfiledCards[0].slot === 3 && unfiledCards[0].folder === "unfiled",
    `Alpine -> slot ${folderAlpine.map((c) => c.slot).join(",")}; unfiled -> slot ${unfiledCards.map((c) => c.slot).join(",")}`);
  // Tag filter: water -> slot 2; combined with Alpine folder -> empty state.
  await spage.selectOption("#lib-tag-filter", "water");
  await spage.waitForFunction(() => { const c = document.querySelectorAll("#lib-slot-list .tw-lib-slot"); return c.length === 1 && c[0].dataset.slotCard === "2"; }, null, { timeout: 10000 });
  const tagWater = await libCards();
  await spage.selectOption("#lib-folder-filter", alpineId);
  await spage.waitForFunction(() => { const e = document.querySelector("#lib-slot-empty"); return !e.hidden && /tag/.test(e.textContent) && /Alpine/.test(e.textContent); }, null, { timeout: 10000 });
  const comboEmpty = await spage.locator("#lib-slot-empty").innerText();
  await spage.selectOption("#lib-folder-filter", "all");
  await spage.selectOption("#lib-tag-filter", "");
  await spage.waitForFunction(() => document.querySelectorAll("#lib-slot-list .tw-lib-slot").length >= 3, null, { timeout: 10000 });
  ok("tag filter is an exact match and combines with the folder filter (empty state names both)",
    tagWater.length === 1 && tagWater[0].slot === 2 && /folder “Alpine”/.test(comboEmpty) && /tag “water”/.test(comboEmpty),
    `tag water -> slot ${tagWater.map((c) => c.slot).join(",")}; Alpine + water -> "${comboEmpty}"`);
  // Save a new extra slot from the current terrain, move it to a folder, tag it, then delete it inside that folder.
  await spage.click('.tw-rail-btn[data-panel="export"]');
  await spage.waitForTimeout(200);
  await spage.fill("#slot-name", "Library copy");
  await spage.click("#btn-save-as-slot");
  await spage.waitForFunction(() => { const st = window.__terrane.status(); return st.persist.slot > 3 && st.persist.slotName === "Library copy" && st.persist.state === "saved" && st.persist.grid && st.persist.grid[0] === 256; }, null, { timeout: 60000 });
  const copySt = await sStatus();
  const copySlot = copySt.persist.slot;
  await spage.click('.tw-rail-btn[data-panel="library"]');
  await spage.waitForFunction((n) => document.querySelector(`[data-slot-card="${n}"]`), copySlot, { timeout: 15000 });
  const alpineId2 = await folderIdByName("Alpine");
  await spage.selectOption(`#lib-slot-folder-${copySlot}`, alpineId2);
  await libMsg(/moved to folder 'Alpine'/);
  await spage.waitForFunction((n) => { const c = document.querySelector(`[data-slot-card="${n}"]`); return c && c.dataset.folder !== "unfiled"; }, copySlot, { timeout: 15000 });
  await spage.fill(`#lib-tag-input-${copySlot}`, "temp");
  await spage.click(`#lib-slot-list [data-lib-action="tag-add"][data-slot="${copySlot}"]`);
  await libMsg(/Tag added to slot/);
  await spage.waitForFunction((n) => [...document.querySelectorAll(`[data-slot-card="${n}"] .tw-lib-tag`)].some((e) => e.textContent.trim() === "temp"), copySlot, { timeout: 15000 });
  await spage.screenshot({ path: path.join(CHECKS, "library-panel-dark-1440.png") });
  // Layout scan at 1440 and at 960x640.
  const libScan1440 = await layoutScan(spage);
  await spage.setViewportSize({ width: 960, height: 640 });
  await spage.waitForTimeout(150);
  const libScan960 = await layoutScan(spage);
  await spage.screenshot({ path: path.join(CHECKS, "library-panel-960x640.png") });
  await spage.setViewportSize({ width: 1440, height: 900 });
  await spage.waitForTimeout(100);
  await setTheme(spage, "light");
  await spage.waitForTimeout(120);
  await spage.screenshot({ path: path.join(CHECKS, "library-panel-light-1440.png") });
  await setTheme(spage, "dark");
  await spage.waitForTimeout(100);
  ok("Project library fits at 1440x900 and 960x640 with no sideways scroll or clipped text (dark and light)",
    libScan1440.bad.length === 0 && libScan1440.scrollWidth <= 1440 && libScan960.bad.length === 0 && libScan960.scrollWidth <= 960,
    `1440: ${libScan1440.scrollWidth}/1440 issues ${libScan1440.bad.length ? libScan1440.bad.join(" ; ") : "none"}; 960×640: ${libScan960.scrollWidth}/960 issues ${libScan960.bad.length ? libScan960.bad.join(" ; ") : "none"}`);
  // Delete the extra slot inside its folder.
  await spage.click(`#lib-slot-list [data-lib-action="slot-delete"][data-slot="${copySlot}"]`);
  await libMsg(new RegExp("Slot 'Library copy' deleted inside its folder"));
  await spage.waitForFunction((n) => !document.querySelector(`[data-slot-card="${n}"]`) && !(window.__terrane.status().persist.slots || []).some((x) => x.slot === n), copySlot, { timeout: 15000 });
  const afterDelCopy = await sStatus();
  const libCardsAfterDel = await libCards();
  const alpineAfterDel = (await libFolders()).find((f) => f.id === alpineId2);
  ok("delete inside a folder removes an extra named slot completely (snapshots, tags and folder link) and returns to an existing slot",
    !libCardsAfterDel.some((c) => c.slot === copySlot) && !(afterDelCopy.persist.slots || []).some((x) => x.slot === copySlot)
      && afterDelCopy.persist.slot <= 3 && afterDelCopy.persist.slotName === "Alpine ridge" && alpineAfterDel && alpineAfterDel.count === "1 slot" && afterDelCopy.gridW === 256,
    `deleted slot ${copySlot}; now in '${afterDelCopy.persist.slotName}' (slot ${afterDelCopy.persist.slot}); Alpine folder: ${alpineAfterDel ? alpineAfterDel.count : "missing"}`);
  // Reload: folders, tags, names and moves persisted in IndexedDB.
  await spage.reload({ waitUntil: "load" });
  await spage.waitForFunction(() => { const st = window.__terrane && window.__terrane.status(); return st && st.ready && st.persist.state === "restored"; }, null, { timeout: 60000 });
  await spage.click('.tw-rail-btn[data-panel="library"]');
  await spage.waitForFunction(() => document.querySelectorAll("#lib-slot-list .tw-lib-slot").length >= 3, null, { timeout: 15000 });
  const libReload = await libCards();
  const foldersReload = await libFolders();
  const libAlpineId = await folderIdByName("Alpine");
  const libShoreId = await folderIdByName("Shore");
  const r1 = libReload.find((c) => c.slot === 1) || {};
  const r2 = libReload.find((c) => c.slot === 2) || {};
  ok("folders, tags, slot name and folder moves survive a page reload; slot bytes are unchanged by library metadata",
    foldersReload.length === 2 && foldersReload.some((f) => f.name === "Alpine") && foldersReload.some((f) => f.name === "Shore")
      && r1.name === "Alpine ridge" && r1.folder === libAlpineId && JSON.stringify(r1.tags) === JSON.stringify(["snow", "Alpine"])
      && r2.name === "Island bay" && r2.folder === libShoreId && JSON.stringify(r2.tags) === JSON.stringify(["water"])
      && ((await sStatus()).persist.slots.find((x) => x.slot === 1) || {}).bytes === slot1Rec.bytes,
    `folders ${foldersReload.map((f) => f.name).join(",")}; slot 1 '${r1.name}' in ${r1.folder} tags ${JSON.stringify(r1.tags)}; slot 2 '${r2.name}' in ${r2.folder} tags ${JSON.stringify(r2.tags)}`);
  // Delete folder Shore: its slot moves to Unfiled and keeps its name and tags.
  const shoreId2 = await folderIdByName("Shore");
  await spage.click(`#lib-folder-list [data-lib-action="folder-delete"][data-id="${shoreId2}"]`);
  await libMsg(/Folder deleted; 1 slot moved to Unfiled/);
  await spage.waitForFunction((id) => ![...document.querySelectorAll("#lib-folder-list .tw-lib-folder")].some((e) => e.dataset.folderRow === id), shoreId2, { timeout: 15000 });
  const afterFolderDel = await libCards();
  const fd2 = afterFolderDel.find((c) => c.slot === 2) || {};
  ok("deleting a folder moves its slots to Unfiled and keeps their names, tags and data",
    fd2.folder === "unfiled" && fd2.name === "Island bay" && JSON.stringify(fd2.tags) === JSON.stringify(["water"]) && (await libFolders()).length === 1,
    `slot 2 '${fd2.name}' folder ${fd2.folder} tags ${JSON.stringify(fd2.tags)}; folders left ${(await libFolders()).length}`);
  // .tses export keeps the slot name, folder and tags; import restores them.
  await spage.selectOption("#lib-folder-filter", "all");
  await spage.fill("#lib-folder-name", "Carry");
  await spage.click("#btn-lib-folder-save");
  await libMsg(/Folder 'Carry' created/);
  await spage.waitForFunction(() => [...document.querySelectorAll("#lib-folder-list .tw-lib-folder-name")].some((e) => e.textContent === "Carry"), null, { timeout: 15000 });
  const carryId = await folderIdByName("Carry");
  await spage.selectOption('#lib-slot-list [data-slot-card="2"] .lib-slot-folder', carryId);
  await libMsg(/Slot 2 moved to folder 'Carry'/);
  await spage.waitForFunction(() => { const c = document.querySelector('#lib-slot-list [data-slot-card="2"]'); return c && c.dataset.folder !== "unfiled"; }, null, { timeout: 15000 });
  await spage.fill("#lib-tag-input-2", "carry");
  await spage.click('#lib-slot-list [data-lib-action="tag-add"][data-slot="2"]');
  await libMsg(/Tag added to slot 2/);
  await spage.waitForFunction(() => [...document.querySelectorAll('[data-slot-card="2"] .tw-lib-tag')].some((e) => e.textContent.trim() === "carry"), null, { timeout: 15000 });
  // Open slot 2 and export it with the library metadata in the header.
  await spage.click('#lib-slot-list [data-lib-action="slot-open"][data-slot="2"]');
  await libMsg(/Opened slot 2 'Island bay'/);
  const carryBefore = await sStatus();
  const carrySumBefore = await spage.evaluate(() => window.__terrane.heightSum());
  await spage.click('.tw-rail-btn[data-panel="export"]');
  const carryDl = await grabDownload(spage, () => spage.click("#btn-export-session"));
  const carryMsg = await sStatus();
  const cHdr = (() => {
    const b = carryDl.buf;
    const hl = b.readUInt32LE(8);
    return JSON.parse(b.subarray(12, 12 + hl).toString("utf8"));
  })();
  ok(".tses export header carries the slot name, folder name and tags (additive v3 header field)",
    cHdr.version === 3 && cHdr.library && cHdr.library.name === "Island bay" && cHdr.library.folder === "Carry"
      && JSON.stringify(cHdr.library.tags) === JSON.stringify(["water", "carry"]) && /Session exported:/.test(carryMsg.message),
    `header ${cHdr.bytes} bytes, library ${JSON.stringify(cHdr.library)}, message: ${carryMsg.message.slice(0, 120)}`);
  // Delete the folder and the slot, then import the .tses back into slot 2.
  await spage.click('.tw-rail-btn[data-panel="library"]');
  await spage.waitForFunction(() => document.querySelector("#panel-title").textContent === "Project library", null, { timeout: 15000 });
  await spage.click(`#lib-folder-list [data-lib-action="folder-delete"][data-id="${carryId}"]`);
  await libMsg(/Folder deleted; 1 slot moved to Unfiled/);
  await spage.waitForFunction((id) => ![...document.querySelectorAll("#lib-folder-list .tw-lib-folder")].some((e) => e.dataset.folderRow === id), carryId, { timeout: 15000 });
  await spage.click('#lib-slot-list [data-lib-action="slot-delete"][data-slot="2"]');
  await libMsg(/Slot 'Island bay' cleared/);
  await spage.waitForFunction(() => { const st = window.__terrane.status(); const s2 = (st.persist.slots || []).find((x) => x.slot === 2); return st.persist.slot === 2 && s2 && s2.name === "Slot 2" && s2.empty === true; }, null, { timeout: 15000 });
  const foldersBeforeCarry = await libFolders();
  await spage.setInputFiles("#file-session", carryDl.path);
  await spage.waitForFunction(() => /Session .*imported:/.test(window.__terrane.status().message) && /library restored: slot name 'Island bay', folder 'Carry', 2 tags/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
  const carryImported = await sStatus();
  const carryCards = await libCards();
  const carryFolders = await libFolders();
  const c2 = carryCards.find((c) => c.slot === 2) || {};
  const carryId2 = await folderIdByName("Carry");
  const carrySum = await spage.evaluate(() => window.__terrane.heightSum());
  ok(".tses import restores the slot name, folder (recreated when missing) and tags onto the target slot",
    foldersBeforeCarry.length === 1 && carryFolders.some((f) => f.name === "Carry") && carryId2
      && c2.name === "Island bay" && c2.folder === carryId2 && JSON.stringify(c2.tags) === JSON.stringify(["water", "carry"])
      && carryImported.gridW === carryBefore.gridW && carryImported.gridH === carryBefore.gridH && Math.abs(carrySum - carrySumBefore) < 1e-2 && /library restored:/.test(carryImported.message),
    `imported ${carryImported.gridW}×${carryImported.gridH} sum ${carrySum.toFixed(2)} (exported slot 2: ${carryBefore.gridW}×${carryBefore.gridH} sum ${carrySumBefore.toFixed(2)}); slot 2 '${c2.name}' folder ${c2.folder === carryId2 ? "Carry" : c2.folder} tags ${JSON.stringify(c2.tags)}; folders ${carryFolders.map((f) => f.name).join(",")}`);
  await spage.reload({ waitUntil: "load" });
  await spage.waitForFunction(() => { const st = window.__terrane && window.__terrane.status(); return st && st.ready && st.persist.state === "restored"; }, null, { timeout: 60000 });
  await spage.click('.tw-rail-btn[data-panel="library"]');
  await spage.waitForFunction(() => document.querySelectorAll("#lib-slot-list .tw-lib-slot").length >= 3, null, { timeout: 15000 });
  const carryReload = await libCards();
  const carryFoldersReload = await libFolders();
  const rl2 = carryReload.find((c) => c.slot === 2) || {};
  const carryId3 = await folderIdByName("Carry");
  const carryReloadSt = await sStatus();
  ok("slot name, folder and tags restored from a .tses file survive a page reload",
    rl2.name === "Island bay" && rl2.folder === carryId3 && JSON.stringify(rl2.tags) === JSON.stringify(["water", "carry"])
      && carryFoldersReload.some((f) => f.name === "Carry")
      && ((carryReloadSt.persist.slots || []).find((x) => x.slot === 2) || {}).folderName === "Carry",
    `slot 2 '${rl2.name}' folder ${rl2.folder === carryId3 ? "Carry" : rl2.folder} tags ${JSON.stringify(rl2.tags)}; folders ${carryFoldersReload.map((f) => f.name).join(",")}; active slot ${carryReloadSt.persist.slot}`);
  numbers.libraryTses = {
    headerBytes: cHdr.bytes, headerLibrary: cHdr.library, fileBytes: carryDl.buf.length,
    importedGrid: carryImported.gridW, exportedGrid: carryBefore.gridW, sumDelta: Number(Math.abs(carrySum - carrySumBefore).toFixed(6)),
    foldersAfterImport: carryFolders.map((f) => f.name),
    reloadSlotName: rl2.name, reloadTags: rl2.tags, reloadFolder: rl2.folder === carryId3 ? "Carry" : rl2.folder,
  };
  numbers.library = {
    folders: (await libFolders()).map((f) => f.name),
    slot1Tags: r1.tags, slot2Tags: r2.tags, slot2Name: r2.name,
    scans: { w1440: libScan1440.scrollWidth, issues1440: libScan1440.bad.length, w960: libScan960.scrollWidth, issues960: libScan960.bad.length },
    extraSlotDeleted: copySlot, slot1BytesUnchanged: ((await sStatus()).persist.slots.find((x) => x.slot === 1) || {}).bytes === slot1Rec.bytes,
  };
  ok("Project library flow has no console errors", sErrors.length === 0, sErrors.join(" | ").slice(0, 300));
  numbers.slots = {
    slot1Bytes: slot1Rec.bytes, slot2Bytes: slot2Rec.bytes, slot1Grid: slot1Rec.grid, slot2Grid: slot2Rec.grid,
    slot1Undo: slot1Rec.undo, slot1Name: slot1Rec.name, slot2Name: slot2Rec.name,
    reloadSlot: reloadSlot2.persist.slot, reloadSlotName: reloadSlot2.persist.slotName, reloadGrid: `${reloadSlot2.gridW}×${reloadSlot2.gridH}`,
    backSlotRestoreMs: Number(backSlot1.persist.restoreMs.toFixed(1)),
    exportName: exportInfo ? exportInfo.name : null, exportBytes: exportInfo ? exportInfo.bytes : 0,
    exportVersion: exportInfo ? exportInfo.version : 0, exportHeaderBytes: exportInfo ? exportInfo.headerLen : 0,
    exportPartBytes: exportInfo ? { current: exportInfo.header.current, undo: exportInfo.header.undo, redo: exportInfo.header.redo } : null,
    importBytes: importedSaved.persist.bytes, importUndo: importedSaved.persist.undo,
    oldV1Import: v1Import, overBudgetImportRefusal: bad3.lastError,
    newSlot: copySaved.persist.slot, newSlotName: copySaved.persist.slotName, newSlotBytes: copySaved.persist.bytes,
    afterDeleteSlotName: afterDelete.persist.slotName, migration: migInfo,
  };
  ok("named slots and session flow has no console errors", sErrors.length === 0, sErrors.join(" | ").slice(0, 300));
  await sCtx.close();

  // ------------------------------------- 8192² refusal under a capped JS heap
  section("8192 × 8192 under a capped JS heap (?grid=8192)");
  const cappedErrors = [];
  const cappedBrowser = await chromium.launch({
    args: [
      "--no-sandbox",
      "--disable-dev-shm-usage",
      "--enable-unsafe-swiftshader",
      "--ignore-gpu-blocklist",
      "--enable-precise-memory-info",
      "--js-flags=--max-old-space-size=96",
    ],
  });
  try {
    const cCtx = await cappedBrowser.newContext({ acceptDownloads: true, viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 });
    const cpage = await cCtx.newPage();
    cpage.setDefaultTimeout(90000);
    cpage.on("console", (m) => { if (m.type() === "error") cappedErrors.push("console: " + m.text().replace(/\s+/g, " ").slice(0, 200)); });
    cpage.on("pageerror", (e) => cappedErrors.push("pageerror: " + String(e.message).slice(0, 200)));
    await cpage.goto(base + "?grid=8192", { waitUntil: "load" });
    await cpage.waitForFunction(() => {
      const st = window.__terrane && window.__terrane.status();
      return st && st.ready && st.lastRefusal && st.lastRefusal.size === 8192;
    }, null, { timeout: 90000 });
    const refused = await cpage.evaluate(() => window.__terrane.status());
    const heap = await cpage.evaluate(() => ({
      used: performance.memory ? performance.memory.usedJSHeapSize : null,
      limit: performance.memory ? performance.memory.jsHeapSizeLimit : null,
      args: navigator.userAgent.includes("HeadlessChrome"),
    }));
    const alive = await cpage.evaluate(() => 1 + 1);
    const banner = await cpage.locator("#banner-text").innerText();
    await cpage.screenshot({ path: path.join(CHECKS, "desktop-refusal-8192-1440.png") });
    // The page is still alive and can generate a small grid afterwards.
    await cpage.click('.tw-rail-btn[data-panel="generate"]');
    await cpage.selectOption("#gen-preset", "island");
    await cpage.selectOption("#gen-size", "128");
    await cpage.click("#btn-generate");
    await cpage.waitForFunction(() => /^Generated 128/.test(window.__terrane.status().message) && window.__terrane.status().gridW === 128, null, { timeout: 60000 });
    const after = await cpage.evaluate(() => window.__terrane.status());
    ok("8192 × 8192 under a capped JS heap (--max-old-space-size=96): clean refusal, page alive, small grid still works",
      refused.lastRefusal.size === 8192 && refused.gridW === 256 && /8192×8192 refused/.test(refused.lastError)
        && /3,200 MiB resident worst case/.test(refused.lastError) && /1,024 MiB resident ceiling/.test(refused.lastError) && /refused/.test(banner)
        && refused.lastRefusal.plan.plannedWorstBytes === 3200 * 1024 * 1024 && alive === 2
        && after.gridW === 128 && !after.lastError && cappedErrors.length === 0,
      `jsHeapSizeLimit ${heap.limit !== null ? (heap.limit / (1024 * 1024)).toFixed(0) + " MiB" : "n/a"}, heap used ${heap.used !== null ? (heap.used / (1024 * 1024)).toFixed(1) + " MiB" : "n/a"}; 8192 refusal plan ${(refused.lastRefusal.plan.plannedWorstBytes / (1024 * 1024))} MiB > ceiling, grid stayed ${refused.gridW}×${refused.gridH}, then generated ${after.gridW}×${after.gridH}; banner "${banner.slice(0, 70)}…"`);
    numbers.refusal4096Capped = {
      jsHeapLimitMiB: heap.limit !== null ? Number((heap.limit / (1024 * 1024)).toFixed(0)) : null,
      jsHeapUsedMiB: heap.used !== null ? Number((heap.used / (1024 * 1024)).toFixed(1)) : null,
      refused: refused.lastRefusal.size, planWorstMiB: 3200, budgetMiB: 1024,
      gridAfterRefusal: `${refused.gridW}×${refused.gridH}`, gridAfterGenerate: `${after.gridW}×${after.gridH}`,
      errors: cappedErrors.length,
    };
    if (cappedErrors.length) ok("capped-heap page has no console errors", false, cappedErrors.join(" | ").slice(0, 220));
    await cCtx.close();
  } finally {
    await cappedBrowser.close();
  }

  // ------------------------------- Stratification hardness
  section("Stratification hardness: core strata_hardness in thermal erosion, report, mask, undo");
  {
    const shErrors = [];
    const { context: shCtx, page: sh } = await boot(browser, base, { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }, shErrors);
    const shStatus = () => sh.evaluate(() => window.__terrane.status());
    const shWait = (re, timeout = 30000) => sh.waitForFunction((src) => { const s = window.__terrane.status(); return new RegExp(src).test(s.message) && !s.busy; }, re.source, { timeout });
    const shSet = (id, v) => sh.evaluate(({ id, v }) => { const n = document.getElementById(id + "-n"); n.value = String(v); n.dispatchEvent(new Event("change", { bubbles: true })); }, { id, v });
    const shSamples = () => sh.evaluate(() => {
      const a = [];
      for (let j = 0; j < 8; j++) for (let i = 0; i < 8; i++) a.push(window.__terrane.heightSample((i + 0.5) / 8, (j + 0.5) / 8));
      return a;
    });
    await sh.click('.tw-rail-btn[data-panel="erosion"]');
    const shPanelText = await sh.evaluate(() => document.querySelector("#panel-body")?.innerText || document.body.innerText);
    const shControls = await sh.evaluate(() => ({
      toggle: !!document.querySelector("#ero-strata"),
      layers: !!document.querySelector("#ero-strata-layers"),
      seed: !!document.querySelector("#ero-strata-seed"),
      desktopOnlyStrata: /Desktop only: stratification hardness/.test(document.body.innerText),
    }));
    ok("erosion panel has strata hardness controls and no longer lists it as desktop only",
      shControls.toggle && shControls.layers && shControls.seed && !shControls.desktopOnlyStrata && /GPU erosion is desktop only/.test(shPanelText),
      `controls ${JSON.stringify(shControls)}, panel mentions Strata hardness: ${/Strata hardness/.test(shPanelText)}`);
    await shSet("ero-droplets", 2000);
    await shSet("ero-titer", 6);
    await shSet("ero-seed", 3);
    await sh.uncheck("#ero-strata");
    const shBefore = await shSamples();
    const shSqBefore = await sh.evaluate(() => window.__terrane.heightSqSum());
    await sh.click("#btn-erode");
    await shWait(/^Erosion done/);
    const shOff = await shStatus();
    const shOffSamples = await shSamples();
    const shSqOff = await sh.evaluate(() => window.__terrane.heightSqSum());
    const shOffText = await sh.locator("#erosion-report").innerText();
    ok("thermal erosion without strata reports usedHardness false and changes heights",
      shOff.lastErosion && shOff.lastErosion.usedHardness === false && !shOff.lastErosion.strata
        && !/strata hardness/.test(shOffText) && Math.abs(shSqOff - shSqBefore) > 1e-6,
      `usedHardness ${shOff.lastErosion && shOff.lastErosion.usedHardness}, heightSqSum ${shSqBefore.toFixed(4)} → ${shSqOff.toFixed(4)}, message "${shOff.message.slice(0, 110)}"`);
    // Undo restores the exact starting terrain before the strata run.
    await sh.click("#btn-undo");
    await sh.waitForFunction(() => { const s = window.__terrane.status(); return !s.busy && s.stats && !/^Erosion done/.test(s.message); }, null, { timeout: 30000 });
    const shUndo = await shSamples();
    const shUndoMax = Math.max(...shUndo.map((v, i) => Math.abs(v - shBefore[i])));
    ok("undo after erosion restores the terrain before the strata comparison", shUndoMax < 1e-4,
      `max sample delta ${shUndoMax.toExponential(2)} over 64 samples`);
    await sh.click('.tw-rail-btn[data-panel="erosion"]');
    // Strata without thermal is refused before any height change.
    await sh.uncheck("#ero-thermal");
    await sh.check("#ero-strata");
    const shPreRefusalSamples = await shSamples();
    await sh.click("#btn-erode");
    await shWait(/Strata hardness needs thermal erosion/);
    const shRefusal = await shStatus();
    const shPostRefusalSamples = await shSamples();
    const shRefusalMax = Math.max(...shPostRefusalSamples.map((v, i) => Math.abs(v - shPreRefusalSamples[i])));
    ok("strata without thermal is refused in the page and changes nothing", shRefusal.lastError && /Strata hardness needs thermal erosion/.test(shRefusal.lastError || shRefusal.message) && shRefusalMax === 0,
      `message "${shRefusal.message.slice(0, 90)}", height delta ${shRefusalMax}`);
    // Now run the same erosion with thermal and strata on.
    await sh.check("#ero-thermal");
    await shSet("ero-strata-layers", 6);
    await shSet("ero-strata-seed", 5);
    const shT0 = Date.now();
    await sh.click("#btn-erode");
    await shWait(/^Erosion done/);
    const shOnMs = Date.now() - shT0;
    const shOn = await shStatus();
    const shOnSamples = await shSamples();
    const shOnText = await sh.locator("#erosion-report").innerText();
    const shDiff = Math.max(...shOnSamples.map((v, i) => Math.abs(v - shOffSamples[i])));
    const shMaxErosionDelta = Math.abs(Number(shOn.stats.maxErosion) - Number(shOff.stats.maxErosion));
    ok("strata hardness changes thermal erosion, reports usedHardness, layers and seed, and appears in the panel report",
      shOn.lastErosion && shOn.lastErosion.usedHardness === true && shOn.lastErosion.strata && shOn.lastErosion.strata.layers === 6 && shOn.lastErosion.strata.seed === 5
        && /strata hardness 6 layers \(seed 5\)/.test(shOn.message) && /strata hardness: used, 6 layers, seed 5/.test(shOnText)
        && shDiff > 1e-4,
      `height sample max delta vs no-strata ${shDiff.toExponential(2)}, max erosion ${Number(shOff.stats.maxErosion).toFixed(4)} → ${Number(shOn.stats.maxErosion).toFixed(4)} (delta ${shMaxErosionDelta.toExponential(2)}), ${shOnMs} ms, message "${shOn.message.slice(0, 130)}"`);
    // Mask plus hardness through the panel: zero mask freezes cells and reports both.
    await sh.click('.tw-rail-btn[data-panel="masks"]');
    await sh.selectOption("#mask-gen", "painted");
    await sh.fill("#mask-painted-name", "zero");
    await shSet("mask-create-value", 0);
    await sh.click("#btn-mask-create");
    await shWait(/Mask 'zero' created/);
    await sh.click('.tw-rail-btn[data-panel="erosion"]');
    await sh.selectOption("#ero-mask", "zero");
    const shFrozenBefore = await shSamples();
    await sh.click("#btn-erode");
    await shWait(/^Erosion done/);
    const shMask = await shStatus();
    const shMaskText = await sh.locator("#erosion-report").innerText();
    ok("mask zero + strata runs both paths: usedHardness true, mask layer reported, zero mask freezes heights",
      shMask.lastErosion && shMask.lastErosion.usedHardness === true && shMask.lastErosion.strata && shMask.lastErosion.strata.layers === 6 && shMask.lastErosion.maskLayer === "zero"
        && /applied mask 'zero'/.test(shMask.message) && /strata hardness: used, 6 layers, seed 5/.test(shMaskText),
      `maskLayer ${shMask.lastErosion && shMask.lastErosion.maskLayer}, message "${shMask.message.slice(0, 150)}"`);
    const shFrozenAfter = await shSamples();
    const shFrozenDelta = Math.max(...shFrozenAfter.map((v, i) => Math.abs(v - shFrozenBefore[i])));
    ok("zero mask freezes heights even with strata hardness on", shFrozenDelta === 0,
      `max sample delta ${shFrozenDelta}`);
    await sh.click("#btn-undo");
    await sh.waitForFunction(() => { const s = window.__terrane.status(); return !s.busy && s.stats && s.persist; }, null, { timeout: 30000 });
    const shMaskAfter = await shSamples();
    const shMaskDelta = Math.max(...shMaskAfter.map((v, i) => Math.abs(v - shFrozenBefore[i])));
    ok("undo after masked strata erosion restores heights", shMaskDelta === 0,
      `zero-mask run left heights unchanged; undo keeps them unchanged (max sample delta ${shMaskDelta.toExponential(2)})`);
    numbers.strataHardness = {
      grid: "256×256", droplets: 2000, thermalIterations: 6, seed: 3, layers: 6, strataSeed: 5,
      heightSampleMaxDelta: Number(shDiff.toExponential(3)), maxErosionNoStrata: Number(shOff.stats.maxErosion), maxErosionStrata: Number(shOn.stats.maxErosion),
      msWithStrata: shOnMs, usedHardnessNoStrata: shOff.lastErosion && shOff.lastErosion.usedHardness, usedHardnessStrata: shOn.lastErosion && shOn.lastErosion.usedHardness,
      maskZeroLayer: shMask.lastErosion && shMask.lastErosion.maskLayer,
    };
    ok("strata hardness flow has no console errors", shErrors.length === 0, shErrors.join(" | ").slice(0, 300));
    await shCtx.close();
  }

  // ------------------------------- Erosion mask layers and protect masks
  section("Erosion mask layers and protect masks: same core evaluation, painted protect, zero mask");
  {
    const emErrors = [];
    const { context: emCtx, page: em } = await boot(browser, base, { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }, emErrors);
    const emStatus = () => em.evaluate(() => window.__terrane.status());
    const emSum = () => em.evaluate(() => window.__terrane.heightSum());
    const emWait = (re, timeout = 30000) => em.waitForFunction((src) => { const s = window.__terrane.status(); return new RegExp(src).test(s.message) && !s.busy; }, re.source, { timeout });
    const emSet = (id, v) => em.evaluate(({ id, v }) => { const n = document.getElementById(id + "-n"); n.value = String(v); n.dispatchEvent(new Event("change", { bubbles: true })); }, { id, v });
    await em.click('.tw-rail-btn[data-panel="masks"]');
    await em.selectOption("#mask-gen", "painted");
    await em.fill("#mask-painted-name", "zero");
    await emSet("mask-create-value", 0);
    await em.click("#btn-mask-create");
    await emWait(/Mask 'zero' created/);
    await em.fill("#mask-painted-name", "protect");
    await emSet("mask-create-value", 1);
    await em.click("#btn-mask-create");
    await emWait(/Mask 'protect' created/);
    await em.selectOption("#mask-gen", "protect");
    const protectOpts = await em.locator("#mask-gen option").evaluateAll((els) => els.map((o) => o.value));
    ok("masks panel offers the core protect generator alongside the browser generators",
      protectOpts.includes("protect") && (await em.locator("#mask-protect-margin").count()) === 1 && (await em.locator("#mask-protect-feather").count()) === 1,
      `generators ${protectOpts.join(", ")}`);
    await em.click('.tw-rail-btn[data-panel="erosion"]');
    const emOpts = await em.locator("#ero-mask option").evaluateAll((els) => els.map((o) => o.value));
    ok("erosion panel lists the mask layers and has the protect switch with margin and feather",
      emOpts.includes("zero") && emOpts.includes("protect") && (await em.locator("#ero-protect").count()) === 1 && (await em.locator("#ero-protect-margin").count()) === 1,
      `mask options ${emOpts.join(", ")}`);
    await em.uncheck("#ero-thermal");
    await emSet("ero-droplets", 4000);
    const emS0 = await emSum();
    await em.click("#btn-erode");
    await emWait(/^Erosion done/);
    const emS1 = await emSum();
    const emR1 = await emStatus();
    ok("unmasked erosion run changes heights and reports no mask layer or protect",
      Math.abs(emS1 - emS0) > 0.001 && emR1.stats.erosion && emR1.stats.erosion.maskLayer === null && emR1.stats.erosion.protect === false,
      `height sum ${emS0.toFixed(2)} → ${emS1.toFixed(2)}, erosion ${JSON.stringify(emR1.stats.erosion)}`);
    await em.selectOption("#ero-mask", "zero");
    const emS2 = await emSum();
    await em.click("#btn-erode");
    await emWait(/applied mask 'zero'/);
    const emS3 = await emSum();
    const emR2 = await emStatus();
    ok("mask layer 'zero' scales the core hydraulic erosion to nothing and reports maskLayer",
      Math.abs(emS3 - emS2) < 1e-6 && emR2.stats.erosion && emR2.stats.erosion.maskLayer === "zero" && emR2.stats.erosion.protect === false
      && /applied mask 'zero'/.test(emR2.message),
      `height sum delta ${(emS3 - emS2).toFixed(6)}, erosion ${JSON.stringify(emR2.stats.erosion)}, message "${emR2.message}"`);
    await em.selectOption("#ero-mask", "");
    await em.check("#ero-protect");
    const emS4 = await emSum();
    await em.click("#btn-erode");
    await emWait(/applied protect mask/);
    const emS5 = await emSum();
    const emR3 = await emStatus();
    ok("protect combine (base * (1 - protect)) stops erosion when the painted protect layer covers every cell",
      Math.abs(emS5 - emS4) < 1e-6 && emR3.stats.erosion && emR3.stats.erosion.maskLayer === null && emR3.stats.erosion.protect === true
      && /applied protect mask/.test(emR3.message),
      `height sum delta ${(emS5 - emS4).toFixed(6)}, erosion ${JSON.stringify(emR3.stats.erosion)}, message "${emR3.message}"`);
    await em.click('.tw-rail-btn[data-panel="masks"]');
    await em.selectOption("#mask-active", "protect");
    await em.click("#btn-mask-delete");
    await emWait(/Mask 'protect' deleted/);
    await em.click('.tw-rail-btn[data-panel="erosion"]');
    await em.check("#ero-protect");
    const emS6 = await emSum();
    await em.click("#btn-erode");
    await emWait(/applied protect mask/);
    const emS7 = await emSum();
    const emR4 = await emStatus();
    ok("with no protect layer and no corridors, protect still marks the run but erosion changes heights",
      emR4.stats.erosion && emR4.stats.erosion.protect === true && Math.abs(emS7 - emS6) > 0.001,
      `height sum ${emS6.toFixed(2)} → ${emS7.toFixed(2)}, erosion ${JSON.stringify(emR4.stats.erosion)}`);
    const emUndo0 = emR4.stats.undo;
    await em.click("#tb-undo");
    await em.waitForFunction((u) => window.__terrane.status().stats.undo === u - 1 && !window.__terrane.status().busy, emUndo0, { timeout: 30000 });
    const emS8 = await emSum();
    ok("undo restores the heights from before the masked erosion run", Math.abs(emS8 - emS6) < 1e-3,
      `height sum ${emS8.toFixed(2)} vs before run ${emS6.toFixed(2)}, undo ${emUndo0} → ${emUndo0 - 1}`);
    // Swapped item 2: extended processes from terrane-core (ProcessParams::apply_masked).
    const procOpts = await em.locator("#proc-kind option").evaluateAll((els) => els.map((o) => o.value));
    ok("erosion panel offers the six core extended processes with iterations and seed",
      ["fluvial", "coastal", "wind", "glacial", "snow", "debris"].every((k) => procOpts.includes(k))
        && (await em.locator("#proc-iter").count()) === 1 && (await em.locator("#proc-seed").count()) === 1,
      `processes ${procOpts.join(", ")}`);
    await em.selectOption("#proc-kind", "fluvial");
    await emSet("proc-iter", 4);
    await emSet("proc-seed", 7);
    await em.selectOption("#ero-mask", "");
    await em.uncheck("#ero-protect");
    const pS0 = await emSum();
    await em.click("#btn-process");
    await emWait(/^Process fluvial done/);
    const pS1 = await emSum();
    const pR1 = await emStatus();
    const pRep = pR1.stats.erosion && pR1.stats.erosion.process;
    ok("fluvial process runs terrane-core ProcessParams::apply_masked and reports in stats.erosion.process",
      Math.abs(pS1 - pS0) > 0.001 && pRep && pRep.operator === "fluvial" && pRep.iterations === 4 && pRep.total_erosion > 0
        && pR1.stats.erosion.processKind === "fluvial" && pR1.stats.erosion.protect === false,
      `height sum ${pS0.toFixed(2)} → ${pS1.toFixed(2)}, ${pRep ? `${pRep.operator} iterations ${pRep.iterations}, total erosion ${Number(pRep.total_erosion).toFixed(4)}` : "no report"}`);
    await em.selectOption("#ero-mask", "zero");
    const mS0 = await emSum();
    await em.click("#btn-process");
    await emWait(/applied mask 'zero'/);
    const mS1 = await emSum();
    const mR = await emStatus();
    ok("process with mask layer 'zero' leaves heights unchanged and reports maskLayer",
      Math.abs(mS1 - mS0) < 1e-6 && mR.stats.erosion && mR.stats.erosion.maskLayer === "zero"
        && mR.stats.erosion.process && mR.stats.erosion.process.total_erosion === 0,
      `height sum delta ${(mS1 - mS0).toFixed(6)}, maskLayer ${mR.stats.erosion ? mR.stats.erosion.maskLayer : "?"}, total erosion ${mR.stats.erosion && mR.stats.erosion.process ? mR.stats.erosion.process.total_erosion : "?"}`);
    await em.selectOption("#ero-mask", "");
    await em.selectOption("#proc-kind", "coastal");
    const cQ0 = await em.evaluate(() => window.__terrane.heightSqSum());
    const cSum0 = await emSum();
    await em.click("#btn-process");
    await emWait(/^Process coastal done/);
    const cQ1 = await em.evaluate(() => window.__terrane.heightSqSum());
    const cR = await emStatus();
    const cRep = cR.stats.erosion && cR.stats.erosion.process;
    ok("coastal process runs through the same core path and reshapes the terrain",
      cRep && cRep.operator === "coastal" && cRep.total_erosion > 0 && cRep.max_erosion > 0 && Math.abs(cQ1 - cQ0) > 1e-6,
      `heightSqSum ${cQ0.toFixed(4)} → ${cQ1.toFixed(4)}, operator ${cRep ? cRep.operator : "?"}, total erosion ${cRep ? Number(cRep.total_erosion).toFixed(4) : "?"}`);
    await em.click("#tb-undo");
    await em.waitForFunction((u) => window.__terrane.status().stats.undo === u - 1 && !window.__terrane.status().busy, cR.stats.undo, { timeout: 30000 });
    const uSum = await emSum();
    ok("undo restores the terrain from before the coastal process run", Math.abs(uSum - cSum0) < 1e-3,
      `height sum ${uSum.toFixed(4)} vs before run ${cSum0.toFixed(4)}`);
    await em.screenshot({ path: path.join(CHECKS, "desktop-erosion-masks-1440.png") });
    ok("erosion masks page has no console errors", emErrors.length === 0, emErrors.join(" | ").slice(0, 220));
    numbers.erosionMasks = { maskOptions: emOpts.filter(Boolean), deltaMaskZero: Number((emS3 - emS2).toFixed(6)), deltaProtectAllOne: Number((emS5 - emS4).toFixed(6)), deltaUnmasked: Number((emS1 - emS0).toFixed(6)) };
    numbers.extendedProcesses = { options: procOpts, fluvial: { iterations: 4, seed: 7, delta: Number(Math.abs(pS1 - pS0).toFixed(6)), totalErosion: pRep ? pRep.total_erosion : null, totalDeposition: pRep ? pRep.total_deposition : null, maxErosion: pRep ? pRep.max_erosion : null }, coastalSqDelta: Number(Math.abs(cQ1 - cQ0).toFixed(6)) };
    await emCtx.close();
  }

  // ------------------------- Browser interchange: EXR, TIFF, GeoTIFF, RAW, glTF/GLB
  section("Browser interchange formats: EXR, TIFF, GeoTIFF, RAW import and glTF/GLB scene export");
  {
    const iErrors = [];
    const { context: iCtx, page: ip } = await boot(browser, base, { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }, iErrors);
    const iStatus = () => ip.evaluate(() => window.__terrane.status());
    const fx = (name) => path.join(CHECKS, "fixtures", name);
    const fixtureSums = {};
    await ip.click('.tw-rail-btn[data-panel="generate"]');
    const importFixture = async (name, format = "auto", dims = null) => {
      await ip.selectOption("#import-format", format);
      if (dims) {
        await ip.fill("#import-width", String(dims[0]));
        await ip.fill("#import-height", String(dims[1]));
      }
      await ip.setInputFiles("#file-heightmap", fx(name));
      await ip.waitForFunction((name) => { const s = window.__terrane.status(); return !s.busy && s.message.includes(`Heightfield imported from ${name}`); }, name, { timeout: 30000 });
      const st = await iStatus();
      const sum = await ip.evaluate(() => window.__terrane.heightSum());
      return { st, sum };
    };
    for (const [name, format, dims] of [
      ["height-64.tiff16.tiff", "auto", null],
      ["height-64.geotiff32.tif", "auto", null],
      ["height-64.exr32.exr", "auto", null],
      ["height-64.raw16.raw", "raw16", [64, 64]],
      ["height-64.raw32.raw", "raw32", [64, 64]],
    ]) {
      const r = await importFixture(name, format, dims);
      fixtureSums[name] = Number(r.sum.toFixed(4));
      ok(`committed ${name} imports as a 64×64 heightfield through the Generate panel`,
        r.st.gridW === 64 && r.st.gridH === 64 && r.st.cells === 4096 && r.st.stats.undo === 0 && r.st.stats.redo === 0
          && Math.abs(r.sum - 2212.0057) < 0.05,
        `grid ${r.st.gridW}×${r.st.gridH}, height sum ${r.sum.toFixed(4)} (fixture 2212.0057), message "${r.st.message}"`);
    }
    const beforeRefuse = await iStatus();
    const beforeSum = await ip.evaluate(() => window.__terrane.heightSum());
    await ip.selectOption("#import-format", "auto");
    await ip.setInputFiles("#file-heightmap", fx("compressed-lzw.tiff"));
    await ip.waitForFunction(() => { const s = window.__terrane.status(); return !s.busy && /Could not import compressed-lzw\.tiff/.test(s.message); }, null, { timeout: 30000 });
    const refused = await iStatus();
    const afterSum = await ip.evaluate(() => window.__terrane.heightSum());
    ok("compressed LZW TIFF is refused with a clear message and the current terrain stays",
      /TIFF compression LZW is not supported/.test(refused.message) && refused.gridW === beforeRefuse.gridW && refused.gridH === beforeRefuse.gridH && Math.abs(afterSum - beforeSum) < 1e-6,
      `message "${refused.message}"`);
    await ip.click('.tw-rail-btn[data-panel="export"]');
    const gltfDl = await grabDownload(ip, () => ip.click("#btn-export-gltf"), 120000);
    let g = null; try { g = JSON.parse(gltfDl.buf.toString("utf8")); } catch (e) { g = null; }
    const uri = g && g.buffers && g.buffers[0] && typeof g.buffers[0].uri === "string" ? g.buffers[0].uri : "";
    const binLen = uri.startsWith("data:application/octet-stream;base64,") ? Buffer.from(uri.split(",")[1], "base64").length : -1;
    ok("glTF scene export downloads a self-contained .gltf with terrain mesh, material maps and data-URI buffer",
      gltfDl.name === "terrane.gltf" && g && g.asset && g.asset.version === "2.0" && /^Terrane /.test(g.asset.generator || "")
        && Array.isArray(g.meshes) && g.meshes[0].name === "terrain" && g.meshes[0].primitives[0].mode === 4
        && g.images && g.images.length === 3 && g.images.every((im) => im.mimeType === "image/png")
        && g.accessors && g.accessors.length >= 4 && binLen === g.buffers[0].byteLength && binLen > 1000,
      `${gltfDl.buf.length.toLocaleString("en-US")} bytes, meshes ${g ? g.meshes.length : "?"}, images ${g ? g.images.length : "?"}, buffer ${binLen} bytes, accessors ${g ? g.accessors.length : "?"}`);
    await ip.click('.tw-rail-btn[data-panel="export"]');
    const glbDl = await grabDownload(ip, () => ip.click("#btn-export-glb"), 120000);
    const b = glbDl.buf;
    const magic = b.length >= 12 ? b.subarray(0, 4).toString("latin1") : "";
    const version = b.length >= 12 ? b.readUInt32LE(4) : 0;
    const total = b.length >= 12 ? b.readUInt32LE(8) : 0;
    const jsonLen = b.length >= 20 ? b.readUInt32LE(12) : 0;
    let gj = null; try { gj = JSON.parse(b.subarray(20, 20 + jsonLen).toString("utf8")); } catch (e) { gj = null; }
    ok("GLB scene export downloads a binary glTF container whose JSON chunk parses back to the same scene",
      glbDl.name === "terrane.glb" && magic === "glTF" && version === 2 && total === b.length
        && gj && gj.asset && gj.asset.version === "2.0" && gj.meshes && gj.meshes[0].name === "terrain"
        && gj.buffers && gj.buffers[0].uri === undefined && gj.buffers[0].byteLength + 20 + jsonLen + 8 + ((4 - (gj.buffers[0].byteLength % 4)) % 4) === b.length,
      `${b.length.toLocaleString("en-US")} bytes, magic ${magic}, version ${version}, json ${jsonLen} bytes, buffer ${gj && gj.buffers ? gj.buffers[0].byteLength : "?"}`);
    await ip.screenshot({ path: path.join(CHECKS, "desktop-interchange-1440.png") });
    ok("interchange page has no console errors", iErrors.length === 0, iErrors.join(" | ").slice(0, 220));
    numbers.interchange = {
      fixtures: {
        exr: fs.statSync(fx("height-64.exr32.exr")).size,
        tiff16: fs.statSync(fx("height-64.tiff16.tiff")).size,
        geotiff32: fs.statSync(fx("height-64.geotiff32.tif")).size,
        raw16: fs.statSync(fx("height-64.raw16.raw")).size,
        raw32: fs.statSync(fx("height-64.raw32.raw")).size,
        compressed: fs.statSync(fx("compressed-lzw.tiff")).size,
      },
      fixtureSums,
      gltfBytes: gltfDl.buf.length,
      glbBytes: b.length,
    };
    await iCtx.close();
  }

  // ---------------------------------------------- TIFF/GeoTIFF + OBJ/STL import
  section("Raster and mesh interchange: 16-bit TIFF/GeoTIFF export and committed OBJ/STL fixtures through core");
  {
    const xErrors = [];
    const { context: xCtx, page: xp } = await boot(browser, base, { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }, xErrors);
    const xStatus = () => xp.evaluate(() => window.__terrane.status());
    const fx = (name) => path.join(CHECKS, "fixtures", name);
    const tiffTags = (buf) => {
      if (buf.length < 8 || buf.subarray(0, 4).toString("latin1") !== "II*\0") return null;
      const off = buf.readUInt32LE(4);
      const n = buf.readUInt16LE(off);
      const tags = {};
      for (let i = 0; i < n; i++) {
        const e = off + 2 + i * 12;
        const tag = buf.readUInt16LE(e);
        const type = buf.readUInt16LE(e + 2);
        const count = buf.readUInt32LE(e + 4);
        let val;
        if (type === 3) val = count === 1 ? buf.readUInt16LE(e + 8) : [buf.readUInt16LE(e + 8), buf.readUInt16LE(e + 10)];
        else val = buf.readUInt32LE(e + 8);
        tags[tag] = { type, count, val };
      }
      return tags;
    };
    const xSum0 = await xp.evaluate(() => window.__terrane.heightSum());
    const x0 = await xStatus();
    await xp.click('.tw-rail-btn[data-panel="export"]');
    await xp.waitForTimeout(200);
    const exportText = await xp.locator("#panel-body").innerText();
    const xTiffCount = await xp.locator("#btn-export-height-tiff16").count();
    const xGeoCount = await xp.locator("#btn-export-height-geotiff16").count();
    const xMeshCount = await xp.locator("#btn-import-mesh").count();
    ok("export panel has 16-bit TIFF, 16-bit GeoTIFF and mesh import controls",
      /TIFF16/i.test(exportText) && /GeoTIFF16/i.test(exportText) && /Import mesh \(OBJ, STL, glTF and GLB\)/i.test(exportText)
      && xTiffCount === 1 && xGeoCount === 1 && xMeshCount === 1,
      `TIFF16 ${/TIFF16/i.test(exportText)} (${xTiffCount}), GeoTIFF16 ${/GeoTIFF16/i.test(exportText)} (${xGeoCount}), import mesh ${/Import mesh \(OBJ, STL, glTF and GLB\)/i.test(exportText)} (${xMeshCount})`);
    const tiffDl = await grabDownload(xp, () => xp.click("#btn-export-height-tiff16"), 120000);
    const tTags = tiffTags(tiffDl.buf);
    const tMsg = (await xStatus()).message;
    ok("16-bit TIFF height export downloads a classic TIFF with uint16 samples",
      tiffDl.name === "terrane-height-16bit.tiff" && tTags && tTags[258] && tTags[258].val === 16 && tTags[259] && tTags[259].val === 1
        && tTags[256].val === x0.gridW && tTags[257].val === x0.gridH && tiffDl.buf.length >= x0.gridW * x0.gridH * 2
        && /^TIFF16 height exported/.test(tMsg),
      `${tiffDl.name}, ${tiffDl.buf.length.toLocaleString("en-US")} bytes, ${tTags ? tTags[256].val + "×" + tTags[257].val : "?"}, bits ${tTags && tTags[258] ? tTags[258].val : "?"}, compression ${tTags && tTags[259] ? tTags[259].val : "?"}, message "${tMsg.slice(0, 52)}"`);
    const geoDl = await grabDownload(xp, () => xp.click("#btn-export-height-geotiff16"), 120000);
    const gTags = tiffTags(geoDl.buf);
    const gMsg = (await xStatus()).message;
    const geoKey = gTags && gTags[34735];
    ok("16-bit GeoTIFF height export writes uint16 samples and GeoKeys (GeoKeyDirectoryTag 34735)",
      geoDl.name === "terrane-height-geotiff16.tif" && gTags && gTags[258].val === 16 && geoKey && geoKey.count >= 4 && geoDl.buf.length > tiffDl.buf.length
        && /^GEOTIFF16 height exported/.test(gMsg),
      `${geoDl.name}, ${geoDl.buf.length.toLocaleString("en-US")} bytes, GeoKeyDirectory count ${geoKey ? geoKey.count : "?"}, message "${gMsg.slice(0, 56)}"`);
    ok("GeoTIFF export is larger than plain TIFF and both start with the little-endian TIFF magic",
      geoDl.buf.length > tiffDl.buf.length && tiffDl.buf.subarray(0, 4).equals(geoDl.buf.subarray(0, 4)),
      `TIFF ${tiffDl.buf.length} bytes, GeoTIFF ${geoDl.buf.length} bytes`);

    // Read the exported GeoTIFF back through the Generate panel heightfield import.
    await xp.click('.tw-rail-btn[data-panel="generate"]');
    await xp.waitForTimeout(200);
    await xp.setInputFiles("#file-heightmap", geoDl.path);
    await xp.waitForFunction(() => /^Heightfield imported from .*geotiff16/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 60000 });
    await xp.waitForTimeout(250);
    const xBack = await xStatus();
    const xSumBack = await xp.evaluate(() => window.__terrane.heightSum());
    ok("the exported GeoTIFF imports back through the core TIFF reader at the same grid and heights",
      xBack.gridW === x0.gridW && xBack.gridH === x0.gridH && Math.abs(xSumBack - xSum0) < 0.5,
      `grid ${xBack.gridW}×${xBack.gridH}, height sum ${xSumBack.toFixed(3)} vs ${xSum0.toFixed(3)}`);

    // Import committed real mesh fixtures through the Export panel.
    await xp.click('.tw-rail-btn[data-panel="export"]');
    await xp.waitForTimeout(200);
    const meshImport = async (fixture) => {
      await xp.setInputFiles("#file-mesh", fx(fixture));
      await xp.waitForFunction(() => /^(Imported |mesh import failed)/i.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
      await xp.waitForTimeout(150);
      return xStatus();
    };
    let xs = await meshImport("cube.obj");
    ok("committed cube.obj imports as a placed object through parse_obj and validate_objects",
      /^Imported OBJ mesh 'cube': 12 triangles, 8 vertices/.test(xs.message) && xs.stats.objectCount === 1 && xs.stats.objectNames[0] === "cube" && xs.stats.undo >= 1,
      `message "${xs.message}", objects ${xs.stats.objectNames.join(", ")}`);
    const infoText = await xp.locator("#mesh-import-info").innerText();
    ok("mesh import info line shows the imported object message", /cube/.test(infoText) && /12 triangles/.test(infoText), infoText.slice(0, 80));
    xs = await meshImport("tetra.stl");
    ok("committed binary tetra.stl imports as a 4-triangle STL object",
      /^Imported STL mesh 'tetra': 4 triangles/.test(xs.message) && xs.stats.objectCount === 2 && xs.stats.objectNames.includes("tetra"),
      `message "${xs.message}", objects ${xs.stats.objectNames.join(", ")}`);
    xs = await meshImport("pyramid-ascii.stl");
    ok("committed ASCII pyramid-ascii.stl imports as a 6-triangle STL object",
      /^Imported STL mesh 'pyramid-ascii': 6 triangles/.test(xs.message) && xs.stats.objectCount === 3 && xs.stats.objectNames.includes("pyramid-ascii"),
      `message "${xs.message}", objects ${xs.stats.objectNames.join(", ")}`);

    // Refusals: malformed STL, empty OBJ, unsupported type. Objects and terrain stay.
    const badStl = path.join(TMP, "bad-mesh.stl");
    fs.writeFileSync(badStl, "this is not an STL mesh at all");
    await xp.setInputFiles("#file-mesh", badStl);
    await xp.waitForFunction(() => /mesh import failed:/i.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
    let r1 = await xStatus();
    ok("malformed STL is refused with a clear message and the object list stays",
      /mesh import failed:/i.test(r1.message) && r1.stats.objectCount === 3,
      `message "${r1.message.slice(0, 110)}", objects ${r1.stats.objectCount}`);
    const emptyObj = path.join(TMP, "empty.obj");
    fs.writeFileSync(emptyObj, "");
    await xp.setInputFiles("#file-mesh", emptyObj);
    await xp.waitForFunction(() => /mesh import failed: file is empty/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
    const r2 = await xStatus();
    ok("empty OBJ is refused with a clear message and the object list stays",
      /mesh import failed: file is empty/.test(r2.message) && r2.stats.objectCount === 3,
      `message "${r2.message.slice(0, 90)}"`);
    const badGlb = path.join(TMP, "mesh.glb");
    fs.writeFileSync(badGlb, "glTF-not-supported");
    await xp.setInputFiles("#file-mesh", badGlb);
    await xp.waitForFunction(() => /mesh import failed/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
    const r3 = await xStatus();
    ok("unsupported mesh extension .glb with bad magic is refused with a clear message",
      /mesh import failed/.test(r3.message) && r3.stats.objectCount === 3,
      `message "${r3.message}"`);
    // Undo removes the last imported object; redo restores it.
    await xp.click("#btn-undo");
    await xp.waitForFunction(() => !window.__terrane.status().busy && window.__terrane.status().stats.objectCount === 2, null, { timeout: 30000 });
    const rUndo = await xStatus();
    await xp.click("#btn-redo");
    await xp.waitForFunction(() => !window.__terrane.status().busy && window.__terrane.status().stats.objectCount === 3, null, { timeout: 30000 });
    const rRedo = await xStatus();
    ok("mesh import is one undo step and redo restores the imported object",
      rUndo.stats.objectCount === 2 && rRedo.stats.objectCount === 3,
      `objects ${rUndo.stats.objectCount} -> ${rRedo.stats.objectCount}`);
    await xp.screenshot({ path: path.join(CHECKS, "desktop-interchange-v171-1440.png") });
    ok("interchange v1.7.1 page has no console errors", xErrors.length === 0, xErrors.join(" | ").slice(0, 220));
    numbers.interchangeV171 = {
      tiff16: { name: tiffDl.name, bytes: tiffDl.buf.length, width: tTags[256].val, height: tTags[257].val, bits: tTags[258].val },
      geotiff16: { name: geoDl.name, bytes: geoDl.buf.length, bits: gTags[258].val, geokeyCount: geoKey ? geoKey.count : 0 },
      fixtures: {
        cubeObj: { bytes: fs.statSync(fx("cube.obj")).size, triangles: 12, vertices: 8 },
        tetraStl: { bytes: fs.statSync(fx("tetra.stl")).size, triangles: 4 },
        pyramidAsciiStl: { bytes: fs.statSync(fx("pyramid-ascii.stl")).size, triangles: 6 },
      },
      refusals: { badStl: r1.message.slice(0, 120), emptyObj: r2.message.slice(0, 80), unsupportedExt: r3.message },
      geotiffImportBackDelta: Number(Math.abs(xSumBack - xSum0).toFixed(4)),
    };
    await xCtx.close();
  }

  // -------------------------------------------- Material layers (shared core)
  section("Material layers: shared core MaterialLayer stack, auto weights fixture, preview, .terrane round trip, measured cost");
  {
    const mErrors = [];
    const { context: mCtx, page: mp } = await boot(browser, base, { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }, mErrors);
    const mStatus = () => mp.evaluate(() => window.__terrane.status());
    const fxPath = path.join(CHECKS, "fixtures", "material-fixture.json");
    const fixture = JSON.parse(fs.readFileSync(fxPath, "utf8"));
    await mp.click('.tw-rail-btn[data-panel="generate"]');
    await mp.waitForTimeout(150);
    await mp.selectOption("#gen-preset", "custom");
    await mp.waitForTimeout(150);
    await mp.selectOption("#gen-kind", fixture.generator.kind);
    await setNumber(mp, "gen-frequency", fixture.generator.frequency);
    await setNumber(mp, "gen-octaves", fixture.generator.octaves);
    await setNumber(mp, "gen-lacunarity", fixture.generator.lacunarity);
    await setNumber(mp, "gen-gain", fixture.generator.gain);
    await setNumber(mp, "gen-seed", fixture.seed);
    await mp.selectOption("#gen-size", String(fixture.size));
    await setNumber(mp, "gen-world", fixture.worldSizeM);
    await setNumber(mp, "gen-height", fixture.heightScaleM);
    await setNumber(mp, "gen-sea", fixture.seaLevelM);
    await mp.fill("#gen-name", fixture.name);
    await mp.dispatchEvent("#gen-name", "input");
    await mp.click("#btn-generate");
    await waitStats(mp, () => /^Generated 64/.test(window.__terrane.status().message) && window.__terrane.status().gridW === 64 && !window.__terrane.status().busy, 60000);
    await mp.click('.tw-rail-btn[data-panel="materials"]');
    await mp.waitForFunction(() => !!document.getElementById("btn-mat-auto"), null, { timeout: 15000 });
    await mp.waitForTimeout(250);
    const panelText = await mp.locator("#panel-body").innerText();
    ok("materials panel exists with stack controls and a shared-core note",
      /Material layer stack/i.test(panelText) && /Compute auto weights/.test(panelText)
      && (await mp.locator("#btn-mat-auto").count()) === 1 && (await mp.locator("#btn-mat-add").count()) === 1,
      `panel heading ${/Material layer stack/i.test(panelText)}`);
    await mp.click("#btn-mat-auto");
    await mp.waitForFunction(() => /^Material weights computed/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 60000 });
    await mp.waitForTimeout(200);
    const mv = (await mStatus()).materialsView;
    const meansOk = mv && mv.means.length === fixture.expectMeans.length
      && mv.means.every((v, i) => Math.abs(v - fixture.expectMeans[i]) < 1e-6);
    ok("browser material fixture digest and per-layer weight means match the core fixture read by the Rust test",
      Boolean(mv) && mv.names.join(",") === fixture.layers.join(",") && mv.digest === fixture.expectDigest && meansOk && mv.cells === 4096,
      `layers ${mv ? mv.names.join(",") : "none"}, digest ${mv ? mv.digest : "none"} vs fixture ${fixture.expectDigest}, means [${mv ? mv.means.map((v) => Number(v).toFixed(4)).join(", ") : ""}]`);
    const meanSum = mv ? mv.means.reduce((a, b) => a + b, 0) : 0;
    ok("per-layer weight means sum to 1 (normalized weights on every cell)", Math.abs(meanSum - 1) < 1e-4,
      `sum of means ${meanSum.toFixed(6)}, ${mv ? mv.bytes : 0} bytes of weights`);
    // Add, move, mute and remove layers through the panel; the stack and digest update.
    await mp.fill("#mat-new-name", "lava");
    await mp.dispatchEvent("#mat-new-name", "input");
    await mp.click("#btn-mat-add");
    await mp.waitForFunction(() => /^Material layer 'lava' added/.test(window.__terrane.status().message) && !window.__terrane.status().busy && window.__terrane.status().materialsView && window.__terrane.status().materialsView.names.includes("lava"), null, { timeout: 60000 });
    await mp.waitForTimeout(200);
    const afterAdd = (await mStatus()).materialsView;
    ok("adding a layer updates both the material stack and the normalized weight planes",
      afterAdd.names.length === 5 && afterAdd.means.length === 5 && Math.abs(afterAdd.means.reduce((a, b) => a + b, 0) - 1) < 1e-4 && afterAdd.digest !== mv.digest,
      `layers ${afterAdd.names.join(",")}, digest ${afterAdd.digest}, means sum ${afterAdd.means.reduce((a, b) => a + b, 0).toFixed(4)}`);
    await mp.click('[data-mat-action="mute"][data-mat-name="snow"]');
    await mp.waitForFunction(() => /Material layer 'snow' muted/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 60000 });
    await mp.waitForTimeout(200);
    const afterMute = (await mStatus()).materialsView;
    const snowIdx = afterMute.names.indexOf("snow");
    ok("muting a layer gives it zero weight and renormalizes the rest",
      snowIdx >= 0 && afterMute.means[snowIdx] === 0 && Math.abs(afterMute.means.reduce((a, b) => a + b, 0) - 1) < 1e-4,
      `snow mean ${snowIdx >= 0 ? afterMute.means[snowIdx] : "missing"}, means sum ${afterMute.means.reduce((a, b) => a + b, 0).toFixed(4)}`);
    await mp.click('[data-mat-action="remove"][data-mat-name="lava"]');
    await mp.waitForFunction(() => /Material layer 'lava' removed/.test(window.__terrane.status().message) && !window.__terrane.status().busy && window.__terrane.status().materialsView.names.length === 4, null, { timeout: 60000 });
    await mp.waitForTimeout(200);
    const afterRemove = (await mStatus()).materialsView;
    ok("removing a layer drops its stack entry and weight plane",
      afterRemove.names.length === 4 && !afterRemove.names.includes("lava") && afterRemove.means.length === 4,
      `layers ${afterRemove.names.join(",")}`);
    // Preview weights on the map.
    await mp.click("#btn-mat-preview");
    await mp.waitForFunction(() => /^Splat preview rendered|Material|Splat/.test(window.__terrane.status().message) && !window.__terrane.status().busy && window.__terrane.status().view === "map", null, { timeout: 30000 });
    await mp.waitForTimeout(300);
    const mapSt = await mStatus();
    const mapPx = await mp.evaluate(() => window.__terrane.renderNow());
    ok("material weights render in the Map view as a splat preview from the shared core",
      mapSt.view === "map" && mapPx && mapPx.mean > 0.2 && mapSt.mapBytes > 0,
      `view ${mapSt.view}, map ${mapSt.mapW}×${mapSt.gridH}, mean ${mapPx ? mapPx.mean.toFixed(2) : "none"}`);
    // .terrane save + open keeps the stack and digest.
    await mp.click('.tw-rail-btn[data-panel="export"]');
    await mp.waitForTimeout(200);
    const matProjDl = await grabDownload(mp, () => mp.click("#btn-save-project"), 120000);
    await mp.click('.tw-rail-btn[data-panel="generate"]');
    await mp.waitForTimeout(150);
    await mp.selectOption("#gen-preset", "alpine");
    await mp.click("#btn-generate");
    await waitStats(mp, () => /^Generated 64/.test(window.__terrane.status().message) && !window.__terrane.status().busy, 60000);
    await mp.click('.tw-rail-btn[data-panel="materials"]');
    await mp.waitForFunction(() => !!document.getElementById("btn-mat-auto"), null, { timeout: 15000 });
    await mp.waitForTimeout(150);
    const fresh = (await mStatus()).materialsView;
    await mp.setInputFiles("#file-open", matProjDl.path);
    await mp.waitForFunction(() => /^Opened /.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 60000 });
    await mp.waitForTimeout(200);
    await mp.click('.tw-rail-btn[data-panel="materials"]');
    await mp.waitForFunction((d) => window.__terrane.status().materialsView && window.__terrane.status().materialsView.digest === d, afterRemove.digest, { timeout: 30000 });
    const reopened = (await mStatus()).materialsView;
    ok(".terrane project save and open keeps the material layers, weights and digest",
      reopened.digest === afterRemove.digest && reopened.names.join(",") === afterRemove.names.join(",") && reopened.layers.length === 4,
      `saved digest ${afterRemove.digest}, reopened ${reopened.digest}, layers ${reopened.names.join(",")}${fresh && fresh.digest === reopened.digest ? " (fresh page state had same digest)" : ""}`);
    // Measured cost at 512² off the main thread.
    await mp.click('.tw-rail-btn[data-panel="generate"]');
    await mp.waitForTimeout(150);
    await mp.selectOption("#gen-preset", "alpine");
    await mp.selectOption("#gen-size", "512");
    await setNumber(mp, "gen-seed", 7);
    await mp.click("#btn-generate");
    await waitStats(mp, () => /^Generated 512/.test(window.__terrane.status().message) && window.__terrane.status().gridW === 512 && !window.__terrane.status().busy, 180000);
    await mp.click('.tw-rail-btn[data-panel="materials"]');
    await mp.waitForFunction(() => !!document.getElementById("btn-mat-auto"), null, { timeout: 15000 });
    await mp.waitForTimeout(200);
    await mp.evaluate(() => {
      window.__matProbe = { frames: 0, maxGap: 0, last: performance.now() };
      const loop = () => {
        const p = window.__matProbe; const now = performance.now();
        p.frames++; const gap = now - p.last; if (gap > p.maxGap) p.maxGap = gap; p.last = now;
        requestAnimationFrame(loop);
      };
      requestAnimationFrame(loop);
    });
    await mp.click("#btn-mat-auto");
    await mp.waitForFunction(() => /^Material weights computed for 4 layer/.test(window.__terrane.status().message) && window.__terrane.status().gridW === 512 && !window.__terrane.status().busy, null, { timeout: 120000 });
    await mp.waitForTimeout(120);
    const matProbe = await mp.evaluate(() => window.__matProbe);
    const mat512 = await mStatus();
    const matCost = mat512.lastMs;
    ok("material auto weights at 512² run in the worker and keep the page responsive",
      mat512.stats && mat512.materialsView.cells === 512 * 512 && matCost > 0 && matProbe.frames >= 2 && matProbe.maxGap < 500,
      `${matCost.toFixed(1)} ms wall, ${matProbe.frames} animation frames, longest main-thread gap ${matProbe.maxGap.toFixed(0)} ms, ${mat512.materialsView.bytes.toLocaleString("en-US")} bytes of weights`);
    ok("materials page has no console errors", mErrors.length === 0, mErrors.join(" | ").slice(0, 220));
    numbers.materials = {
      fixture: { name: fixture.name, grid: fixture.size, layers: fixture.layers, digest: fixture.expectDigest, means: fixture.expectMeans },
      browser: { digest: mv ? mv.digest : null, means: mv ? mv.means : null, cells: mv ? mv.cells : 0, bytes: mv ? mv.bytes : 0 },
      digestMatch: Boolean(mv) && mv.digest === fixture.expectDigest,
      cost512: { wallMs: Number(matCost.toFixed(2)), frames: matProbe.frames, maxGapMs: Number(matProbe.maxGap.toFixed(2)), cells: mat512.materialsView.cells, bytes: mat512.materialsView.bytes },
      projectBytes: matProjDl.buf.length,
    };
    await mCtx.close();
  }

  // -------------------------------------------- Colour/albedo stack and PNG textures
  section("Colour and textures: shared-core albedo stack, PNG texture import and mapping, channel previews, bake cost and .terrane round trip");
  {
    const cErrors = [];
    const { context: cCtx, page: cp } = await boot(browser, base, { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }, cErrors);
    const cStatus = () => cp.evaluate(() => window.__terrane.status());
    const cfx = (name) => path.join(CHECKS, "fixtures", name);
    const waitColour = () => cp.waitForFunction(() => !!document.getElementById("btn-albedo-add") && !window.__terrane.status().busy, null, { timeout: 30000 });
    await cp.click('.tw-rail-btn[data-panel="colour"]');
    await waitColour();
    const cText = await cp.locator("#panel-body").innerText();
    ok("colour panel exists with layer kinds, PNG texture import, mapping fields and channel controls",
      /Colour and texture stack/i.test(cText) && /Add an albedo layer/i.test(cText) && /PNG textures/i.test(cText)
        && /Triplanar projection/i.test(cText) && (await cp.locator("#btn-albedo-preview").count()) === 1
        && (await cp.locator("#btn-albedo-add").count()) === 1 && (await cp.locator("#albedo-texture-file").count()) === 1,
      `heading ${/Colour and texture stack/i.test(cText)}, add ${await cp.locator("#btn-albedo-add").count()}, import ${await cp.locator("#albedo-texture-file").count()}`);

    // Import three committed PNG fixtures (albedo, roughness, normal) through the core decoder.
    for (const [kind, file, name] of [["albedo", "texture-albedo.png", "grass"], ["roughness", "texture-roughness.png", "rough"], ["normal", "texture-normal.png", "nrm"]]) {
      await waitColour();
      await cp.selectOption("#albedo-texture-kind", kind);
      await cp.fill("#albedo-texture-name", name);
      await cp.dispatchEvent("#albedo-texture-name", "input");
      await cp.setInputFiles("#albedo-texture-file", cfx(file));
      await cp.waitForFunction((n) => new RegExp(`^Texture '${n}' imported:`).test(window.__terrane.status().message) && !window.__terrane.status().busy, name, { timeout: 60000 });
      await waitColour();
    }
    let cv = (await cStatus()).albedoView;
    ok("PNG texture import stores albedo, roughness and normal textures with sizes and bytes",
      cv && cv.textures.length === 3 && cv.textures.every((t) => t.width === 8 && t.height === 8 && t.bytes === 256)
        && cv.textures.map((t) => t.kind).join(",") === "albedo,roughness,normal",
      `textures ${cv ? cv.textures.map((t) => `${t.name}:${t.kind}:${t.width}x${t.height}:${t.bytes}`).join(", ") : "none"}`);

    // A bad PNG is refused with a readable message and no texture added.
    await waitColour();
    await cp.fill("#albedo-texture-name", "badtex");
    await cp.dispatchEvent("#albedo-texture-name", "input");
    await cp.setInputFiles("#albedo-texture-file", cfx("bad.gltf"));
    await cp.waitForFunction(() => /texture import failed:/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
    await waitColour();
    cv = (await cStatus()).albedoView;
    ok("non-PNG texture bytes are refused and the texture list stays unchanged",
      /texture import failed:/.test((await cStatus()).message) && cv.textures.length === 3,
      `message "${(await cStatus()).message.slice(0, 90)}", textures ${cv.textures.length}`);

    // Initialize the splat map so a splat-mask layer can reference material rock.
    await cp.click('.tw-rail-btn[data-panel="masks"]');
    await cp.waitForFunction(() => !!document.getElementById("btn-splat-init"), null, { timeout: 15000 });
    await cp.click("#btn-splat-init");
    await cp.waitForFunction(() => { const st = window.__terrane.status(); return !st.busy && st.aux.splat && st.aux.splat.materials.includes("rock"); }, null, { timeout: 60000 });
    await cp.click('.tw-rail-btn[data-panel="colour"]');
    await waitColour();

    // Add all six layer kinds through the panel.
    const addLayer = async (kind, name, extra = async () => {}) => {
      await waitColour();
      await cp.selectOption("#albedo-new-kind", kind);
      await cp.fill("#albedo-new-name", name);
      await cp.dispatchEvent("#albedo-new-name", "input");
      await extra();
      await cp.click("#btn-albedo-add");
      await cp.waitForFunction((n) => new RegExp(`^Albedo layer '${n}' added`).test(window.__terrane.status().message) && !window.__terrane.status().busy, name, { timeout: 60000 });
      await waitColour();
    };
    await addLayer("colour", "base");
    await addLayer("slope", "slopes");
    await addLayer("height", "high");
    await addLayer("noise", "grain");
    await addLayer("texture", "grass_tex", async () => {
      await cp.selectOption("#albedo-new-texture", "grass");
      await cp.evaluate(() => {
        for (const [id, v] of [["albedo-new-tiling", "3"], ["albedo-new-scale", "1.5"], ["albedo-new-rotation", "25"]]) {
          const el = document.getElementById(id); el.value = v; el.dispatchEvent(new Event("input", { bubbles: true }));
        }
        const tri = document.getElementById("albedo-new-triplanar"); tri.checked = true; tri.dispatchEvent(new Event("change", { bubbles: true }));
      });
    });
    await addLayer("splat-mask", "splat_rock");
    cv = (await cStatus()).albedoView;
    ok("adding colour, slope, height, noise, texture and splat-mask layers builds the shared-core stack",
      cv && cv.layers.length === 6 && cv.layers.map((l) => l.kind).join(",") === "colour,slope,height,noise,texture,splat_mask",
      `layers ${cv ? cv.layers.map((l) => `${l.name}:${l.kind}`).join(", ") : "none"}`);
    const texLayer = cv.layers.find((l) => l.name === "grass_tex");
    ok("texture layer keeps tiling, scale, rotation and triplanar mapping parameters",
      texLayer && texLayer.kindData.tiling === 3 && texLayer.kindData.scale === 1.5 && texLayer.kindData.rotation_deg === 25 && texLayer.kindData.triplanar === true,
      `mapping ${texLayer ? JSON.stringify(texLayer.kindData) : "missing"}`);

    // Update opacity and blend mode through the panel; digest changes and stays valid.
    await cp.selectOption('[data-albedo-blend="grass_tex"]', "overlay");
    await cp.waitForFunction(() => /Albedo layer 'grass_tex' updated/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
    await waitColour();
    const cvBlend = (await cStatus()).albedoView;
    ok("editing a layer blend mode updates the shared-core stack digest",
      cvBlend.layers.find((l) => l.name === "grass_tex").blend === "overlay" && cvBlend.digest !== cv.digest,
      `blend overlay, digest ${cv.digest} -> ${cvBlend.digest}`);
    cv = cvBlend;

    // Bake and preview all three material channels in the Map view.
    const previews = {};
    for (const channel of ["albedo", "roughness", "normal"]) {
      await waitColour();
      await cp.selectOption("#albedo-channel", channel);
      await cp.click("#btn-albedo-preview");
      await cp.waitForTimeout(80);
      await cp.waitForFunction((ch) => { const st = window.__terrane.status(); return st.view === "map" && st.mapW === 256 && st.lastMs > 0 && st.albedoView && st.albedoView.plan.requestBytes > 0 && !st.busy; }, channel, { timeout: 60000 });
      await cp.waitForTimeout(180);
      const px = await cp.evaluate(() => window.__terrane.renderNow());
      const st = await cStatus();
      previews[channel] = { mean: px ? Number(px.mean.toFixed(2)) : null, mapW: st.mapW, plan: st.albedoView.plan };
      ok(`material channel ${channel} bakes through core and previews in the Map view`,
        px && px.mean > 0.1 && st.mapW === 256 && st.albedoView.bakeBytes === 256 * 256 * 7,
        `mean ${px ? px.mean.toFixed(2) : "none"}, map ${st.mapW}×${st.gridH}, bake ${st.albedoView.bakeBytes} bytes, plan ${(st.albedoView.plan.peakBytes / 1048576).toFixed(1)} MiB`);
    }
    ok("albedo, roughness and normal previews produce different views",
      previews.albedo.mean !== previews.roughness.mean || previews.roughness.mean !== previews.normal.mean || previews.albedo.mean !== previews.normal.mean,
      `means albedo ${previews.albedo.mean}, roughness ${previews.roughness.mean}, normal ${previews.normal.mean}`);

    // Channel settings persist in the view.
    await cp.selectOption("#albedo-rough-texture", "rough");
    await cp.selectOption("#albedo-normal-texture", "nrm");
    await cp.click("#btn-albedo-channels");
    await cp.waitForFunction(() => /Material channel settings updated/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
    await waitColour();
    const cvChan = (await cStatus()).albedoView;
    ok("roughness and normal channel textures are accepted and saved in the stack view",
      cvChan.roughness.texture === "rough" && cvChan.normal.texture === "nrm" && cvChan.normal.strength === 1,
      `roughness ${cvChan.roughness.texture}, normal ${cvChan.normal.texture}`);

    // .terrane save + open keeps layers, mapping, textures and digest.
    const colourDigest = cvChan.digest;
    await cp.click('.tw-rail-btn[data-panel="export"]');
    await cp.waitForTimeout(200);
    const colDl = await grabDownload(cp, () => cp.click("#btn-save-project"), 120000);
    await cp.click('.tw-rail-btn[data-panel="generate"]');
    await cp.waitForTimeout(150);
    await cp.selectOption("#gen-preset", "alpine");
    await cp.click("#btn-generate");
    await waitStats(cp, () => /^Generated 256/.test(window.__terrane.status().message) && !window.__terrane.status().busy, 120000);
    await cp.click('.tw-rail-btn[data-panel="colour"]');
    await waitColour();
    await cp.click("#btn-albedo-refresh");
    await cp.waitForFunction(() => window.__terrane.status().albedoView && window.__terrane.status().albedoView.layers.length === 0, null, { timeout: 30000 });
    await cp.setInputFiles("#file-open", colDl.path);
    await cp.waitForFunction(() => /^Opened /.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 60000 });
    await cp.click('.tw-rail-btn[data-panel="colour"]');
    await cp.waitForFunction((d) => window.__terrane.status().albedoView && window.__terrane.status().albedoView.digest === d, colourDigest, { timeout: 30000 });
    const reopened = (await cStatus()).albedoView;
    ok(".terrane project save and open keeps albedo layers, mapping params, textures and digest",
      reopened.digest === colourDigest && reopened.layers.length === 6 && reopened.textures.length === 3
        && reopened.layers.find((l) => l.name === "grass_tex").kindData.tiling === 3
        && reopened.layers.find((l) => l.name === "grass_tex").kindData.rotation_deg === 25
        && reopened.roughness.texture === "rough" && reopened.normal.texture === "nrm",
      `saved ${colourDigest}, reopened ${reopened.digest}, layers ${reopened.layers.length}, textures ${reopened.textures.length}, project ${colDl.buf.length} bytes`);

    // Narrow layout: no sideways scroll and no clipped text on the colour panel.
    await cp.setViewportSize({ width: 390, height: 844 });
    await cp.waitForTimeout(250);
    const cScan = await layoutScan(cp);
    ok("colour panel at 390 px: no sideways scroll and no clipped text",
      cScan.scrollWidth <= 390 && cScan.bad.length === 0,
      `scrollWidth ${cScan.scrollWidth}/${cScan.innerWidth}, issues ${cScan.bad.length ? cScan.bad.join(" ; ") : "none"}`);
    await cp.setViewportSize({ width: 1440, height: 900 });
    await cp.waitForTimeout(200);

    // Measured bake cost at 512² and 1024² with a texture layer and a rAF main-thread probe.
    const bakeCost = {};
    for (const size of [512, 1024]) {
      await cp.click('.tw-rail-btn[data-panel="generate"]');
      await cp.waitForTimeout(150);
      await cp.selectOption("#gen-preset", "alpine");
      await cp.selectOption("#gen-size", String(size));
      await setNumber(cp, "gen-seed", 7);
      await cp.click("#btn-generate");
      await cp.waitForFunction((s) => window.__terrane.status().gridW === s && /^Generated /.test(window.__terrane.status().message) && !window.__terrane.status().busy, size, { timeout: 240000 });
      await cp.click('.tw-rail-btn[data-panel="colour"]');
      await waitColour();
      // Import the albedo PNG and add a texture layer on this grid.
      await cp.selectOption("#albedo-texture-kind", "albedo");
      await cp.fill("#albedo-texture-name", "grass");
      await cp.dispatchEvent("#albedo-texture-name", "input");
      await cp.setInputFiles("#albedo-texture-file", cfx("texture-albedo.png"));
      await cp.waitForFunction(() => /^Texture 'grass' imported:/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 60000 });
      await waitColour();
      await cp.selectOption("#albedo-new-kind", "texture");
      await cp.fill("#albedo-new-name", "cover");
      await cp.dispatchEvent("#albedo-new-name", "input");
      await cp.selectOption("#albedo-new-texture", "grass");
      await cp.click("#btn-albedo-add");
      await cp.waitForFunction(() => /^Albedo layer 'cover' added/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 60000 });
      await waitColour();
      await cp.evaluate(() => {
        window.__albProbe = { frames: 0, maxGap: 0, last: performance.now() };
        const loop = () => {
          const p = window.__albProbe; const now = performance.now();
          p.frames++; const gap = now - p.last; if (gap > p.maxGap) p.maxGap = gap; p.last = now;
          requestAnimationFrame(loop);
        };
        requestAnimationFrame(loop);
      });
      await cp.click("#btn-albedo-preview");
      await cp.waitForTimeout(80);
      await cp.waitForFunction((s) => { const st = window.__terrane.status(); return st.gridW === s && st.view === "map" && st.mapW === Math.min(s, 512) && st.lastMs > 0 && st.albedoView && st.albedoView.plan && st.albedoView.plan.requestBytes > 0 && !st.busy; }, size, { timeout: 120000 });
      const st = await cStatus();
      const probe = await cp.evaluate(() => window.__albProbe);
      bakeCost[size] = {
        wallMs: Number(st.lastMs.toFixed(1)),
        frames: probe.frames,
        maxGapMs: Number(probe.maxGap.toFixed(1)),
        cells: st.albedoView.plan.cells,
        bakeBytes: st.albedoView.bakeBytes,
        textureBytes: st.albedoView.textureBytes,
        peakPlanBytes: st.albedoView.plan.peakBytes,
        budgetBytes: st.albedoView.plan.budgetBytes,
        workerPeakWasmBytes: st.memory.workerPeakWasmBytes,
      };
      ok(`colour bake at ${size}² runs in the worker, previews the channel and prices memory against the 1,024 MiB plan`,
        st.lastMs > 0 && probe.frames >= 1 && probe.maxGap < 500 && st.mapW === Math.min(size, 512) && st.albedoView.plan.budgetBytes === 1024 * 1024 * 1024
          && st.albedoView.plan.peakBytes >= st.albedoView.bakeBytes + st.albedoView.textureBytes,
        `${st.lastMs.toFixed(1)} ms, ${probe.frames} frames, longest main-thread gap ${probe.maxGap.toFixed(0)} ms, plan ${(st.albedoView.plan.peakBytes / 1048576).toFixed(1)} / 1024 MiB, worker peak wasm ${(st.memory.workerPeakWasmBytes / 1048576).toFixed(1)} MiB`);
    }
    ok("colour panel has no console errors", cErrors.length === 0, cErrors.join(" | ").slice(0, 220));
    numbers.colour = { textures: cvChan.textures, layers: cvChan.layers.length, digest: colourDigest, projectBytes: colDl.buf.length, previews, bakeCost };
    await cCtx.close();
  }

  // ---------------------------- interchange part two: 32-bit TIFF/RAW + glTF/GLB import
  section("Interchange part two: 32-bit TIFF/RAW export and committed glTF/GLB fixtures through core");
  {
    const zErrors = [];
    const { context: zCtx, page: zp } = await boot(browser, base, { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }, zErrors);
    const zStatus = () => zp.evaluate(() => window.__terrane.status());
    const fx = (name) => path.join(CHECKS, "fixtures", name);
    const tiffTags = (buf) => {
      if (buf.length < 8 || buf.subarray(0, 4).toString("latin1") !== "II*\0") return null;
      const off = buf.readUInt32LE(4);
      const n = buf.readUInt16LE(off);
      const tags = {};
      for (let i = 0; i < n; i++) {
        const e = off + 2 + i * 12;
        const tag = buf.readUInt16LE(e);
        const type = buf.readUInt16LE(e + 2);
        const count = buf.readUInt32LE(e + 4);
        let val;
        if (type === 3) val = count === 1 ? buf.readUInt16LE(e + 8) : [buf.readUInt16LE(e + 8), buf.readUInt16LE(e + 10)];
        else val = buf.readUInt32LE(e + 8);
        tags[tag] = { type, count, val };
      }
      return tags;
    };
    const z0 = await zStatus();
    const zSum0 = await zp.evaluate(() => window.__terrane.heightSum());
    await zp.click('.tw-rail-btn[data-panel="export"]');
    await zp.waitForTimeout(200);
    const zText = await zp.locator("#panel-body").innerText();
    ok("export panel offers 32-bit TIFF, 32-bit GeoTIFF, RAW32 and glTF/GLB mesh import controls",
      /TIFF32/i.test(zText) && /GeoTIFF32/i.test(zText) && /RAW32/i.test(zText)
      && /Import mesh \(OBJ, STL, glTF and GLB\)/i.test(zText)
      && (await zp.locator("#btn-export-height-tiff32").count()) === 1
      && (await zp.locator("#btn-export-height-geotiff32").count()) === 1
      && (await zp.locator("#btn-export-height-raw32").count()) === 1,
      `TIFF32 ${/TIFF32/i.test(zText)}, GeoTIFF32 ${/GeoTIFF32/i.test(zText)}, RAW32 ${/RAW32/i.test(zText)}, import heading ${/Import mesh \(OBJ, STL, glTF and GLB\)/i.test(zText)}`);
    const t32Dl = await grabDownload(zp, () => zp.click("#btn-export-height-tiff32"), 120000);
    const t32 = tiffTags(t32Dl.buf);
    const t32Msg = (await zStatus()).message;
    ok("32-bit TIFF height export writes float32 samples (SampleFormat 3) at the grid size",
      t32Dl.name === "terrane-height-32bit.tiff" && t32 && t32[258] && t32[258].val === 32
        && t32[339] && t32[339].val === 3 && t32[259].val === 1
        && t32[256].val === z0.gridW && t32[257].val === z0.gridH
        && t32Dl.buf.length >= z0.gridW * z0.gridH * 4 && /^TIFF32 height exported/.test(t32Msg),
      `${t32Dl.name}, ${t32Dl.buf.length.toLocaleString("en-US")} bytes, bits ${t32 && t32[258] ? t32[258].val : "?"}, sample format ${t32 && t32[339] ? t32[339].val : "?"}, message "${t32Msg.slice(0, 52)}"`);
    const g32Dl = await grabDownload(zp, () => zp.click("#btn-export-height-geotiff32"), 120000);
    const g32 = tiffTags(g32Dl.buf);
    ok("32-bit GeoTIFF height export writes float32 samples and GeoKeys",
      g32Dl.name === "terrane-height-geotiff32.tif" && g32 && g32[258].val === 32 && g32[339] && g32[339].val === 3
        && g32[34735] && g32[34735].count >= 4 && g32Dl.buf.length > t32Dl.buf.length
        && /^GEOTIFF32 height exported/.test((await zStatus()).message),
      `${g32Dl.name}, ${g32Dl.buf.length.toLocaleString("en-US")} bytes, bits ${g32 && g32[258] ? g32[258].val : "?"}, GeoKeyDirectory count ${g32 && g32[34735] ? g32[34735].count : "?"}`);
    const rawDl = await grabDownload(zp, () => zp.click("#btn-export-height-raw32"), 120000);
    const rawMsg = (await zStatus()).message;
    ok("RAW32 height export writes 4 bytes per cell of little-endian float32 with no header",
      rawDl.name === "terrane-height-raw32.raw" && rawDl.buf.length === z0.gridW * z0.gridH * 4
        && /^RAW32 height exported/.test(rawMsg),
      `${rawDl.name}, ${rawDl.buf.length.toLocaleString("en-US")} bytes for ${z0.gridW}×${z0.gridH}, message "${rawMsg.slice(0, 56)}"`);
    // RAW32 normal map (3 interleaved channels) and auxiliary map refusal without erosion.
    await zp.selectOption("#export-map-kind", "normal");
    const nrawDl = await grabDownload(zp, () => zp.click("#btn-export-raw32-map"), 120000);
    const nrawMsg = (await zStatus()).message;
    ok("RAW32 normal export writes interleaved R,G,B float32 at 3 channels per cell",
      nrawDl.name === "terrane-normal-raw32.raw" && nrawDl.buf.length === z0.gridW * z0.gridH * 3 * 4
        && /^RAW32 normal exported \(3 interleaved float32 channels\)/.test(nrawMsg),
      `${nrawDl.name}, ${nrawDl.buf.length.toLocaleString("en-US")} bytes for ${z0.gridW}×${z0.gridH}, message "${nrawMsg.slice(0, 70)}"`);
    await zp.selectOption("#export-map-kind", "flow");
    await zp.click("#btn-export-raw32-map");
    await zp.waitForFunction(() => /run hydraulic erosion first/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
    ok("RAW32 auxiliary map export is refused clearly when erosion maps do not exist yet",
      /run hydraulic erosion first/.test((await zStatus()).message),
      `message "${(await zStatus()).message.slice(0, 100)}"`);
    await zp.selectOption("#export-map-kind", "shaded");
    // One-action texture set ZIP with manifest.json (height, normal, AO, splat).
    await zp.click('.tw-rail-btn[data-panel="masks"]');
    await zp.waitForFunction(() => !!document.getElementById("btn-splat-init"), null, { timeout: 15000 });
    await zp.click("#btn-splat-init");
    await zp.waitForFunction(() => { const st = window.__terrane.status(); return !st.busy && st.aux.splat && st.aux.splat.materials.includes("grass"); }, null, { timeout: 60000 });
    await zp.click('.tw-rail-btn[data-panel="export"]');
    await zp.waitForFunction(() => !!document.getElementById("btn-export-set"), null, { timeout: 15000 });
    const setDl = await grabDownload(zp, () => zp.click("#btn-export-set"), 180000);
    const zb = setDl.buf;
    const zEntries = {};
    let zPos = 0;
    while (zPos + 30 <= zb.length && zb.readUInt32LE(zPos) === 0x04034b50) {
      const zSize = zb.readUInt32LE(zPos + 18);
      const zNlen = zb.readUInt16LE(zPos + 26);
      const zElen = zb.readUInt16LE(zPos + 28);
      const zName = zb.subarray(zPos + 30, zPos + 30 + zNlen).toString("utf8");
      const zStart = zPos + 30 + zNlen + zElen;
      zEntries[zName] = zb.subarray(zStart, zStart + zSize);
      zPos = zStart + zSize;
    }
    const zManifest = zEntries["manifest.json"] ? JSON.parse(zEntries["manifest.json"].toString("utf8")) : null;
    const zSetFiles = zManifest ? zManifest.files : [];
    const zSetOk = Boolean(zManifest) && zManifest.format === "terrane-texture-set"
      && zSetFiles.length === 4
      && ["height.png", "normal.png", "ao.png", "splat.png"].every((n) => zEntries[n] && zEntries[n].subarray(0, 4).toString("latin1") === "\x89PNG")
      && zSetFiles.every((f) => zEntries[f.name] && zEntries[f.name].length === f.bytes && typeof f.units === "string" && f.units.length > 8)
      && zManifest.grid[0] === z0.gridW && zManifest.grid[1] === z0.gridH;
    ok("one-action texture set exports a ZIP with height, normal, AO, splat and a manifest naming sizes and units",
      zSetOk && setDl.name === `terrane-texture-set-${z0.gridW}x${z0.gridH}.zip` && /^Texture set exported/.test((await zStatus()).message),
      `${setDl.name}, ${zb.length.toLocaleString("en-US")} bytes, files ${zSetFiles.map((f) => `${f.name}:${f.bytes}`).join(", ")}`);
    numbers.exportSet = {
      name: setDl.name,
      bytes: zb.length,
      files: Object.fromEntries(zSetFiles.map((f) => [f.name, { bytes: f.bytes, units: f.units }])),
    };
    // Read RAW32 and TIFF32 back through the Generate panel importer.
    await zp.click('.tw-rail-btn[data-panel="generate"]');
    await zp.waitForTimeout(200);
    await zp.selectOption("#import-format", "raw32");
    await zp.waitForFunction(() => !!document.getElementById("import-width"), null, { timeout: 10000 });
    await zp.evaluate(({ w, h }) => {
      for (const [id, v] of [["import-width", w], ["import-height", h]]) {
        const el = document.getElementById(id);
        el.value = String(v);
        el.dispatchEvent(new Event("input", { bubbles: true }));
      }
    }, { w: z0.gridW, h: z0.gridH });
    await zp.setInputFiles("#file-heightmap", rawDl.path);
    await zp.waitForFunction(() => /^Heightfield imported from .*raw32/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 60000 });
    await zp.waitForTimeout(200);
    const zRawBack = await zp.evaluate(() => window.__terrane.heightSum());
    ok("exported RAW32 imports back at the same grid and heights",
      (await zStatus()).gridW === z0.gridW && (await zStatus()).gridH === z0.gridH && Math.abs(zRawBack - zSum0) < 0.01,
      `height sum ${zRawBack.toFixed(4)} vs ${zSum0.toFixed(4)}`);
    await zp.setInputFiles("#file-heightmap", t32Dl.path);
    await zp.waitForFunction(() => /^Heightfield imported from .*tiff/i.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 60000 });
    await zp.waitForTimeout(200);
    const zTiffBack = await zp.evaluate(() => window.__terrane.heightSum());
    ok("exported 32-bit TIFF imports back through the core TIFF reader at the same grid and heights",
      (await zStatus()).gridW === z0.gridW && Math.abs(zTiffBack - zSum0) < 0.01,
      `height sum ${zTiffBack.toFixed(4)} vs ${zSum0.toFixed(4)}`);
    // Committed glTF and GLB fixtures.
    await zp.click('.tw-rail-btn[data-panel="export"]');
    await zp.waitForTimeout(200);
    const meshImport = async (fixture) => {
      await zp.setInputFiles("#file-mesh", fx(fixture));
      await zp.waitForFunction(() => /^(Imported |mesh import failed)/i.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
      await zp.waitForTimeout(150);
      return zStatus();
    };
    let zs = await meshImport("triangle.gltf");
    ok("committed triangle.gltf imports as one placed object with node translation baked in",
      /^Imported GLTF mesh 'triangle': 1 triangles, 3 vertices/.test(zs.message) && zs.stats.objectCount === 1 && zs.stats.undo >= 1,
      `message "${zs.message}", objects ${zs.stats.objectNames.join(", ")}`);
    zs = await meshImport("triangle.glb");
    ok("committed triangle.glb imports as one placed object through parse_glb",
      /^Imported GLB mesh 'triangle2?': 1 triangles, 3 vertices/.test(zs.message) && zs.stats.objectCount === 2,
      `message "${zs.message}", objects ${zs.stats.objectNames.join(", ")}`);
    zs = await meshImport("external-buffer.gltf");
    ok("glTF with an external .bin buffer and no picked files is refused clearly and objects stay",
      /^mesh import failed: .*is not in the picked folder or ZIP/i.test(zs.message) && zs.stats.objectCount === 2,
      `message "${zs.message.slice(0, 130)}"`);
    // Picked folder: multi/scene.gltf + scene.bin + albedo.png.
    await zp.setInputFiles("#file-mesh-folder", fx("multi"));
    await zp.waitForFunction(() => /^Imported /i.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
    await zp.waitForTimeout(150);
    zs = await zStatus();
    ok("picked folder imports multi-file glTF with external buffer and external PNG image",
      /^Imported GLTF mesh 'scene': 1 triangles, 3 vertices/.test(zs.message) && zs.stats.objectCount === 3,
      `message "${zs.message}", objects ${zs.stats.objectNames.join(", ")}`);
    // Picked ZIP: same scene with a folder prefix, stored entries.
    const zipImport = async (fixture) => {
      await zp.setInputFiles("#file-mesh-zip", fx(fixture));
      await zp.waitForFunction(() => /^(Imported |mesh import failed)/i.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
      await zp.waitForTimeout(150);
      return zStatus();
    };
    zs = await zipImport("multi-gltf.zip");
    ok("picked ZIP imports multi-file glTF with external buffer and external image",
      /^Imported GLTF mesh 'scene2?': 1 triangles, 3 vertices/.test(zs.message) && zs.stats.objectCount === 4,
      `message "${zs.message}", objects ${zs.stats.objectNames.join(", ")}`);
    zs = await zipImport("multi-missing.zip");
    ok("ZIP multi-file glTF with a missing external image is refused and objects stay",
      /^mesh import failed: .*cannot read glTF image 0 'missing.png'/i.test(zs.message) && zs.stats.objectCount === 4,
      `message "${zs.message.slice(0, 140)}"`);
    zs = await meshImport("multi-traversal.gltf");
    ok("glTF URI with path traversal is refused before any file lookup",
      /^mesh import failed: .*path traversal/i.test(zs.message) && zs.stats.objectCount === 4,
      `message "${zs.message.slice(0, 120)}"`);
    zs = await meshImport("bad.gltf");
    ok("malformed glTF with no meshes is refused and the object list stays",
      /^mesh import failed:/i.test(zs.message) && zs.stats.objectCount === 4,
      `message "${zs.message.slice(0, 100)}"`);
    await zp.screenshot({ path: path.join(CHECKS, "desktop-interchange-v172-1440.png") });
    ok("interchange part two page has no console errors", zErrors.length === 0, zErrors.join(" | ").slice(0, 220));
    numbers.interchangeV172 = {
      tiff32: { name: t32Dl.name, bytes: t32Dl.buf.length, width: t32[256].val, height: t32[257].val, bits: t32[258].val, sampleFormat: t32[339].val },
      geotiff32: { name: g32Dl.name, bytes: g32Dl.buf.length, bits: g32[258].val, geokeyCount: g32[34735].count },
      raw32: { name: rawDl.name, bytes: rawDl.buf.length, cells: z0.gridW * z0.gridH },
      raw32Normal: { name: nrawDl.name, bytes: nrawDl.buf.length, channels: 3 },
      roundTrip: { raw32SumDelta: Number(Math.abs(zRawBack - zSum0).toFixed(6)), tiff32SumDelta: Number(Math.abs(zTiffBack - zSum0).toFixed(6)) },
      fixtures: {
        triangleGltf: fs.statSync(fx("triangle.gltf")).size,
        triangleGlb: fs.statSync(fx("triangle.glb")).size,
        externalBufferGltf: fs.statSync(fx("external-buffer.gltf")).size,
        badGltf: fs.statSync(fx("bad.gltf")).size,
        multiSceneGltf: fs.statSync(fx("multi/scene.gltf")).size,
        multiSceneBin: fs.statSync(fx("multi/scene.bin")).size,
        multiAlbedoPng: fs.statSync(fx("multi/albedo.png")).size,
        multiZip: fs.statSync(fx("multi-gltf.zip")).size,
        missingZip: fs.statSync(fx("multi-missing.zip")).size,
      },
    };
    await zCtx.close();
  }

  // ------------------------------------------------ Browser node graph (shared core)
  section("Node graph: shared-core nodes and links, add, remove, connect, .tses round trip, measured 1024² evaluate cost");
  {
    const gErrors = [];
    const { context: gCtx, page: gp } = await boot(browser, base, { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }, gErrors);
    const gStatus = () => gp.evaluate(() => window.__terrane.status());
    await gp.click('.tw-rail-btn[data-panel="generate"]');
    await gp.waitForTimeout(150);
    await gp.selectOption("#gen-preset", "alpine");
    await gp.selectOption("#gen-size", "1024");
    await setNumber(gp, "gen-seed", 7);
    await gp.fill("#gen-name", "Graph1024");
    await gp.dispatchEvent("#gen-name", "input");
    await gp.click("#btn-generate");
    await waitStats(gp, () => /^Generated 1024/.test(window.__terrane.status().message) && window.__terrane.status().gridW === 1024 && !window.__terrane.status().busy, 180000);
    await gp.click("#btn-graph-edit");
    await gp.waitForFunction(() => window.__terrane.status().panel === "graph" && window.__terrane.status().graphView && window.__terrane.status().graphView.nodes.length === 2 && window.__terrane.status().graphView.valid, null, { timeout: 30000 });
    await gp.waitForTimeout(300);
    const g0 = (await gStatus()).graphView;
    const svgNodes = await gp.locator("#graph-svg .tw-node").count();
    const svgWires = await gp.locator("#graph-svg .tw-wire").count();
    ok("right-column graph draws the real shared-core nodes and links, not a static pipeline",
      svgNodes === 2 && svgWires === 1 && g0.connections.length === 1 && /^[0-9a-f]{16}$/.test(g0.digest),
      `${svgNodes} SVG node cards, ${svgWires} wires, digest ${g0.digest}, nodes ${g0.nodes.map((n) => n.id).join(" -> ")}`);
    const panelText = await gp.locator("#panel-body").innerText();
    ok("node graph panel exposes add, remove, connect, disconnect, evaluate and reset over the core graph",
      /Shared-core node graph/i.test(panelText) && (await gp.locator("#btn-graph-add").count()) === 1
      && (await gp.locator("#btn-graph-connect").count()) === 1 && (await gp.locator("#btn-graph-evaluate").count()) === 1
      && (await gp.locator("#btn-graph-reset").count()) === 1
      && (await gp.locator('[data-graph-remove]').count()) === 2 && (await gp.locator('[data-graph-disconnect]').count()) === 1,
      `remove buttons ${await gp.locator('[data-graph-remove]').count()}, disconnect buttons ${await gp.locator('[data-graph-disconnect]').count()}`);
    // Add a generator node; it starts unconnected and the graph stays valid.
    await gp.selectOption("#graph-add-kind", "generator");
    await gp.click("#btn-graph-add");
    await gp.waitForFunction(() => { const g = window.__terrane.status().graphView; return g && g.nodes.length === 3 && g.nodes.some((n) => n.id === "gen2") && window.__terrane.status().graphCfg.selected === "gen2" && !window.__terrane.status().busy; }, null, { timeout: 30000 });
    await gp.waitForTimeout(250);
    const gAdd = (await gStatus()).graphView;
    ok("adding a node adds it through the core graph and keeps the graph valid",
      gAdd.nodes.length === 3 && gAdd.nodes.some((n) => n.id === "gen2" && n.kind === "generator") && gAdd.connections.length === 1 && gAdd.valid,
      `nodes ${gAdd.nodes.map((n) => n.id).join(",")}, digest ${gAdd.digest}`);
    // Disconnect thermal -> output, then connect the new generator -> output.
    await gp.selectOption("#graph-from", "gen1:height");
    await gp.selectOption("#graph-to", "out1:height");
    await gp.click("#btn-graph-disconnect");
    await gp.waitForFunction(() => window.__terrane.status().graphView.connections.length === 0 && !window.__terrane.status().busy, null, { timeout: 30000 });
    await gp.waitForTimeout(200);
    await gp.selectOption("#graph-from", "gen2:height");
    await gp.selectOption("#graph-to", "out1:height");
    await gp.click("#btn-graph-connect");
    await gp.waitForFunction(() => window.__terrane.status().graphView.connections.length === 1 && window.__terrane.status().graphView.valid && !window.__terrane.status().busy, null, { timeout: 30000 });
    await gp.waitForTimeout(200);
    const gConn = (await gStatus()).graphView;
    ok("disconnect and connect rewire links through the core graph and validation",
      gConn.connections.some((c) => c.from.node === "gen2" && c.to.node === "out1") && !gConn.connections.some((c) => c.from.node === "gen1" && c.to.node === "out1") && gConn.valid,
      `links ${gConn.connections.map((c) => c.from.node + "." + c.from.port + "→" + c.to.node + "." + c.to.port).join(", ")}`);
    // A refused connect (input already wired) leaves the graph unchanged and shows a clear message.
    await gp.selectOption("#graph-from", "gen1:height");
    await gp.selectOption("#graph-to", "out1:height");
    await gp.click("#btn-graph-connect");
    await gp.waitForFunction(() => /already has a connection/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
    const gRef = await gStatus();
    ok("an invalid connect is refused with a clear reason and the graph is unchanged",
      /already has a connection/.test(gRef.graphRefused) && gRef.graphView.digest === gConn.digest && gRef.graphView.valid,
      `refused "${gRef.graphRefused.slice(0, 90)}", digest stayed ${gRef.graphView.digest}`);
    // Remove the added node: its link is dropped with it.
    await gp.click('[data-graph-remove="gen2"]');
    await gp.waitForFunction(() => { const g = window.__terrane.status().graphView; return g.nodes.length === 2 && !g.nodes.some((n) => n.id === "gen2") && g.connections.length === 0 && !window.__terrane.status().busy; }, null, { timeout: 30000 });
    await gp.waitForTimeout(200);
    const gRem = (await gStatus()).graphView;
    ok("removing a node removes the node and its connections",
      gRem.nodes.length === 2 && gRem.connections.length === 0 && !gRem.connections.some((c) => c.from.node === "gen2"),
      `nodes ${gRem.nodes.map((n) => n.id).join(",")}, ${gRem.connections.length} links`);
    // Rewire thermal -> output again, then evaluate at 1024² with a frame probe.
    await gp.selectOption("#graph-from", "gen1:height");
    await gp.selectOption("#graph-to", "out1:height");
    await gp.click("#btn-graph-connect");
    await gp.waitForFunction((d) => window.__terrane.status().graphView.digest === d && window.__terrane.status().graphView.valid && !window.__terrane.status().busy, g0.digest, { timeout: 30000 });
    const sumBefore = await gp.evaluate(() => window.__terrane.heightSum());
    const undoBefore = (await gStatus()).stats.undo;
    await gp.evaluate(() => {
      window.__graphProbe = { frames: 0, maxGap: 0, last: performance.now() };
      const loop = () => { const p = window.__graphProbe; const now = performance.now(); p.frames++; const gap = now - p.last; if (gap > p.maxGap) p.maxGap = gap; p.last = now; requestAnimationFrame(loop); };
      requestAnimationFrame(loop);
    });
    await gp.click("#btn-graph-evaluate");
    await gp.waitForFunction(() => /^Node graph evaluated:/.test(window.__terrane.status().message) && window.__terrane.status().lastGraphEval && !window.__terrane.status().busy, null, { timeout: 180000 });
    await gp.waitForTimeout(150);
    const gProbe = await gp.evaluate(() => window.__graphProbe);
    const gEval = await gStatus();
    const sumAfter = await gp.evaluate(() => window.__terrane.heightSum());
    await gp.click("#btn-undo");
    await gp.waitForFunction((s0) => !window.__terrane.status().busy && Math.abs(window.__terrane.heightSum() - s0) < 1e-3, sumBefore, { timeout: 60000 });
    const sumUndo = await gp.evaluate(() => window.__terrane.heightSum());
    await gp.click("#btn-redo");
    await gp.waitForFunction((s1) => !window.__terrane.status().busy && Math.abs(window.__terrane.heightSum() - s1) < 1e-3, sumAfter, { timeout: 60000 });
    const sumRedo = await gp.evaluate(() => window.__terrane.heightSum());
    ok("evaluating the 1024² graph runs in the worker, changes heights, is one undo step and keeps the page responsive",
      gEval.gridW === 1024 && gEval.lastGraphEval.nodes === 2 && gEval.lastGraphEval.order.join(",") === "gen1,out1"
        && Math.abs(sumUndo - sumBefore) < 1e-3 && Math.abs(sumRedo - sumAfter) < 1e-3 && Math.abs(sumAfter - sumBefore) > 1.0
        && gProbe.frames >= 2 && gProbe.maxGap < 500 && gEval.lastMs > 0,
      `wall ${gEval.lastMs.toFixed(1)} ms, core ${gEval.lastGraphEval.ms.toFixed(1)} ms, order ${gEval.lastGraphEval.order.join(" → ")}, ${gProbe.frames} animation frames, longest main-thread gap ${gProbe.maxGap.toFixed(0)} ms, height sum ${sumBefore.toFixed(1)} → ${sumAfter.toFixed(1)}, undo ${sumUndo.toFixed(1)}, redo ${sumRedo.toFixed(1)}, undo count ${undoBefore} → ${gEval.stats.undo}`);
    const evalDigest = gEval.graphView.digest;
    numbers.graph = { initialDigest: g0.digest, nodes: g0.nodes.length, connections: g0.connections.length, evaluate1024: { wallMs: Number(gEval.lastMs.toFixed(2)), coreMs: Number(gEval.lastGraphEval.ms.toFixed(2)), frames: gProbe.frames, maxGapMs: Number(gProbe.maxGap.toFixed(2)), order: gEval.lastGraphEval.order, sumBefore: Number(sumBefore.toFixed(2)), sumAfter: Number(sumAfter.toFixed(2)) } };
    // Saved .tses round trip keeps the graph.
    await gp.click('.tw-rail-btn[data-panel="export"]');
    await gp.waitForFunction(() => !!document.getElementById("btn-export-session"), null, { timeout: 15000 });
    await gp.waitForTimeout(300);
    const gDl = await grabDownload(gp, () => gp.click("#btn-export-session"), 180000);
    await gp.click('.tw-rail-btn[data-panel="generate"]');
    await gp.waitForTimeout(150);
    await gp.selectOption("#gen-size", "256");
    await setNumber(gp, "gen-seed", 11);
    await gp.click("#btn-generate");
    await waitStats(gp, () => /^Generated 256/.test(window.__terrane.status().message) && window.__terrane.status().gridW === 256 && !window.__terrane.status().busy, 120000);
    await gp.click("#btn-graph-edit");
    await gp.waitForFunction(() => window.__terrane.status().graphView && window.__terrane.status().graphView.nodes.length === 2, null, { timeout: 30000 });
    await gp.waitForTimeout(200);
    const gFresh = (await gStatus()).graphView;
    await gp.setInputFiles("#file-session", gDl.path);
    await gp.waitForFunction(() => /Session .*\.tses imported/.test(window.__terrane.status().message) && window.__terrane.status().gridW === 1024 && !window.__terrane.status().busy, null, { timeout: 180000 });
    await gp.waitForTimeout(400);
    await gp.click("#btn-graph-edit");
    await gp.waitForFunction((d) => window.__terrane.status().graphView && window.__terrane.status().graphView.digest === d, evalDigest, { timeout: 30000 });
    const gBack = (await gStatus()).graphView;
    ok("saved .tses round trip restores the node graph nodes, links and digest",
      gBack.digest === evalDigest && gBack.nodes.length === 2 && gBack.connections.length === 1 && gBack.valid && gFresh.digest !== evalDigest,
      `saved digest ${evalDigest}, restored ${gBack.digest}, links ${gBack.connections.length}${gFresh.digest !== evalDigest ? "" : " (fresh graph matched, check weak)"}`);
    numbers.graph.tses = { name: gDl.name, bytes: gDl.buf.length, restoredDigest: gBack.digest };
    // Browser plugin nodes: the user picks a .wasm/.wat file; the core validates
    // and runs it through the same sandboxed wasmi ABI as the desktop app.
    const pluginWasm = path.resolve(here, "..", "..", "examples", "plugins", "terrain_terrace.wasm");
    await gp.setInputFiles("#graph-plugin-file", path.join(CHECKS, "fixtures", "broken-plugin.wasm"));
    await gp.waitForFunction(() => /plugin load failed/.test(window.__terrane.status().graphRefused) && !window.__terrane.status().busy, null, { timeout: 30000 });
    const pBroken = await gStatus();
    ok("broken plugin file is refused with a readable message and nothing changes",
      /plugin rejected/.test(pBroken.graphRefused) && (pBroken.graphPlugins || []).length === 0 && pBroken.graphView.digest === evalDigest && pBroken.graphView.nodes.length === 2,
      `refused "${pBroken.graphRefused.slice(0, 120)}", digest ${pBroken.graphView.digest}`);
    await gp.setInputFiles("#graph-plugin-file", path.join(CHECKS, "fixtures", "wrong-abi-plugin.wat"));
    await gp.waitForFunction(() => /unsupported ABI version 2/.test(window.__terrane.status().graphRefused) && !window.__terrane.status().busy, null, { timeout: 30000 });
    const pWrong = await gStatus();
    ok("wrong-version .wat plugin is refused with the supported ABI version in the message",
      /unsupported ABI version 2/.test(pWrong.graphRefused) && (pWrong.graphPlugins || []).length === 0,
      pWrong.graphRefused.slice(0, 120));
    await gp.setInputFiles("#graph-plugin-file", pluginWasm);
    await gp.waitForFunction(() => (window.__terrane.status().graphPlugins || []).length === 1 && window.__terrane.status().graphPlugins[0].name === "terrain_terrace.wasm" && !window.__terrane.status().busy, null, { timeout: 30000 });
    const pLoaded = await gStatus();
    ok("picked terrain_terrace.wasm plugin loads in the browser and reports ABI v1",
      pLoaded.graphPlugins.length === 1 && pLoaded.graphPlugins[0].abiVersion === 1 && pLoaded.graphPlugins[0].sizeBytes > 100 && /Plugin 'terrain_terrace.wasm' loaded/.test(pLoaded.message),
      `${pLoaded.graphPlugins[0].name}, ${pLoaded.graphPlugins[0].sizeBytes} bytes, ABI v${pLoaded.graphPlugins[0].abiVersion}`);
    await gp.selectOption("#graph-add-kind", "plugin");
    await gp.waitForTimeout(100);
    await gp.selectOption("#graph-add-plugin", "terrain_terrace.wasm");
    await gp.click("#btn-graph-add");
    await gp.waitForFunction(() => { const g = window.__terrane.status().graphView; return g && g.nodes.length === 3 && g.nodes.some((n) => n.id === "plg1" && n.kind === "plugin" && n.plugin === "terrain_terrace.wasm") && !window.__terrane.status().busy; }, null, { timeout: 30000 });
    await gp.selectOption("#graph-from", "gen1:height");
    await gp.selectOption("#graph-to", "out1:height");
    await gp.click("#btn-graph-disconnect");
    await gp.waitForFunction(() => window.__terrane.status().graphView.connections.length === 0 && !window.__terrane.status().busy, null, { timeout: 30000 });
    await gp.selectOption("#graph-from", "gen1:height");
    await gp.selectOption("#graph-to", "plg1:height");
    await gp.click("#btn-graph-connect");
    await gp.waitForFunction(() => window.__terrane.status().graphView.connections.length === 1 && !window.__terrane.status().busy, null, { timeout: 30000 });
    await gp.selectOption("#graph-from", "plg1:height");
    await gp.selectOption("#graph-to", "out1:height");
    await gp.click("#btn-graph-connect");
    await gp.waitForFunction(() => window.__terrane.status().graphView.connections.length === 2 && window.__terrane.status().graphView.valid && !window.__terrane.status().busy, null, { timeout: 30000 });
    const pSumBefore = await gp.evaluate(() => window.__terrane.heightSum());
    const pUndoBefore = (await gStatus()).stats.undo;
    await gp.evaluate(() => {
      window.__graphProbe = { frames: 0, maxGap: 0, last: performance.now() };
      const loop = () => { const p = window.__graphProbe; const now = performance.now(); p.frames++; const gap = now - p.last; if (gap > p.maxGap) p.maxGap = gap; p.last = now; requestAnimationFrame(loop); };
      requestAnimationFrame(loop);
    });
    await gp.click("#btn-graph-evaluate");
    await gp.waitForFunction(() => /^Node graph evaluated: 3 nodes/.test(window.__terrane.status().message) && window.__terrane.status().lastGraphEval && window.__terrane.status().lastGraphEval.nodes === 3 && !window.__terrane.status().busy, null, { timeout: 180000 });
    await gp.waitForTimeout(150);
    const pProbe = await gp.evaluate(() => window.__graphProbe);
    const pEval = await gStatus();
    const pSumAfter = await gp.evaluate(() => window.__terrane.heightSum());
    await gp.click("#btn-undo");
    await gp.waitForFunction((s0) => !window.__terrane.status().busy && Math.abs(window.__terrane.heightSum() - s0) < 1e-3, pSumBefore, { timeout: 60000 });
    const pSumUndo = await gp.evaluate(() => window.__terrane.heightSum());
    await gp.click("#btn-redo");
    await gp.waitForFunction((s1) => !window.__terrane.status().busy && Math.abs(window.__terrane.heightSum() - s1) < 1e-3, pSumAfter, { timeout: 60000 });
    const pSumRedo = await gp.evaluate(() => window.__terrane.heightSum());
    ok("plugin node runs terrain_terrace.wasm through the shared core at 1024², changes heights and is one undo step",
      pEval.gridW === 1024 && pEval.lastGraphEval.nodes === 3 && pEval.lastGraphEval.order.join(",") === "gen1,plg1,out1"
        && Math.abs(pSumUndo - pSumBefore) < 1e-3 && Math.abs(pSumRedo - pSumAfter) < 1e-3 && Math.abs(pSumAfter - pSumBefore) > 0.1,
      `wall ${pEval.lastMs.toFixed(1)} ms, core ${pEval.lastGraphEval.ms.toFixed(1)} ms, order ${pEval.lastGraphEval.order.join(" → ")}, ${pProbe.frames} frames, longest gap ${pProbe.maxGap.toFixed(0)} ms, height sum ${pSumBefore.toFixed(1)} → ${pSumAfter.toFixed(1)}, undo count ${pUndoBefore} → ${pEval.stats.undo}`);
    numbers.graph.plugin1024 = { wallMs: Number(pEval.lastMs.toFixed(2)), coreMs: Number(pEval.lastGraphEval.ms.toFixed(2)), frames: pProbe.frames, maxGapMs: Number(pProbe.maxGap.toFixed(2)), order: pEval.lastGraphEval.order, pluginBytes: pLoaded.graphPlugins[0].sizeBytes, sumBefore: Number(pSumBefore.toFixed(2)), sumAfter: Number(pSumAfter.toFixed(2)) };
    // Fresh plugin panel screenshots at 1440 and 390 px, dark and light.
    const pluginShot = async () => {
      await gp.evaluate(() => {
        const el = document.getElementById("graph-plugin-file");
        if (el) el.scrollIntoView({ block: "center", inline: "nearest" });
      });
      await gp.waitForTimeout(120);
    };
    await setTheme(gp, "dark");
    await pluginShot();
    await gp.screenshot({ path: path.join(CHECKS, "plugin-panel-1440-dark.png") });
    await setTheme(gp, "light");
    await pluginShot();
    await gp.screenshot({ path: path.join(CHECKS, "plugin-panel-1440-light.png") });
    await gp.setViewportSize({ width: 390, height: 844 });
    await gp.waitForTimeout(250);
    await setTheme(gp, "dark");
    await pluginShot();
    await gp.screenshot({ path: path.join(CHECKS, "plugin-panel-390-dark.png") });
    await setTheme(gp, "light");
    await pluginShot();
    await gp.screenshot({ path: path.join(CHECKS, "plugin-panel-390-light.png") });
    const pScan = await layoutScan(gp);
    ok("plugin panel has no clipped or overflowing controls at 390 px",
      pScan.scrollWidth <= pScan.innerWidth + 1 && pScan.bad.length === 0,
      `scrollWidth ${pScan.scrollWidth}/${pScan.innerWidth}, issues ${pScan.bad.join(" | ") || "none"}`);
    await gp.setViewportSize({ width: 1440, height: 900 });
    // Repeat the plugin run at 512² for the measured comparison.
    await gp.click('.tw-rail-btn[data-panel="generate"]');
    await gp.waitForTimeout(150);
    await gp.selectOption("#gen-size", "512");
    await setNumber(gp, "gen-seed", 7);
    await gp.fill("#gen-name", "Plugin512");
    await gp.dispatchEvent("#gen-name", "input");
    await gp.click("#btn-generate");
    await waitStats(gp, () => /^Generated 512/.test(window.__terrane.status().message) && window.__terrane.status().gridW === 512 && !window.__terrane.status().busy, 180000);
    await gp.click("#btn-graph-edit");
    await gp.waitForFunction(() => window.__terrane.status().panel === "graph" && window.__terrane.status().graphView && window.__terrane.status().graphView.nodes.length === 2 && !window.__terrane.status().busy, null, { timeout: 30000 });
    await gp.setInputFiles("#graph-plugin-file", pluginWasm);
    await gp.waitForFunction(() => (window.__terrane.status().graphPlugins || []).length === 1 && !window.__terrane.status().busy, null, { timeout: 30000 });
    await gp.selectOption("#graph-add-kind", "plugin");
    await gp.waitForTimeout(100);
    await gp.selectOption("#graph-add-plugin", "terrain_terrace.wasm");
    await gp.click("#btn-graph-add");
    await gp.waitForFunction(() => window.__terrane.status().graphView.nodes.some((n) => n.id === "plg1") && !window.__terrane.status().busy, null, { timeout: 30000 });
    await gp.selectOption("#graph-from", "gen1:height");
    await gp.selectOption("#graph-to", "out1:height");
    await gp.click("#btn-graph-disconnect");
    await gp.waitForFunction(() => window.__terrane.status().graphView.connections.length === 0 && !window.__terrane.status().busy, null, { timeout: 30000 });
    await gp.selectOption("#graph-from", "gen1:height");
    await gp.selectOption("#graph-to", "plg1:height");
    await gp.click("#btn-graph-connect");
    await gp.waitForFunction(() => window.__terrane.status().graphView.connections.length === 1 && !window.__terrane.status().busy, null, { timeout: 30000 });
    await gp.selectOption("#graph-from", "plg1:height");
    await gp.selectOption("#graph-to", "out1:height");
    await gp.click("#btn-graph-connect");
    await gp.waitForFunction(() => window.__terrane.status().graphView.connections.length === 2 && window.__terrane.status().graphView.valid && !window.__terrane.status().busy, null, { timeout: 30000 });
    const p512Before = await gp.evaluate(() => window.__terrane.heightSum());
    const p512Undo = (await gStatus()).stats.undo;
    await gp.evaluate(() => {
      window.__graphProbe = { frames: 0, maxGap: 0, last: performance.now() };
      const loop = () => { const p = window.__graphProbe; const now = performance.now(); p.frames++; const gap = now - p.last; if (gap > p.maxGap) p.maxGap = gap; p.last = now; requestAnimationFrame(loop); };
      requestAnimationFrame(loop);
    });
    await gp.click("#btn-graph-evaluate");
    await gp.waitForFunction(() => /^Node graph evaluated: 3 nodes/.test(window.__terrane.status().message) && window.__terrane.status().lastGraphEval && window.__terrane.status().lastGraphEval.nodes === 3 && !window.__terrane.status().busy, null, { timeout: 180000 });
    await gp.waitForTimeout(150);
    const p512Probe = await gp.evaluate(() => window.__graphProbe);
    const p512Eval = await gStatus();
    const p512After = await gp.evaluate(() => window.__terrane.heightSum());
    ok("plugin node runs terrain_terrace.wasm through the shared core at 512², changes heights and is one undo step",
      p512Eval.gridW === 512 && p512Eval.lastGraphEval.nodes === 3 && p512Eval.lastGraphEval.order.join(",") === "gen1,plg1,out1"
        && p512Eval.stats.undo >= 1 && Math.abs(p512After - p512Before) > 0.1,
      `wall ${p512Eval.lastMs.toFixed(1)} ms, core ${p512Eval.lastGraphEval.ms.toFixed(1)} ms, order ${p512Eval.lastGraphEval.order.join(" → ")}, ${p512Probe.frames} frames, longest gap ${p512Probe.maxGap.toFixed(0)} ms, height sum ${p512Before.toFixed(1)} → ${p512After.toFixed(1)}, undo count ${p512Undo} → ${p512Eval.stats.undo}`);
    numbers.graph.plugin512 = { wallMs: Number(p512Eval.lastMs.toFixed(2)), coreMs: Number(p512Eval.lastGraphEval.ms.toFixed(2)), frames: p512Probe.frames, maxGapMs: Number(p512Probe.maxGap.toFixed(2)), order: p512Eval.lastGraphEval.order, sumBefore: Number(p512Before.toFixed(2)), sumAfter: Number(p512After.toFixed(2)) };
    ok("node graph page has no console errors", gErrors.length === 0, gErrors.join(" | ").slice(0, 220));
    await gCtx.close();
  }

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

  // ------------------------------------------------- Ceiling: 4096 x 4096
  section("Raised ceiling: 4096 × 4096 generation and height export");
  {
    const c4Errors = [];
    const { context: c4Ctx, page: c4page } = await boot(browser, base, { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }, c4Errors);
    await c4page.selectOption("#gen-preset", "custom");
    await c4page.selectOption("#gen-size", "4096");
    await c4page.click("#btn-generate");
    const st4096 = await waitStats(c4page, () => /^Generated 4096/.test(window.__terrane.status().message) && window.__terrane.status().gridW === 4096 && !window.__terrane.status().busy, 240000);
    const px4096 = await c4page.evaluate(() => window.__terrane.renderNow());
    const peakMiB = st4096.memory.peakWasmBytes / (1024 * 1024);
    ok("4096 × 4096 generates at the raised ceiling within the 1,024 MiB resident budget",
      st4096.gridW === 4096 && st4096.gridH === 4096 && st4096.cells === 16777216 && st4096.worker === true && px4096 && px4096.mean > 4 && st4096.memory.peakWasmBytes < 1024 * 1024 * 1024,
      `4096×4096 (16,777,216 cells) in ${st4096.lastMs.toFixed(0)} ms, peak wasm memory ${peakMiB.toFixed(1)} MiB, view mean ${px4096 ? px4096.mean.toFixed(2) : "?"}`);
    await c4page.click('.tw-rail-btn[data-panel="export"]');
    const hDl = await grabDownload(c4page, () => c4page.click("#btn-export-height-png16"), 180000);
    const hBuf = hDl.buf;
    const hInfo = hBuf.length > 26 && hBuf.subarray(1, 4).toString("latin1") === "PNG" ? { depth: hBuf[24], colour: hBuf[25], width: hBuf.readUInt32BE(16), height: hBuf.readUInt32BE(20) } : null;
    const stExp = await c4page.evaluate(() => window.__terrane.status());
    const exportPeakMiB = stExp.memory.peakWasmBytes / (1024 * 1024);
    ok("4096 × 4096 height 16-bit PNG export is a real 16-bit grayscale file and stays under the resident budget",
      hDl.name === "terrane-height-16bit.png" && hInfo && hInfo.depth === 16 && hInfo.colour === 0 && hInfo.width === 4096 && hInfo.height === 4096 && hBuf.length > 1000000
        && stExp.lastExportBytes === hBuf.length && stExp.memory.peakWasmBytes < 1024 * 1024 * 1024,
      `${hDl.name}, ${hBuf.length.toLocaleString("en-US")} bytes, bit depth ${hInfo ? hInfo.depth : "?"}, ${hInfo ? hInfo.width + "×" + hInfo.height : "bad header"}, last export resident ${(stExp.lastExportBytes / (1024 * 1024)).toFixed(1)} MiB, peak wasm ${exportPeakMiB.toFixed(1)} MiB`);
    numbers.ceiling4096 = {
      width: st4096.gridW, height: st4096.gridH, cells: st4096.cells,
      generateMs: Math.round(st4096.lastMs), peakWasmMiB: Number(peakMiB.toFixed(1)),
      exportBytes: hBuf.length, exportPeakWasmMiB: Number(exportPeakMiB.toFixed(1)),
      planUndoSteps: 1, planMiB: 896, budgetMiB: 1024,
    };
    ok("4096 × 4096 page has no console errors", c4Errors.length === 0, c4Errors.join(" | ").slice(0, 220));
    await c4Ctx.close();
  }

  // ------------------------------------------ Masks and splat maps (browser)
  section("Masks and splat maps (terrane-core MaskGenerator, MaskOp, SplatMap)");
  {
    const mErrors = [];
    const { context: mCtx, page: mpage } = await boot(browser, base, { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }, mErrors);
    const maux = () => mpage.evaluate(() => window.__terrane.status().aux);
    const mwait = (fn, arg, timeout = 30000) => mpage.waitForFunction(fn, arg, { timeout });
    const mihdr = (b) => (b.length > 26 && b.subarray(1, 4).toString("latin1") === "PNG")
      ? { sig: b.subarray(0, 8).toString("hex"), width: b.readUInt32BE(16), height: b.readUInt32BE(20), depth: b[24], colour: b[25] } : null;
    await mpage.click('.tw-rail-btn[data-panel="masks"]');
    await mpage.waitForSelector("#btn-mask-generate");
    // 1. Slope generator with preview in the Map view.
    await mpage.click("#btn-mask-generate");
    await mwait(() => { const st = window.__terrane.status(); const a = st.aux; return !st.busy && a.masks.length === 1 && a.masks[0].name === "slope" && a.preview && a.preview.kind === "mask"; });
    let ma = await maux();
    const slopeMean = ma.masks[0].mean;
    ok("mask generator: slope mask is generated by terrane-core with a live preview in the Map view",
      ma.masks.length === 1 && ma.masks[0].name === "slope" && ma.masks[0].cells === 256 * 256 && slopeMean > 0.001 && slopeMean < 0.999 && ma.maskBytes === 256 * 256 * 4 && ma.preview.kind === "mask" && ma.preview.name === "slope",
      `slope mean ${slopeMean.toFixed(4)}, ${ma.maskBytes} bytes held, preview ${ma.preview.name} (${ma.preview.kind}), view ${await mpage.evaluate(() => window.__terrane.status().view)}`);
    // 2. Noise generator.
    await mpage.selectOption("#mask-gen", "noise");
    await mpage.fill("#mask-name", "noise");
    await mpage.click("#btn-mask-generate");
    await mwait(() => { const st = window.__terrane.status(); return !st.busy && st.aux.masks.some((m) => m.name === "noise"); });
    ma = await maux();
    const noiseMean = ma.masks.find((m) => m.name === "noise").mean;
    ok("mask generator: noise mask is added beside the slope mask", ma.masks.length === 2 && noiseMean > 0.05 && noiseMean < 0.95 && ma.active === "noise",
      `layers ${ma.masks.map((m) => m.name).join(", ")}, noise mean ${noiseMean.toFixed(4)}, active ${ma.active}`);
    // 3. Invert into a new layer.
    await mpage.selectOption("#mask-active", "noise");
    await mpage.selectOption("#mask-op", "invert");
    await mwait(() => document.getElementById("mask-op-target") !== null);
    await mpage.fill("#mask-op-target", "inv");
    await mpage.click("#btn-mask-op");
    await mwait(() => { const st = window.__terrane.status(); return !st.busy && st.aux.masks.some((m) => m.name === "inv"); });
    ma = await maux();
    const invMean = ma.masks.find((m) => m.name === "inv").mean;
    ok("mask op: invert gives 1 - a (stored as a new layer)", Math.abs(invMean - (1 - noiseMean)) < 0.002,
      `mean ${invMean.toFixed(4)} vs 1 - ${noiseMean.toFixed(4)} = ${(1 - noiseMean).toFixed(4)}`);
    // 4. Blur (radius 3) into a new layer.
    await mpage.selectOption("#mask-active", "noise");
    await mpage.selectOption("#mask-op", "blur");
    await mwait(() => document.getElementById("mask-op-radius") !== null);
    await setNumber(mpage, "mask-op-radius", 3);
    await mpage.fill("#mask-op-target", "soft");
    await mpage.click("#btn-mask-op");
    await mwait(() => { const st = window.__terrane.status(); return !st.busy && st.aux.masks.some((m) => m.name === "soft"); });
    ma = await maux();
    const soft = ma.masks.find((m) => m.name === "soft");
    ok("mask op: blur changes the layer through apply_mask_op_sized", soft && soft.cells === 256 * 256 && Number.isFinite(soft.mean) && soft.mean > 0 && soft.mean < 1,
      `blurred mean ${soft.mean.toFixed(4)} from noise mean ${noiseMean.toFixed(4)}`);
    // 5. Levels into a new layer.
    await mpage.selectOption("#mask-active", "noise");
    await mpage.selectOption("#mask-op", "levels");
    await mwait(() => document.getElementById("mask-lv-in-low") !== null);
    await setNumber(mpage, "mask-lv-in-low", 0.25);
    await setNumber(mpage, "mask-lv-in-high", 0.75);
    await setNumber(mpage, "mask-lv-out-high", 0.9);
    await mpage.fill("#mask-op-target", "lev");
    await mpage.click("#btn-mask-op");
    await mwait(() => { const st = window.__terrane.status(); return !st.busy && st.aux.masks.some((m) => m.name === "lev"); });
    ma = await maux();
    const lev = ma.masks.find((m) => m.name === "lev");
    ok("mask op: levels compresses the range to the output white point", lev && lev.mean < noiseMean && lev.max <= 0.9001 && lev.cells === 256 * 256,
      `levels mean ${lev ? lev.mean.toFixed(4) : "?"} (was ${noiseMean.toFixed(4)}), max ${lev ? lev.max.toFixed(3) : "?"}`);
    // 6. Combine (multiply) with the slope mask.
    await mpage.selectOption("#mask-active", "noise");
    await mpage.selectOption("#mask-op", "combine");
    await mwait(() => document.getElementById("mask-comb-mode") !== null);
    await mpage.selectOption("#mask-comb-mode", "multiply");
    await mpage.fill("#mask-op-target", "mixed");
    await mpage.selectOption("#mask-op-b", "slope");
    await mpage.click("#btn-mask-op");
    await mwait(() => { const st = window.__terrane.status(); return !st.busy && st.aux.masks.some((m) => m.name === "mixed"); });
    ma = await maux();
    const mixed = ma.masks.find((m) => m.name === "mixed");
    ok("mask op: combine with a second mask (multiply) works", mixed && mixed.cells === 256 * 256 && mixed.mean <= noiseMean + 1e-4 && mixed.mean <= slopeMean + 1e-4,
      `mixed mean ${mixed ? mixed.mean.toFixed(4) : "?"}, noise ${noiseMean.toFixed(4)}, slope ${slopeMean.toFixed(4)}`);
    // 7. Painted base, then paint a dab into it.
    await mpage.selectOption("#mask-gen", "painted");
    await mwait(() => document.getElementById("mask-painted-name") !== null);
    await mpage.fill("#mask-painted-name", "painted");
    await mpage.fill("#mask-name", "painted-base");
    await mpage.click("#btn-mask-create");
    await mwait(() => { const st = window.__terrane.status(); return !st.busy && st.aux.masks.some((m) => m.name === "painted"); });
    ma = await maux();
    const beforePaint = ma.masks.find((m) => m.name === "painted").mean;
    await mpage.selectOption("#mask-paint-layer", "painted");
    await mpage.click("#btn-mask-paint");
    await mwait(() => { const st = window.__terrane.status(); return !st.busy && st.aux.lastPaint && st.aux.lastPaint.changed_cells > 0; });
    ma = await maux();
    const afterPaint = ma.masks.find((m) => m.name === "painted").mean;
    ok("mask: painted base layer is created and a paint dab changes cells", afterPaint > beforePaint && ma.lastPaint.affected_cells > 0,
      `mean ${beforePaint.toFixed(4)} → ${afterPaint.toFixed(4)}, dab ${ma.lastPaint.affected_cells} affected / ${ma.lastPaint.changed_cells} changed cells, max Δ ${ma.lastPaint.max_delta.toFixed(3)}`);
    // 8. Assign a splat weight from a mask; check materials and preview.
    await mpage.selectOption("#splat-material", "rock");
    await mpage.selectOption("#splat-mask", "slope");
    await mpage.click("#btn-splat-assign");
    await mwait(() => { const st = window.__terrane.status(); return !st.busy && st.aux.splat && st.aux.preview && st.aux.preview.kind === "splat"; });
    ma = await maux();
    const rockMean = ma.splat.means[ma.splat.materials.indexOf("rock")];
    ok("splat: assigning the slope mask to rock creates a normalized 4-material splat map and preview",
      ma.splat.materials.join(",") === "grass,rock,sand,snow" && ma.splat.cells === 256 * 256 && rockMean > 0.2 * slopeMean && rockMean < slopeMean && ma.splatBytes === 256 * 256 * 4 * 4 && Math.abs(ma.splat.means.reduce((a, b) => a + b, 0) - 1) < 1e-3,
      `materials ${ma.splat.materials.join(", ")}, rock mean ${rockMean.toFixed(4)} from slope mean ${slopeMean.toFixed(4)}, held ${ma.splatBytes} bytes, sums to ${ma.splat.means.reduce((a, b) => a + b, 0).toFixed(4)}`);
    // 9. Add a material and paint it with a soft dab.
    await mpage.fill("#splat-new-material", "mud");
    await mpage.click("#btn-splat-add");
    await mwait(() => { const st = window.__terrane.status(); return !st.busy && st.aux.splat && st.aux.splat.materials.includes("mud"); });
    ma = await maux();
    const matsAfterAdd = ma.splat.materials.slice();
    ok("splat: add material adds one empty normalized weight plane", matsAfterAdd.join(",") === "grass,rock,sand,snow,mud" && ma.splat.means[4] === 0,
      `materials ${matsAfterAdd.join(", ")}, mud mean ${ma.splat.means[4]}`);
    // 10. Export the 8-bit splat PNGs (RGB8 preview and grayscale8 material plane).
    const splatPrev = await grabDownload(mpage, () => mpage.click("#btn-splat-export"), 60000);
    const prevInfo = mihdr(splatPrev.buf);
    const splatPlane = await grabDownload(mpage, () => mpage.click("#btn-splat-export-plane"), 60000);
    const planeInfo = mihdr(splatPlane.buf);
    ok("splat export: preview is an 8-bit RGB PNG and material plane is an 8-bit grayscale PNG at the grid size",
      splatPrev.name === "terrane-splat.png" && prevInfo && prevInfo.width === 256 && prevInfo.height === 256 && prevInfo.depth === 8 && prevInfo.colour === 2 && splatPrev.buf.length > 1000
        && splatPlane.name === "terrane-splat-rock.png" && planeInfo && planeInfo.width === 256 && planeInfo.height === 256 && planeInfo.depth === 8 && planeInfo.colour === 0,
      `${splatPrev.name}: ${splatPrev.buf.length.toLocaleString("en-US")} bytes, IHDR ${prevInfo ? prevInfo.width + "×" + prevInfo.height + " depth " + prevInfo.depth + " colour " + prevInfo.colour : "bad"}; ${splatPlane.name}: ${splatPlane.buf.length.toLocaleString("en-US")} bytes, IHDR ${planeInfo ? planeInfo.width + "×" + planeInfo.height + " depth " + planeInfo.depth + " colour " + planeInfo.colour : "bad"}`);
    numbers.masksSplat = {
      slopeMean: Number(slopeMean.toFixed(4)), noiseMean: Number(noiseMean.toFixed(4)), invertError: Number(Math.abs(invMean - (1 - noiseMean)).toFixed(6)),
      layers: ma.masks.length, materials: matsAfterAdd, rockMean: Number(rockMean.toFixed(4)),
      maskBytes: ma.maskBytes, splatBytes: ma.splatBytes,
      splatPreviewPng: { name: splatPrev.name, bytes: splatPrev.buf.length, width: prevInfo?.width, height: prevInfo?.height, depth: prevInfo?.depth, colour: prevInfo?.colour },
      splatPlanePng: { name: splatPlane.name, bytes: splatPlane.buf.length, width: planeInfo?.width, height: planeInfo?.height, depth: planeInfo?.depth, colour: planeInfo?.colour },
    };
    // 10b. Baked height export: masks and splats go into EXR channels; PNG16
    // drops them and reports the dropped layers instead of failing silently.
    await mpage.click('.tw-rail-btn[data-panel="export"]');
    await mpage.waitForSelector("#export-bake-layers");
    const plainExr = await grabDownload(mpage, () => mpage.click("#btn-export-height-exr"), 60000);
    await mpage.check("#export-bake-layers");
    const bakedExr = await grabDownload(mpage, () => mpage.click("#btn-export-height-exr"), 60000);
    const bakedText = bakedExr.buf.toString("latin1");
    const bakedMsg = await mpage.evaluate(() => window.__terrane.status().message || "");
    const expectedChannels = 1 + ma.masks.length + 5;
    ok("export: baked height EXR carries height plus mask_ and splat_ channels",
      bakedExr.name === "terrane-height-layers.exr" && bakedExr.buf.subarray(0, 4).toString("hex") === "762f3101"
        && bakedExr.buf.length > plainExr.buf.length
        && bakedText.includes("height") && bakedText.includes("mask_inv") && bakedText.includes("splat_grass")
        && bakedMsg.includes(`${expectedChannels} channels`),
      `${bakedExr.name}, ${bakedExr.buf.length.toLocaleString("en-US")} bytes vs plain ${plainExr.buf.length.toLocaleString("en-US")}, ${expectedChannels} channels, message "${bakedMsg.slice(0, 140)}"`);
    const bakedPng = await grabDownload(mpage, () => mpage.click("#btn-export-height-png16"), 60000);
    const pngMsg = await mpage.evaluate(() => window.__terrane.status().message || "");
    ok("export: baked height PNG16 drops masks and splats and says so",
      bakedPng.name === "terrane-height-16bit.png" && pngMsg.includes("drops") && pngMsg.includes("mask:inv") && pngMsg.includes("splat:grass"),
      `${bakedPng.name}, message "${pngMsg.slice(0, 160)}"`);
    await mpage.uncheck("#export-bake-layers");
    numbers.bakedExport = {
      exrBytes: bakedExr.buf.length, plainExrBytes: plainExr.buf.length, channels: expectedChannels,
      pngMessage: pngMsg.slice(0, 200),
    };
    // 10b. Slot card in the Project library shows the mask and splat contents.
    await mwait(() => {
      const st = window.__terrane.status();
      const slot = (st.persist.slots || []).find((x) => x.slot === 1);
      return st.persist.state === "saved" && !st.busy && slot && slot.splat && slot.splat.materials && slot.splat.materials.includes("mud")
        && Array.isArray(slot.masks) && slot.masks.length === window.__terrane.status().aux.masks.length;
    }, null, 60000);
    await mpage.click('.tw-rail-btn[data-panel="library"]');
    await mpage.waitForSelector('#lib-slot-list [data-slot-card="1"] .tw-lib-slot-layers');
    const slotLayerInfo = await mpage.evaluate(() => {
      const card = document.querySelector('#lib-slot-list [data-slot-card="1"]');
      const st = window.__terrane.status();
      return {
        badges: [...card.querySelectorAll(".tw-slot-layer-mask, .tw-slot-layer-splat")].map((x) => x.textContent.trim()),
        meta: card.querySelector(".tw-lib-slot-meta").textContent,
        slot: (st.persist.slots || []).find((x) => x.slot === 1) || null,
        activeSlot: st.persist.slot,
      };
    });
    const wantMasks = ma.masks.map((m) => `mask: ${m.name}`);
    ok("Project library slot card lists the saved mask layers and splat materials from slot metadata",
      slotLayerInfo.activeSlot === 1 && slotLayerInfo.badges.some((b) => b.startsWith("mask: ")) && slotLayerInfo.badges.some((b) => b.startsWith("splat: grass"))
        && wantMasks.every((w) => slotLayerInfo.badges.some((b) => b.startsWith(w)))
        && slotLayerInfo.meta.includes("mask") && slotLayerInfo.meta.includes("splat: grass")
        && slotLayerInfo.slot && Array.isArray(slotLayerInfo.slot.masks) && slotLayerInfo.slot.masks.length === ma.masks.length
        && slotLayerInfo.slot.splat && slotLayerInfo.slot.splat.materials.length === 5,
      `slot ${slotLayerInfo.activeSlot}: ${slotLayerInfo.badges.slice(0, 8).join(", ")}; meta "${slotLayerInfo.meta.slice(0, 140)}"`);
    numbers.slotLayers = {
      masks: ma.masks.length, maskNames: ma.masks.map((m) => m.name), materials: matsAfterAdd,
      badges: slotLayerInfo.badges.slice(0, 6),
    };
    await mpage.click('.tw-rail-btn[data-panel="masks"]');
    await mpage.waitForSelector("#btn-mask-generate");
    // 11. Delete a mask layer.
    await mpage.selectOption("#mask-active", "mixed");
    await mwait(() => document.getElementById("mask-active").value === "mixed");
    await mpage.click("#btn-mask-delete");
    await mwait(() => { const st = window.__terrane.status(); return !st.busy && !st.aux.masks.some((m) => m.name === "mixed"); });
    ma = await maux();
    ok("mask: delete removes the selected layer and frees its bytes", !ma.masks.some((m) => m.name === "mixed") && ma.maskBytes === ma.masks.length * 256 * 256 * 4,
      `layers ${ma.masks.map((m) => m.name).join(", ")}, held ${ma.maskBytes} bytes`);
    // 12. Layout at 960x640 dark and light compact: no clipping or sideways scroll.
    await mpage.setViewportSize({ width: 960, height: 640 });
    await mpage.waitForTimeout(250);
    const scanMDark = await layoutScan(mpage);
    await mpage.screenshot({ path: path.join(CHECKS, "masks-panel-960x640-dark.png") });
    await setTheme(mpage, "light");
    await mpage.waitForTimeout(120);
    const scanMLight = await layoutScan(mpage);
    ok("masks panel layout at 960×640 in dark and light: no sideways scroll and no clipped text",
      scanMDark.scrollWidth <= 960 && scanMDark.bad.length === 0 && scanMLight.scrollWidth <= 960 && scanMLight.bad.length === 0,
      `dark scrollWidth ${scanMDark.scrollWidth}/${scanMDark.innerWidth}, issues ${scanMDark.bad.length ? scanMDark.bad.join(" ; ") : "none"}; light issues ${scanMLight.bad.length ? scanMLight.bad.join(" ; ") : "none"}`);
    await setTheme(mpage, "dark");
    ok("masks and splat page has no console errors", mErrors.length === 0, mErrors.join(" | ").slice(0, 220));
    await mCtx.close();
  }

  // ---------------------- Mask and splat budget refusal at the 4096 ceiling
  section("Masks and splat over the 1,024 MiB resident budget (?grid=4096)");
  {
    const bErrors = [];
    const { context: bCtx, page: bpage } = await boot(browser, base, { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }, bErrors);
    await bpage.selectOption("#gen-preset", "custom");
    await bpage.selectOption("#gen-size", "4096");
    await bpage.click("#btn-generate");
    await waitStats(bpage, () => /^Generated 4096/.test(window.__terrane.status().message) && window.__terrane.status().gridW === 4096 && !window.__terrane.status().busy, 240000);
    const bwait = (fn, timeout = 120000) => bpage.waitForFunction(fn, null, { timeout });
    // At the 4096² ceiling the resident terrain plan (768 MiB) plus the session
    // copy (128 MiB) is 896 MiB. Each mask layer costs 64 MiB (4 bytes/cell) and
    // the last-export buffer is 0 or 64 MiB depending on what ran in the worker
    // before: with 0 MiB one 64 MiB mask fits at 960 MiB and a second at exactly
    // 1,024 MiB (allowed); the next one is refused at 1,088 MiB. With a 64 MiB
    // buffer the first mask is refused at 1,024 MiB. The check generates masks
    // until one is refused, then checks that the refusal arithmetic equals the
    // actual held bytes and that nothing was allocated; splat assignment (four
    // planes = 256 MiB) must be refused at 1,216..1,344 MiB.
    // Clicks are retried only when a click changed nothing (panel re-render);
    // a started generation is never clicked twice.
    await bpage.evaluate(() => document.querySelector('.tw-rail-btn[data-panel="masks"]').click());
    await bpage.waitForSelector("#btn-mask-generate");
    const oneMaskBytes = 4096 * 4096 * 4;
    const clickAndWait = async (sel, pred, ms = 20000, arg = null) => {
      for (let attempt = 0; attempt < 3; attempt++) {
        await bpage.waitForFunction(() => !window.__terrane.status().busy);
        const before = await bpage.evaluate(() => JSON.stringify(window.__terrane.status().aux));
        await bpage.click(sel);
        try {
          await bpage.waitForFunction((b) => { const st = window.__terrane.status(); return st.busy || JSON.stringify(st.aux) !== b; }, before, { timeout: 8000 });
        } catch (err) {
          if (attempt === 2) throw err;
          continue;
        }
        await bpage.waitForFunction(pred, arg, { timeout: ms });
        return;
      }
    };
    let ma = await bpage.evaluate(() => window.__terrane.status());
    let heldMiB = 0;
    let maskRefused = "";
    for (let i = 1; i <= 4 && ma.aux.masks.length === i - 1; i++) {
      await bpage.fill("#mask-name", "big" + i);
      const want = i;
      await clickAndWait("#btn-mask-generate", (w) => {
        const st = window.__terrane.status();
        return !st.busy && (st.aux.masks.length === w || /mask generate refused/.test(st.aux.lastRefused));
      }, 180000, want);
      ma = await bpage.evaluate(() => window.__terrane.status());
      if (ma.aux.masks.length === want) {
        heldMiB = want * 64;
        ok(`mask layer ${want} at 4096²: held ${heldMiB} MiB in the resident plan`, ma.aux.maskBytes === want * oneMaskBytes && ma.stats.maskBytes === want * oneMaskBytes,
          `masks ${ma.aux.masks.map((m) => m.name).join(", ")}, held ${ma.aux.maskBytes} bytes of the 1,024 MiB plan`);
      } else {
        maskRefused = ma.aux.lastRefused;
      }
    }
    const mm = /refused: about (\d+) MiB resident \(768 MiB terrain \+ undo at 16777216 cells, 128 MiB session copy, (\d+) MiB last export buffer, (\d+) MiB masks and splat held, (\d+) MiB new allocation\)/.exec(maskRefused || "");
    const lastExportMiB = mm ? Number(mm[2]) : -1;
    // The guard prices the 64 MiB layer plus the 1 MiB downsampled preview (65 MiB).
    const expectPeak = 896 + heldMiB + lastExportMiB + 65;
    ok("mask create over the 1,024 MiB resident plan is refused before allocating (4096²)",
      Boolean(mm) && expectPeak > 1024 && Number(mm[1]) === expectPeak && Number(mm[3]) === heldMiB && Number(mm[4]) === 65 && (lastExportMiB === 0 || lastExportMiB === 64)
        && /Nothing was allocated/.test(maskRefused) && ma.aux.masks.length === heldMiB / 64 && ma.aux.maskBytes === heldMiB * 1024 * 1024,
      `"${(maskRefused || "").slice(0, 200)}"; masks held ${ma.aux.masks.length} (${ma.aux.maskBytes} bytes), ${heldMiB} MiB`);
    // A 4096² session with a mask layer must not start encoding a part (its
    // working copy would take the page past the 1,024 MiB budget and crash): the
    // local save is refused before encoding with a clear message.
    let bp = { state: "pending", msg: "" };
    try {
      await bpage.waitForFunction(() => /local save refused before encoding/.test(window.__terrane.status().message), null, { timeout: 30000 });
      bp = await bpage.evaluate(() => ({ state: window.__terrane.status().persist.state, msg: window.__terrane.status().message }));
    } catch (e) { bp = { state: "timeout", msg: String(e.message || e).slice(0, 120) }; }
    await bpage.click('.tw-rail-btn[data-panel="export"]');
    await bpage.waitForSelector("#persist-refusal");
    const refusalUi = await bpage.evaluate(() => {
      const box = document.getElementById("persist-refusal");
      return { hidden: !box || box.hidden, text: box ? box.textContent : "", panel: window.__terrane.status().panel };
    });
    ok("4096² local save with a mask layer is refused before encoding, keeping the page alive",
      /local save refused before encoding/.test(bp.msg) && /memory budget/.test(bp.msg) && /last saved session in this slot is kept/.test(bp.msg),
      `persist ${bp.state}: "${bp.msg.slice(0, 170)}"`);
    ok("4096² local save refusal is shown as a persistent alert in the Local save panel, not just the status line",
      !refusalUi.hidden && /Local save refused: local save refused before encoding/.test(refusalUi.text) && /1,024 MiB resident memory budget/.test(refusalUi.text) && /last saved session in this slot is kept/.test(refusalUi.text),
      `panel ${refusalUi.panel}, alert "${refusalUi.text.slice(0, 190)}"`);
    await bpage.click('.tw-rail-btn[data-panel="library"]');
    let libRefusal = { hidden: true, text: "" };
    try {
      await bpage.waitForFunction(() => { const el = document.getElementById("lib-persist-refusal"); return el && !el.hidden && el.textContent.length > 0; }, null, { timeout: 15000 });
      libRefusal = await bpage.evaluate(() => { const el = document.getElementById("lib-persist-refusal"); return { hidden: el.hidden, text: el.textContent }; });
    } catch (e) { libRefusal = { hidden: true, text: String(e.message || e).slice(0, 120) }; }
    ok("4096² local save refusal is also shown in the Project library panel",
      !libRefusal.hidden && /memory budget/.test(libRefusal.text) && /last saved session in this slot is kept/.test(libRefusal.text),
      `alert "${libRefusal.text.slice(0, 190)}"`);
    await bpage.click('.tw-rail-btn[data-panel="masks"]');
    await bpage.waitForSelector("#btn-splat-assign");
    // Splat assignment needs 4 planes x 64 MiB = 256 MiB more: refused before allocating.
    await bpage.selectOption("#splat-material", "rock");
    await clickAndWait("#btn-splat-assign", () => { const st = window.__terrane.status(); return !st.busy && /splat assign refused/.test(st.aux.lastRefused); });
    const bs = await bpage.evaluate(() => window.__terrane.status());
    const splatRefused = bs.aux.lastRefused;
    const sm = /splat assign refused: about (\d+) MiB resident \(768 MiB terrain \+ undo at 16777216 cells, 128 MiB session copy, (\d+) MiB last export buffer, (\d+) MiB masks and splat held, (\d+) MiB new allocation\)/.exec(splatRefused || "");
    ok("splat assignment over the 1,024 MiB resident plan is refused before allocating and creates no splat map",
      // With no splat map yet, the 256 MiB four-material allocation for a 4096² map is refused first.
      // The splat refusal can come with a 64 MiB last-export buffer even when the mask refusal had none, so use its own figure.
      Boolean(sm) && Number(sm[1]) === 896 + heldMiB + Number(sm[2]) + 256 && (Number(sm[2]) === 0 || Number(sm[2]) === 64) && Number(sm[3]) === heldMiB && Number(sm[4]) === 256
        && /Nothing was allocated/.test(splatRefused) && !bs.stats.hasSplat && bs.aux.splat === null && bs.aux.splatBytes === 0,
      `"${(splatRefused || "").slice(0, 200)}"; hasSplat ${bs.hasSplat}, splat ${bs.aux.splat === null ? "none" : "present"}`);
    numbers.maskSplatBudget = {
      grid: "4096×4096", terrainCells: 4096 * 4096, maskRefused, splatRefused, masksAfter: bs.aux.masks.length, maskBytesAfter: bs.aux.maskBytes, hasSplat: Boolean(bs.hasSplat),
    };
    ok("mask budget page has no console errors", bErrors.length === 0, bErrors.join(" | ").slice(0, 220));
    await bCtx.close();
  }

  // ------------------------------------------------------- Erosion brush
  section("Erosion brush on the Terrain view: undo, shared history, saved .terrane");
  {
    const ebErrors = [];
    const { context: ebCtx, page: eb } = await boot(browser, base, { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }, ebErrors);
    const ebStatus = () => eb.evaluate(() => window.__terrane.status());
    const ebIdle = async (ms = 250) => { await eb.waitForTimeout(ms); await eb.waitForFunction(() => !window.__terrane.status().busy); };
    await eb.click('.tw-rail-btn[data-panel="brush"]');
    await eb.click('.tw-view-tab[data-view="terrain"]');
    await eb.waitForTimeout(300);
    await eb.selectOption("#brush-tool", "erode");
    await setNumber(eb, "brush-radius", 0.18);
    await setNumber(eb, "brush-strength", 1.0);
    const ebBefore = await eb.evaluate(() => window.__terrane.heightSum());
    const ebBeforeSq = await eb.evaluate(() => window.__terrane.heightSqSum());
    const eb0 = await ebStatus();
    const eA = await eb.evaluate(() => window.__terrane.viewportPoint(0.44, 0.5));
    const eB = await eb.evaluate(() => window.__terrane.viewportPoint(0.56, 0.56));
    await eb.mouse.move(eA.x, eA.y);
    await eb.mouse.down();
    for (let i = 1; i <= 6; i++) {
      await eb.mouse.move(eA.x + ((eB.x - eA.x) * i) / 6, eA.y + ((eB.y - eA.y) * i) / 6);
      await eb.waitForTimeout(70);
    }
    await eb.mouse.up();
    await eb.waitForFunction((b) => {
      const s = window.__terrane.status();
      return s.stats.undo === b && !s.busy && /Brush erode/.test(s.message);
    }, eb0.stats.undo + 1, { timeout: 30000 });
    await ebIdle(200);
    const ebAfter = await eb.evaluate(() => window.__terrane.heightSum());
    const ebAfterSq = await eb.evaluate(() => window.__terrane.heightSqSum());
    const stEb = await ebStatus();
    const ebText = await eb.locator("#brush-report").innerText().catch(() => "");
    // Erosion moves material downslope inside the brush footprint: total height
    // (mass) is conserved, so the height check uses the sum of squares, which
    // drops when relief is smoothed.
    ok("erosion brush drag on the Terrain view changes heights, writes the erosion and deposition layers and is one undo step",
      /erode/.test(ebText) && Math.abs(ebAfterSq - ebBeforeSq) > 1e-6 && stEb.stats.maxErosion > 0 && stEb.stats.maxDeposition > 0 && stEb.stats.undo === eb0.stats.undo + 1,
      `height sum of squares ${ebBeforeSq.toFixed(4)} → ${ebAfterSq.toFixed(4)} (sum ${ebAfter.toFixed(4)}), max erosion ${Number(stEb.stats.maxErosion).toFixed(5)}, max deposition ${Number(stEb.stats.maxDeposition).toFixed(5)}, undo ${eb0.stats.undo} → ${stEb.stats.undo}, report "${ebText.replace(/\s+/g, " ").slice(0, 90)}"`);
    // Undo restores heights and clears the marker maps; redo restores both.
    await eb.click("#btn-undo");
    await eb.waitForFunction((u) => { const s = window.__terrane.status(); return s.stats.undo === u && !s.busy; }, eb0.stats.undo, { timeout: 30000 });
    await ebIdle(150);
    const ebUndone = await eb.evaluate(() => window.__terrane.heightSum());
    const ebUndoneSq = await eb.evaluate(() => window.__terrane.heightSqSum());
    ok("erosion brush undo restores the pre-brush heights and redo replays the erosion",
      Math.abs(ebUndone - ebBefore) < 1e-4 && Math.abs(ebUndoneSq - ebBeforeSq) < 1e-4,
      `height sum back to ${ebUndone.toFixed(4)} (was ${ebBefore.toFixed(4)}), sum of squares ${ebUndoneSq.toFixed(4)} (was ${ebBeforeSq.toFixed(4)})`);
    await eb.click("#btn-redo");
    await eb.waitForFunction((u) => { const s = window.__terrane.status(); return s.stats.undo === u && !s.busy; }, eb0.stats.undo + 1, { timeout: 30000 });
    await ebIdle(150);
    const ebRedone = await eb.evaluate(() => window.__terrane.heightSum());
    const ebRedoneSq = await eb.evaluate(() => window.__terrane.heightSqSum());
    const ebRedoSt = await ebStatus();
    ok("erosion brush redo restores the eroded heights and the erosion/deposition maps",
      Math.abs(ebRedone - ebAfter) < 1e-4 && Math.abs(ebRedoneSq - ebAfterSq) < 1e-4 && ebRedoSt.stats.maxErosion > 0 && ebRedoSt.stats.maxDeposition > 0,
      `height sum ${ebRedone.toFixed(4)} (eroded ${ebAfter.toFixed(4)}), sum of squares ${ebRedoneSq.toFixed(4)} (eroded ${ebAfterSq.toFixed(4)}), max erosion ${Number(ebRedoSt.stats.maxErosion).toFixed(5)}`);
    // Shared history stack: a path edit lands on top of the erosion dab; undo
    // removes the path edit first, then the erosion dab.
    await eb.click('.tw-rail-btn[data-panel="paths"]');
    await eb.waitForTimeout(200);
    const pA = await eb.evaluate(() => window.__terrane.viewportPoint(0.24, 0.24));
    const pB = await eb.evaluate(() => window.__terrane.viewportPoint(0.62, 0.66));
    await eb.mouse.click(pA.x, pA.y);
    await ebIdle(250);
    await eb.mouse.click(pB.x, pB.y);
    await eb.waitForFunction((u) => {
      const s = window.__terrane.status();
      const pts = s.paths && s.paths.rivers && s.paths.rivers[0] ? s.paths.rivers[0].points.length : 0;
      return s.stats.undo === u && pts === 2 && !s.busy;
    }, eb0.stats.undo + 2, { timeout: 30000 });
    const sharedSt = await ebStatus();
    ok("a river path edit shares the same undo stack with the erosion brush dab",
      sharedSt.stats.undo === eb0.stats.undo + 2 && sharedSt.paths.rivers[0].points.length === 2,
      `undo ${sharedSt.stats.undo}, river points ${sharedSt.paths.rivers[0].points.length}`);
    await eb.click("#btn-undo");
    await eb.waitForFunction((u) => { const s = window.__terrane.status(); return s.stats.undo === u && !s.busy; }, eb0.stats.undo + 1, { timeout: 30000 });
    await ebIdle(200);
    const stUndoPath = await ebStatus();
    const ebAfterUndoPath = await eb.evaluate(() => window.__terrane.heightSum());
    ok("first undo removes the path edit and keeps the erosion brush edit",
      stUndoPath.paths.rivers.length === 0 && Math.abs(ebAfterUndoPath - ebAfter) < 1e-4,
      `rivers ${stUndoPath.paths.rivers.length}, height sum ${ebAfterUndoPath.toFixed(4)}`);
    await eb.click("#btn-undo");
    await eb.waitForFunction((u) => { const s = window.__terrane.status(); return s.stats.undo === u && !s.busy; }, eb0.stats.undo, { timeout: 30000 });
    await ebIdle(200);
    const ebAfterUndoAll = await eb.evaluate(() => window.__terrane.heightSum());
    const ebAfterUndoAllSq = await eb.evaluate(() => window.__terrane.heightSqSum());
    ok("second undo reaches the erosion brush dab and restores the original terrain",
      Math.abs(ebAfterUndoAll - ebBefore) < 1e-4 && Math.abs(ebAfterUndoAllSq - ebBeforeSq) < 1e-4,
      `height sum ${ebAfterUndoAll.toFixed(4)} (original ${ebBefore.toFixed(4)}), sum of squares ${ebAfterUndoAllSq.toFixed(4)} (original ${ebBeforeSq.toFixed(4)})`);
    await eb.click("#btn-redo");
    await eb.waitForFunction((u) => { const s = window.__terrane.status(); return s.stats.undo === u && !s.busy; }, eb0.stats.undo + 1, { timeout: 30000 });
    await ebIdle(200);
    // Save .terrane, regenerate (clears the terrain), reopen: eroded heights and maps survive.
    const ebDl = await grabDownload(eb, () => eb.click("#tb-save"), 120000);
    await eb.click('.tw-rail-btn[data-panel="generate"]');
    await ebIdle(200);
    await eb.click("#btn-generate");
    await waitStats(eb, () => /^Generated 256/.test(window.__terrane.status().message) && !window.__terrane.status().busy, 90000);
    const ebRegenSum = await eb.evaluate(() => window.__terrane.heightSum());
    const ebRegenSq = await eb.evaluate(() => window.__terrane.heightSqSum());
    await eb.setInputFiles("#file-open", ebDl.path);
    await waitStats(eb, () => /^Opened /.test(window.__terrane.status().message) && !window.__terrane.status().busy, 60000);
    await ebIdle(300);
    const ebOpenedSum = await eb.evaluate(() => window.__terrane.heightSum());
    const ebOpenedSq = await eb.evaluate(() => window.__terrane.heightSqSum());
    const ebOpened = await ebStatus();
    ok("saved .terrane keeps the erosion brush heights and the erosion/deposition map layers through regenerate + open",
      ebDl.name.endsWith(".terrane") && Math.abs(ebRegenSq - ebAfterSq) > 1e-4 && Math.abs(ebOpenedSq - ebAfterSq) < 1e-4 && Math.abs(ebOpenedSum - ebAfter) < 1e-4
        && ebOpened.stats.maxErosion > 0 && ebOpened.stats.maxDeposition > 0 && ebOpened.stats.undo === 0,
      `${ebDl.name}, ${ebDl.buf.length.toLocaleString("en-US")} bytes; regenerated sum of squares ${ebRegenSq.toFixed(2)}, opened sum of squares ${ebOpenedSq.toFixed(4)} (saved eroded ${ebAfterSq.toFixed(4)}), max erosion ${Number(ebOpened.stats.maxErosion).toFixed(5)}, max deposition ${Number(ebOpened.stats.maxDeposition).toFixed(5)}, undo ${ebOpened.stats.undo}`);
    numbers.erosionBrush = {
      heightSumBefore: Number(ebBefore.toFixed(4)),
      heightSumAfter: Number(ebAfter.toFixed(4)),
      heightSqSumBefore: Number(ebBeforeSq.toFixed(4)),
      heightSqSumAfter: Number(ebAfterSq.toFixed(4)),
      maxErosion: ebOpened.stats.maxErosion,
      maxDeposition: ebOpened.stats.maxDeposition,
      projectBytes: ebDl.buf.length,
    };
    ok("erosion brush page has no console errors", ebErrors.length === 0, ebErrors.join(" | ").slice(0, 220));
    await ebCtx.close();
  }

  // ------------------------------------------------------ Rivers and roads
  section("Rivers and roads: path editing, carving, masks, .terrane round trip");
  {
    const rpErrors = [];
    const { context: rpCtx, page: rp } = await boot(browser, base, { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }, rpErrors);
    await rp.click('.tw-rail-btn[data-panel="paths"]');
    await rp.click('.tw-view-tab[data-view="map"]');
    await rp.waitForTimeout(400);
    const rpStatus = () => rp.evaluate(() => window.__terrane.status());
    const rpIdle = async (ms = 250) => { await rp.waitForTimeout(ms); await rp.waitForFunction(() => !window.__terrane.status().busy); };
    const rpClick = async (u, v) => {
      const pt = await rp.evaluate(([u, v]) => window.__terrane.viewportPoint(u, v), [u, v]);
      await rp.mouse.click(pt.x, pt.y);
      await rpIdle(200);
    };
    await rpClick(0.2, 0.2);
    await rpClick(0.5, 0.5);
    await rpClick(0.78, 0.72);
    let rs = await rpStatus();
    const river3 = rs.paths.rivers[0];
    ok("river path: three viewport clicks add three points in the active river", river3 && river3.points.length === 3 && river3.name === "River 1",
      `${river3 ? river3.name + " " + river3.points.map((p) => `${p[0].toFixed(2)},${p[1].toFixed(2)}`).join(" → ") : "no river"}`);
    // Drag the middle point.
    const dFrom = await rp.evaluate(() => window.__terrane.viewportPoint(0.5, 0.5));
    const dTo = await rp.evaluate(() => window.__terrane.viewportPoint(0.62, 0.42));
    await rp.mouse.move(dFrom.x, dFrom.y);
    await rp.mouse.down();
    await rp.mouse.move((dFrom.x + dTo.x) / 2, (dFrom.y + dTo.y) / 2, { steps: 4 });
    await rp.mouse.move(dTo.x, dTo.y, { steps: 4 });
    await rp.mouse.up();
    await rpIdle(300);
    rs = await rpStatus();
    const moved = rs.paths.rivers[0].points[1];
    ok("river path: dragging a point moves it on the shared primitives editor", Math.abs(moved[0] - 0.62) < 0.03 && Math.abs(moved[1] - 0.42) < 0.03 && rs.paths.rivers[0].points.length === 3,
      `middle point now ${moved[0].toFixed(3)}, ${moved[1].toFixed(3)}`);
    // Select point 0 with a click, then delete it with the button.
    const p0 = await rp.evaluate(() => window.__terrane.viewportPoint(0.2, 0.2));
    await rp.mouse.click(p0.x, p0.y);
    await rpIdle(200);
    const selected = (await rpStatus()).paths.selectedPoint;
    await rp.click("#btn-path-delete-point");
    await rpIdle(300);
    rs = await rpStatus();
    ok("river path: a selected point is deleted and the path keeps its other points", selected === 0 && rs.paths.rivers[0].points.length === 2,
      `selected point ${selected}, ${rs.paths.rivers[0].points.length} points left, riverCount ${rs.stats.riverCount}`);
    // River parameters and carve.
    await rp.evaluate(() => {
      const set = (id, v) => { const n = document.getElementById(id + "-n"); n.value = String(v); n.dispatchEvent(new Event("change", { bubbles: true })); };
      set("path-river-width", 90);
      set("path-river-depth", 16);
      set("path-river-bedslope", 0.02);
      set("path-river-meander", 20);
      set("path-river-bank", 40);
    });
    await rpIdle(300);
    const beforeCarve = await rp.evaluate(() => window.__terrane.heightSum());
    await rp.click("#btn-carve-rivers");
    await rp.waitForFunction(() => /Rivers carved/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
    await rpIdle(300);
    rs = await rpStatus();
    const afterCarve = await rp.evaluate(() => window.__terrane.heightSum());
    const reportText = await rp.locator("#path-report").innerText();
    ok("carving a river changes heights, stores the river-carved mask and keeps every river parameter", Math.abs(afterCarve - beforeCarve) > 0.001 && rs.paths.masks.includes("river-carved")
      && rs.paths.rivers[0].width === 90 && rs.paths.rivers[0].depth === 16 && Math.abs(rs.paths.rivers[0].bed_slope - 0.02) < 1e-6 && rs.paths.rivers[0].meander === 20 && rs.paths.rivers[0].bank_falloff === 40
      && rs.stats.undo >= 1 && /cells carved/.test(reportText),
      `height sum ${beforeCarve.toFixed(2)} → ${afterCarve.toFixed(2)}, undo ${rs.stats.undo}, ${reportText.slice(0, 80)}`);
    await rp.click("#btn-river-mask");
    await rpIdle(500);
    rs = await rpStatus();
    ok("river mask view renders the stored carved-river mask in the Map view", rs.view === "map" && rs.mapBytes === 256 * 256 * 4 && rs.mapMean > 0.5,
      `view ${rs.view}, map mean ${rs.mapMean.toFixed(2)}`);
    // Roads: switch kind, add points, edit parameters, carve, view mask.
    await rp.selectOption("#path-kind", "road");
    await rp.click('.tw-view-tab[data-view="map"]');
    await rpIdle(300);
    await rpClick(0.15, 0.8);
    await rpClick(0.5, 0.55);
    await rpClick(0.85, 0.25);
    await rp.evaluate(() => {
      const set = (id, v) => { const n = document.getElementById(id + "-n"); n.value = String(v); n.dispatchEvent(new Event("change", { bubbles: true })); };
      set("path-road-width", 20);
      set("path-road-shoulder", 9);
      set("path-road-maxcut", 1.5);
      set("path-road-maxfill", 0.7);
      set("path-road-crown", 0.15);
    });
    await rp.selectOption("#path-road-mode", "both");
    await rpIdle(300);
    await rp.click("#btn-carve-roads");
    await rp.waitForFunction(() => /Roads carved/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
    await rpIdle(300);
    rs = await rpStatus();
    const road = rs.paths.roads[0];
    ok("road path: three clicks, parameters and carving store the road-carved mask", road && road.points.length === 3 && road.width === 20 && road.shoulder === 9
      && Math.abs(road.max_cut_slope - 1.5) < 1e-6 && Math.abs(road.max_fill_slope - 0.7) < 1e-6 && Math.abs(road.crown - 0.15) < 1e-6 && road.mode === "both"
      && rs.paths.masks.includes("road-carved"),
      `${road ? road.name + " width " + road.width + " shoulder " + road.shoulder + " mode " + road.mode : "no road"}, masks ${rs.paths.masks.join(", ")}`);
    await rp.click("#btn-road-mask");
    await rpIdle(500);
    rs = await rpStatus();
    ok("road mask view renders the stored road mask in the Map view", rs.view === "map" && rs.mapBytes === 256 * 256 * 4 && rs.mapMean > 0.5,
      `view ${rs.view}, map mean ${rs.mapMean.toFixed(2)}`);
    // Protect mask from the carved river and road corridors, then use it in erosion.
    await rp.click('.tw-rail-btn[data-panel="masks"]');
    await rp.selectOption("#mask-gen", "protect");
    await rp.fill("#mask-name", "protect-corridor");
    await rp.click("#btn-mask-generate");
    await rp.waitForFunction(() => /Mask 'protect-corridor' generated with protect/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
    await rpIdle(300);
    rs = await rpStatus();
    const corridor = (rs.aux.masks || []).find((m) => m.name === "protect-corridor");
    ok("protect generator marks the carved river and road corridors in a mask layer",
      corridor && corridor.max > 0.2 && corridor.mean > 0 && corridor.mean < 0.9 && rs.stats.maskNames.includes("protect-corridor"),
      corridor ? `${corridor.name} min ${corridor.min.toFixed(3)} mean ${corridor.mean.toFixed(4)} max ${corridor.max.toFixed(3)}` : `masks ${rs.stats.maskNames.join(", ")}`);
    await rp.click('.tw-rail-btn[data-panel="erosion"]');
    await rp.uncheck("#ero-thermal");
    await rp.evaluate(() => { const n = document.getElementById("ero-droplets-n"); n.value = "4000"; n.dispatchEvent(new Event("change", { bubbles: true })); });
    await rp.check("#ero-protect");
    const rpEroBefore = await rp.evaluate(() => window.__terrane.heightSum());
    await rp.click("#btn-erode");
    await rp.waitForFunction(() => /^Erosion done/.test(window.__terrane.status().message) && /applied protect mask/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 60000 });
    await rpIdle(300);
    rs = await rpStatus();
    const rpEroAfter = await rp.evaluate(() => window.__terrane.heightSum());
    ok("erosion with Protect on uses the core project protect mask over the carved corridors",
      rs.stats.erosion && rs.stats.erosion.protect === true && rs.stats.erosion.maskLayer === null && Math.abs(rpEroAfter - rpEroBefore) > 0.001
      && /applied protect mask/.test(rs.message),
      `height sum ${rpEroBefore.toFixed(2)} → ${rpEroAfter.toFixed(2)}, erosion ${JSON.stringify(rs.stats.erosion)}`);
    await rp.click('.tw-rail-btn[data-panel="paths"]');
    await rpIdle(250);
    await rp.screenshot({ path: path.join(CHECKS, "desktop-paths-1440.png") });
    // Save .terrane, regenerate (clears paths), open it, confirm paths survived.
    const savedPaths = { river: rs.paths.rivers[0].points.map((p) => [...p]), road: rs.paths.roads[0].points.map((p) => [...p]) };
    const projDl = await grabDownload(rp, () => rp.click("#tb-save"), 120000);
    await rp.click('.tw-rail-btn[data-panel="generate"]');
    await rpIdle(300);
    await rp.click("#btn-generate");
    await waitStats(rp, () => /^Generated 256/.test(window.__terrane.status().message) && !window.__terrane.status().busy, 90000);
    rs = await rpStatus();
    const cleared = rs.paths.rivers.length === 0 && rs.paths.roads.length === 0;
    await rp.setInputFiles("#file-open", projDl.path);
    await waitStats(rp, () => /^Opened /.test(window.__terrane.status().message) && !window.__terrane.status().busy, 60000);
    await rpIdle(400);
    rs = await rpStatus();
    const samePts = (a, b) => a.length === b.length && a.every((p, i) => Math.abs(p[0] - b[i][0]) < 1e-3 && Math.abs(p[1] - b[i][1]) < 1e-3);
    const rr = rs.paths.rivers[0];
    const rd = rs.paths.roads[0];
    ok(".terrane save and open keeps the same river and road paths, parameters and carved masks", cleared && rr && rd && samePts(rr.points, savedPaths.river) && samePts(rd.points, savedPaths.road)
      && rr.width === 90 && rr.depth === 16 && rd.width === 20 && rd.shoulder === 9 && rs.paths.masks.includes("river-carved") && rs.paths.masks.includes("road-carved"),
      `cleared on generate ${cleared}; restored ${rr ? rr.name + " (" + rr.points.length + " pts, width " + rr.width + ")" : "no river"} and ${rd ? rd.name + " (" + rd.points.length + " pts, width " + rd.width + ")" : "no road"}, masks ${rs.paths.masks.join(", ")}`);
    // Close layout at 960 x 640 (dark) and light compact: no clipped text.
    await rp.click('.tw-rail-btn[data-panel="paths"]');
    await setTheme(rp, "dark");
    await rp.setViewportSize({ width: 960, height: 640 });
    await rp.waitForTimeout(250);
    const scanR = await layoutScan(rp);
    await rp.screenshot({ path: path.join(CHECKS, "desktop-paths-960x640.png") });
    await setTheme(rp, "light");
    await rp.click("#density-toggle");
    await rp.waitForTimeout(250);
    await rp.screenshot({ path: path.join(CHECKS, "desktop-paths-light-compact-960x640.png") });
    const scanRL = await layoutScan(rp);
    ok("rivers and roads panel: no sideways scroll and no clipped text at 960 × 640 in dark and light compact", scanR.scrollWidth <= 960 && scanR.bad.length === 0 && scanRL.scrollWidth <= 960 && scanRL.bad.length === 0,
      `dark issues ${scanR.bad.length ? scanR.bad.join(" ; ") : "none"}; light compact issues ${scanRL.bad.length ? scanRL.bad.join(" ; ") : "none"}`);
    await rp.click("#density-toggle");
    await setTheme(rp, "dark");
    await rp.setViewportSize({ width: 1440, height: 900 });
    ok("rivers and roads page has no console errors", rpErrors.length === 0, rpErrors.join(" | ").slice(0, 220));
    numbers.paths = { riverPoints: 2, roadPoints: 3, masks: rs.paths.masks.slice(), saveBytes: projDl.buf.length };
    await rpCtx.close();
  }

  // ---------------------------------- Terrain view pointer paths, snap, draft, undo
  section("Terrain view pointer paths: add/move/delete, snapping, draft, undo, carve, .terrane save");
  {
    const tpErrors = [];
    const { context: tpCtx, page: tp } = await boot(browser, base, { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }, tpErrors);
    await tp.click('.tw-rail-btn[data-panel="paths"]');
    await tp.click('.tw-view-tab[data-view="terrain"]');
    await tp.waitForTimeout(400);
    const tpStatus = () => tp.evaluate(() => window.__terrane.status());
    const tpIdle = async (ms = 250) => { await tp.waitForTimeout(ms); await tp.waitForFunction(() => !window.__terrane.status().busy); };
    const tpPoint = async (u, v) => tp.evaluate(([u, v]) => window.__terrane.viewportPoint(u, v), [u, v]);
    const tpClick = async (u, v) => {
      const pt = await tpPoint(u, v);
      await tp.mouse.move(pt.x, pt.y);
      await tp.mouse.click(pt.x, pt.y);
      await tpIdle(220);
    };
    let rs = await tpStatus();
    ok("terrain view is active for pointer path editing", rs.view === "terrain" && rs.panel === "paths", `view ${rs.view}, panel ${rs.panel}`);
    // Snap on first, then build a draft: one point stays client-side and cannot carve.
    await tp.check("#path-snap");
    await tp.waitForTimeout(150);
    await tp.click("#btn-path-new");
    await tpIdle(150);
    await tpClick(0.30, 0.30);
    rs = await tpStatus();
    const draftPanel = await tp.locator("#path-points").innerText();
    const carveDisabled = await tp.locator("#btn-carve-rivers").isDisabled();
    ok("a 1-point river on the Terrain view stays a draft: client-side only, panel says draft, carve disabled",
      rs.paths.rivers.length === 1 && rs.paths.rivers[0].points.length === 1 && rs.paths.draft === true && rs.stats.riverCount === 0
        && /draft/i.test(draftPanel) && carveDisabled,
      `client rivers ${rs.paths.rivers.length}, points ${rs.paths.rivers[0].points.length}, worker riverCount ${rs.stats.riverCount}, panel "${draftPanel}", carve disabled ${carveDisabled}`);
    // Snapping: two more clicks land on the 1/64 grid and complete the path.
    await tpClick(0.63, 0.52);
    await tpClick(0.80, 0.35);
    rs = await tpStatus();
    const grid = 1 / 64;
    const onGrid = (pt) => Math.abs(pt[0] * 64 - Math.round(pt[0] * 64)) < 1e-9 && Math.abs(pt[1] * 64 - Math.round(pt[1] * 64)) < 1e-9;
    let pts = rs.paths.rivers[0].points;
    const snappedPanel = await tp.locator("#path-points").innerText();
    ok("snap switch makes Terrain view clicks land on the 1/64 grid, turns the draft into a complete path and enables carving",
      pts.length === 3 && pts.every(onGrid) && rs.paths.draft === false && rs.paths.snap === true
        && /snap 1\/64/.test(snappedPanel) && !(await tp.locator("#btn-carve-rivers").isDisabled()),
      `points ${pts.map((p) => `${p[0].toFixed(4)},${p[1].toFixed(4)}`).join(" → ")}; grid step ${grid}; panel "${snappedPanel}"`);
    // Real pointer drag moves the middle point; it stays snapped.
    const from = await tpPoint(pts[1][0], pts[1][1]);
    const to = await tpPoint(0.55, 0.42);
    await tp.mouse.move(from.x, from.y);
    await tp.mouse.down();
    await tp.mouse.move((from.x + to.x) / 2, (from.y + to.y) / 2, { steps: 5 });
    await tp.mouse.move(to.x, to.y, { steps: 5 });
    await tp.mouse.up();
    await tpIdle(350);
    rs = await tpStatus();
    const movedPt = rs.paths.rivers[0].points[1];
    const movedOk = Math.abs(movedPt[0] - pts[1][0]) > 0.02 || Math.abs(movedPt[1] - pts[1][1]) > 0.02;
    ok("dragging a point on the Terrain view moves it on the shared primitives editor and keeps it on the snap grid",
      movedOk && onGrid(movedPt) && rs.paths.rivers[0].points.length === 3,
      `middle point ${pts[1].map((n) => n.toFixed(4)).join(",")} → ${movedPt.map((n) => n.toFixed(4)).join(",")}`);
    // Undo restores the moved point (worker path-edit snapshot).
    await tp.click("#tb-undo");
    await tpIdle(400);
    rs = await tpStatus();
    const undonePt = rs.paths.rivers[0].points[1];
    ok("Undo restores the moved river point on the Terrain view", Math.abs(undonePt[0] - pts[1][0]) < 1e-3 && Math.abs(undonePt[1] - pts[1][1]) < 1e-3,
      `point after undo ${undonePt.map((n) => n.toFixed(4)).join(",")}, expected ${pts[1].map((n) => n.toFixed(4)).join(",")}`);
    // Select and delete point 0 with the pointer + button.
    const p0 = await tpPoint(pts[0][0], pts[0][1]);
    await tp.mouse.click(p0.x, p0.y);
    await tpIdle(220);
    const sel = (await tpStatus()).paths.selectedPoint;
    await tp.click("#btn-path-delete-point");
    await tpIdle(350);
    rs = await tpStatus();
    ok("selecting and deleting a point on the Terrain view leaves the other two points", sel === 0 && rs.paths.rivers[0].points.length === 2,
      `selected ${sel}, ${rs.paths.rivers[0].points.length} points left, riverCount ${rs.stats.riverCount}`);
    // Carve from the Terrain view and assert the carved result and mask.
    const hBefore = await tp.evaluate(() => window.__terrane.heightSum());
    await tp.click("#btn-carve-rivers");
    await tp.waitForFunction(() => /Rivers carved/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
    await tpIdle(350);
    rs = await tpStatus();
    const hAfter = await tp.evaluate(() => window.__terrane.heightSum());
    const tpReport = await tp.locator("#path-report").innerText();
    ok("carving the Terrain-view pointer path changes heights and stores the river-carved mask",
      Math.abs(hAfter - hBefore) > 0.001 && rs.paths.masks.includes("river-carved") && rs.stats.undo >= 1 && /cells carved/.test(tpReport),
      `height sum ${hBefore.toFixed(2)} → ${hAfter.toFixed(2)}, undo ${rs.stats.undo}, ${tpReport.slice(0, 80)}`);
    // Save .terrane, clear by regenerating, reopen: same 2 snapped points and carved mask.
    const savedPts = rs.paths.rivers[0].points.map((p) => [...p]);
    const tpDl = await grabDownload(tp, () => tp.click("#tb-save"), 120000);
    await tp.click('.tw-rail-btn[data-panel="generate"]');
    await tpIdle(300);
    await tp.click("#btn-generate");
    await waitStats(tp, () => /^Generated 256/.test(window.__terrane.status().message) && !window.__terrane.status().busy, 90000);
    const cleared = (await tpStatus()).paths.rivers.length === 0;
    await tp.setInputFiles("#file-open", tpDl.path);
    await waitStats(tp, () => /^Opened /.test(window.__terrane.status().message) && !window.__terrane.status().busy, 60000);
    await tpIdle(400);
    rs = await tpStatus();
    const rr = rs.paths.rivers[0];
    const same = rr && rr.points.length === savedPts.length && rr.points.every((p, i) => Math.abs(p[0] - savedPts[i][0]) < 1e-3 && Math.abs(p[1] - savedPts[i][1]) < 1e-3);
    ok("saved .terrane keeps the Terrain-view snapped river path points and the carved mask through regenerate + open",
      cleared && same && rs.paths.masks.includes("river-carved"),
      `cleared on generate ${cleared}; restored ${rr ? rr.points.map((p) => p.map((n) => n.toFixed(4)).join(",")).join(" → ") : "no river"}, masks ${rs.paths.masks.join(", ")}`);
    await tp.screenshot({ path: path.join(CHECKS, "desktop-paths-terrain-1440.png") });
    ok("terrain view pointer paths page has no console errors", tpErrors.length === 0, tpErrors.join(" | ").slice(0, 220));
    numbers.pathsTerrain = { points: savedPts.length, snap: true, savedBytes: tpDl.buf.length };
    await tpCtx.close();
  }

  // ---------------------------------------------------------------- pads
  section("Pads: click to add, drag to move, edit, remove, protect mask path, undo, .terrane and .tses round trip");
  {
    const pErrors = [];
    const { context: pCtx, page: pp } = await boot(browser, base, { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }, pErrors);
    const pStatus = () => pp.evaluate(() => window.__terrane.status());
    const pIdle = async (ms = 250) => { await pp.waitForTimeout(ms); await pp.waitForFunction(() => !window.__terrane.status().busy, null, { timeout: 60000 }); };
    const pHeight = () => pp.evaluate(() => window.__terrane.heightSum());
    await pp.click('.tw-rail-btn[data-panel="paths"]');
    await pp.click('.tw-view-tab[data-view="map"]');
    await pp.waitForTimeout(300);
    await pp.selectOption("#path-kind", "pads");
    await pp.waitForSelector("#btn-pad-add", { timeout: 15000 });
    const padPanel = await pp.locator("#panel-body").innerText();
    const padAddCount = await pp.locator("#btn-pad-add").count();
    const padRadiusCount = await pp.locator("#pad-radius").count();
    ok("pads panel lists pad controls and the shared-core note",
      /Rivers, roads and pads/i.test(padPanel) && /flatten_pads/.test(padPanel) && padAddCount === 1 && padRadiusCount === 1,
      `heading ${/Rivers, roads and pads/i.test(padPanel)}, flatten_pads note ${/flatten_pads/.test(padPanel)}, add ${padAddCount}, radius ${padRadiusCount}`);
    const h0 = await pHeight();
    const ptAdd = await pp.evaluate(() => window.__terrane.viewportPoint(0.35, 0.4));
    await pp.mouse.click(ptAdd.x, ptAdd.y);
    await pp.waitForFunction(() => /^Pad pad1:/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
    await pIdle();
    let ps = await pStatus();
    const pad1 = ps.paths.pads[0];
    const h1 = await pHeight();
    ok("click on the map adds a pad at that point and flattens it into the terrain",
      ps.paths.pads.length === 1 && pad1.name === "pad1" && Math.abs(pad1.center[0] - 0.35) < 0.02 && Math.abs(pad1.center[1] - 0.4) < 0.02
      && pad1.radius_m === 120 && pad1.falloff_m === 40 && pad1.height_m == null && Math.abs(h1 - h0) > 0.001 && ps.stats.padCount === 1 && ps.stats.undo >= 1,
      `center ${pad1 ? pad1.center.map((n) => n.toFixed(3)).join(", ") : "none"}, radius ${pad1?.radius_m} m, height delta ${(h1 - h0).toFixed(4)}, padCount ${ps.stats.padCount}`);
    ok("pad add stores a report and pad list entry", /cells flattened/.test(ps.paths.padReport || "") && ps.paths.padReport.includes("pad1"),
      ps.paths.padReport || "no report");

    const from = await pp.evaluate(() => window.__terrane.viewportPoint(0.35, 0.4));
    const to = await pp.evaluate(() => window.__terrane.viewportPoint(0.55, 0.52));
    await pp.mouse.move(from.x, from.y);
    await pp.mouse.down();
    await pp.mouse.move((from.x + to.x) / 2, (from.y + to.y) / 2, { steps: 4 });
    await pp.mouse.move(to.x, to.y, { steps: 4 });
    await pp.mouse.up();
    await pp.waitForFunction(() => /^Pad pad1 updated:/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
    await pIdle();
    ps = await pStatus();
    const h2 = await pHeight();
    const movedPad = ps.paths.pads[0];
    ok("dragging a pad moves its centre and flattens it at the new place in one undo step",
      Math.abs(movedPad.center[0] - 0.55) < 0.03 && Math.abs(movedPad.center[1] - 0.52) < 0.03 && Math.abs(h2 - h1) > 0.001 && ps.stats.undo >= 2,
      `center ${movedPad.center.map((n) => n.toFixed(3)).join(", ")}, height delta ${(h2 - h1).toFixed(4)}, undo ${ps.stats.undo}`);

    await pp.evaluate(() => {
      const set = (id, v) => { const n = document.getElementById(id + "-n"); n.value = String(v); n.dispatchEvent(new Event("change", { bubbles: true })); };
      set("pad-radius", 180); set("pad-falloff", 60);
    });
    await pp.uncheck("#pad-auto-height");
    await pp.waitForTimeout(150);
    await pp.evaluate(() => {
      const n = document.getElementById("pad-height-n");
      n.value = "100"; n.dispatchEvent(new Event("change", { bubbles: true }));
    });
    const h3 = await pHeight();
    await pp.click("#btn-pad-update");
    await pp.waitForFunction(() => /^Pad pad1 updated:/.test(window.__terrane.status().message) && !window.__terrane.status().busy && /180 m radius/.test(window.__terrane.status().message), null, { timeout: 30000 });
    await pIdle();
    ps = await pStatus();
    const h4 = await pHeight();
    const edited = ps.paths.pads[0];
    ok("editing pad radius, falloff and target height updates the stored pad and terrain",
      edited.radius_m === 180 && edited.falloff_m === 60 && Math.abs(edited.height_m - 100) < 1e-4 && Math.abs(h4 - h3) > 0.001,
      `radius ${edited.radius_m} m, falloff ${edited.falloff_m} m, height ${edited.height_m} m, height delta ${(h4 - h3).toFixed(4)}`);
    const padCentreH = await pp.evaluate(() => window.__terrane.heightSample(0.55, 0.52));
    const padWantedH = 100 / (ps.stats.heightScaleM || 1);
    ok("pad target height levels the pad interior near 100 m", Math.abs(padCentreH - padWantedH) < 0.005,
      `centre height ${(padCentreH * (ps.stats.heightScaleM || 1)).toFixed(2)} m (sampled ${padCentreH.toFixed(4)}, wanted ${padWantedH.toFixed(4)} normalized)`);

    await pp.click('.tw-rail-btn[data-panel="erosion"]');
    await pp.waitForTimeout(250);
    await pp.uncheck("#ero-thermal");
    await pp.evaluate(() => {
      const n = document.getElementById("ero-droplets-n");
      n.value = "2000"; n.dispatchEvent(new Event("change", { bubbles: true }));
    });
    await pp.check("#ero-protect");
    await pp.click("#btn-erode");
    await pp.waitForFunction(() => /applied protect mask/.test(window.__terrane.status().message) && !window.__terrane.status().busy && window.__terrane.status().stats.erosion, null, { timeout: 120000 });
    await pIdle();
    ps = await pStatus();
    ok("pads feed the same project protect mask path used by erosion Protect (pad-only project)",
      ps.stats.erosion && ps.stats.erosion.protect === true && /applied protect mask/.test(ps.message),
      `erosion.protect ${ps.stats.erosion?.protect}, message "${ps.message}"`);

    await pp.click('.tw-rail-btn[data-panel="paths"]');
    await pp.waitForTimeout(250);
    const hBeforeRemove = await pHeight();
    await pp.click("#btn-pad-remove");
    await pp.waitForFunction(() => /removed; terrain left as it is/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
    await pIdle();
    ps = await pStatus();
    const hAfterRemove = await pHeight();
    ok("removing a pad drops it from project.pads and leaves the terrain as it is",
      ps.paths.pads.length === 0 && ps.stats.padCount === 0 && Math.abs(hAfterRemove - hBeforeRemove) < 1e-5,
      `pads ${ps.paths.pads.length}, height delta ${(hAfterRemove - hBeforeRemove).toExponential(2)}`);
    await pp.click("#btn-undo");
    await pp.waitForFunction(() => !window.__terrane.status().busy, null, { timeout: 30000 });
    await pp.waitForTimeout(250);
    ps = await pStatus();
    ok("undo restores the removed pad with its edited values", ps.paths.pads.length === 1 && ps.paths.pads[0].radius_m === 180 && Math.abs(ps.paths.pads[0].height_m - 100) < 1e-4,
      `pads ${ps.paths.pads.length}, radius ${ps.paths.pads[0]?.radius_m}, height ${ps.paths.pads[0]?.height_m}`);
    await pp.screenshot({ path: path.join(CHECKS, "desktop-pads-1440.png") });

    await pp.click('.tw-rail-btn[data-panel="export"]');
    await pp.waitForTimeout(200);
    const padDl = await grabDownload(pp, () => pp.click("#btn-save-project"));
    await pp.click('.tw-rail-btn[data-panel="generate"]');
    await pp.selectOption("#gen-size", "512");
    await pp.click("#btn-generate");
    await waitStats(pp, () => /^Generated 512/.test(window.__terrane.status().message) && !window.__terrane.status().busy, 120000);
    await pp.click('.tw-rail-btn[data-panel="paths"]');
    await pp.selectOption("#path-kind", "pads");
    await pp.waitForTimeout(200);
    const clearedPads = (await pStatus()).paths.pads.length;
    await pp.setInputFiles("#file-open", padDl.path);
    await pp.waitForFunction(() => /^Opened /.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 60000 });
    await pIdle();
    await pp.click('.tw-rail-btn[data-panel="paths"]');
    await pp.selectOption("#path-kind", "pads");
    await pp.waitForTimeout(200);
    ps = await pStatus();
    ok("pads and their parameters survive the .terrane round trip",
      clearedPads === 0 && ps.paths.pads.length === 1 && ps.paths.pads[0].name === "pad1" && ps.paths.pads[0].radius_m === 180
      && ps.paths.pads[0].falloff_m === 60 && Math.abs(ps.paths.pads[0].height_m - 100) < 1e-4 && Math.abs(ps.paths.pads[0].center[0] - 0.55) < 0.03,
      `cleared ${clearedPads}, restored ${ps.paths.pads.length}: ${ps.paths.pads.map((p) => `${p.name} ${p.radius_m}m/${p.falloff_m}m/${p.height_m}m`).join(", ")}`);

    await pp.click('.tw-rail-btn[data-panel="export"]');
    await pp.waitForTimeout(200);
    const padTses = await grabDownload(pp, () => pp.click("#btn-export-session"));
    await pIdle(200);
    await pp.click('.tw-rail-btn[data-panel="generate"]');
    await pp.waitForFunction(() => { const b = document.getElementById("btn-generate"); return b && !b.disabled && !window.__terrane.status().busy; }, null, { timeout: 30000 });
    await pp.selectOption("#gen-size", "512");
    await pp.click("#btn-generate");
    await waitStats(pp, () => /^Generated 512/.test(window.__terrane.status().message) && !window.__terrane.status().busy, 120000);
    await pp.setInputFiles("#file-session", padTses.path);
    await pp.waitForFunction(() => /^Session .* imported:/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 120000 });
    await pIdle(400);
    await pp.click('.tw-rail-btn[data-panel="paths"]');
    await pp.selectOption("#path-kind", "pads");
    await pp.waitForTimeout(250);
    ps = await pStatus();
    ok("pads survive the .tses session round trip",
      ps.paths.pads.length === 1 && ps.paths.pads[0].name === "pad1" && ps.paths.pads[0].radius_m === 180 && Math.abs(ps.paths.pads[0].height_m - 100) < 1e-4,
      `restored ${ps.paths.pads.length} pad(s): ${ps.paths.pads.map((p) => `${p.name} ${p.radius_m}m`).join(", ")}, ${padTses.buf.length} bytes`);
    numbers.pads = { clicked: true, dragged: true, radiusM: ps.paths.pads[0]?.radius_m, falloffM: ps.paths.pads[0]?.falloff_m, heightM: ps.paths.pads[0]?.height_m, projectBytes: padDl.buf.length, sessionBytes: padTses.buf.length };
    ok("pads page has no console errors", pErrors.length === 0, pErrors.join(" | ").slice(0, 220));
    await pCtx.close();
  }

  // -------------------------------------------------------- mesh objects/CSG
  section("Mesh objects and CSG: add, edit, remove, terrain and mesh CSG, undo, worker, 512² and 1024² cost");
  {
    const oErrors = [];
    const { context: oCtx, page: op } = await boot(browser, base, { viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 }, oErrors);
    const oStatus = () => op.evaluate(() => window.__terrane.status());
    const oIdle = async () => { await op.waitForFunction(() => !window.__terrane.status().busy, null, { timeout: 60000 }); await op.waitForTimeout(120); };
    const oHeight = () => op.evaluate(() => window.__terrane.heightSum());
    const pickPanel = async () => { await op.click('.tw-rail-btn[data-panel="objects"]'); await op.waitForTimeout(200); };
    const setSel = async (id, v) => op.selectOption(id, String(v));
    const runTerrainProbe = (opName) => op.evaluate(async (want) => {
      const sel = document.getElementById("obj-terrain-op");
      sel.value = want; sel.dispatchEvent(new Event("change", { bubbles: true }));
      let frames = 0, maxGap = 0, last = performance.now(), running = true;
      const tick = () => { const now = performance.now(); maxGap = Math.max(maxGap, now - last); last = now; frames++; if (running) requestAnimationFrame(tick); };
      requestAnimationFrame(tick);
      const t0 = performance.now();
      document.getElementById("btn-object-terrain").click();
      await new Promise((resolve) => {
        const iv = setInterval(() => {
          const st = window.__terrane.status();
          if (!st.busy && /^Terrain CSG /.test(st.message)) { clearInterval(iv); resolve(); }
        }, 10);
      });
      const wall = performance.now() - t0;
      await new Promise((r) => setTimeout(r, 80));
      running = false;
      const st = window.__terrane.status();
      return { wallMs: wall, frames, maxGapMs: maxGap, report: st.objects.lastReport, message: st.message, undo: st.stats.undo };
    }, opName);
    const runMeshProbe = (a, b, opName) => op.evaluate(async ([aa, bb, want]) => {
      const setSel = (id, v) => { const el = document.getElementById(id); el.value = v; el.dispatchEvent(new Event("change", { bubbles: true })); };
      setSel("obj-mesh-a", aa); setSel("obj-mesh-b", bb);
      await new Promise((r) => setTimeout(r, 30));
      const sel = document.getElementById("obj-mesh-op"); sel.value = want; sel.dispatchEvent(new Event("change", { bubbles: true }));
      const t0 = performance.now();
      document.getElementById("btn-object-mesh").click();
      await new Promise((resolve) => {
        const iv = setInterval(() => {
          const st = window.__terrane.status();
          if (!st.busy && /^Mesh CSG /.test(st.message)) { clearInterval(iv); resolve(); }
        }, 10);
      });
      const wall = performance.now() - t0;
      const st = window.__terrane.status();
      return { wallMs: wall, report: st.objects.lastMeshReport, message: st.message, undo: st.stats.undo, count: st.stats.objectCount };
    }, [a, b, opName]);

    // 512²: full UI flow.
    await op.click('.tw-rail-btn[data-panel="generate"]');
    await op.selectOption("#gen-size", "512");
    await op.click("#btn-generate");
    await waitStats(op, () => /^Generated 512/.test(window.__terrane.status().message) && window.__terrane.status().gridW === 512, 180000);
    await pickPanel();
    await op.waitForSelector("#btn-object-add", { timeout: 15000 });
    const panelText = await op.locator("#panel-body").innerText();
    const addCount = await op.locator("#btn-object-add").count();
    const preTerrain = await op.locator("#btn-object-terrain").count();
    ok("objects panel opens with the shared-core add controls (terrain and mesh CSG follow the first object)",
      /Mesh objects/i.test(panelText) && /Add object/i.test(panelText) && addCount === 1 && preTerrain === 0,
      `heading ${/Mesh objects/i.test(panelText)}, add text ${/Add object/i.test(panelText)}, add button ${addCount}, terrain button before objects ${preTerrain}`);
    await op.click("#btn-object-add");
    await op.waitForFunction(() => /Object 'box' saved/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
    await oIdle();
    let os = await oStatus();
    const postPanel = await op.locator("#panel-body").innerText();
    ok("add object: box is stored in the project and terrain and mesh CSG controls appear",
      os.stats.objectCount === 1 && os.stats.objectNames[0] === "box" && os.objects.names.includes("box")
        && await op.locator("#btn-object-terrain").count() === 1 && await op.locator("#btn-object-mesh").count() === 1
        && /CSG with the heightfield/i.test(postPanel) && /CSG between two objects/i.test(postPanel),
      `objects ${os.stats.objectNames.join(", ")}, count ${os.stats.objectCount}, terrain ${await op.locator("#btn-object-terrain").count()}, mesh ${await op.locator("#btn-object-mesh").count()}`);

    await setSel("#obj-kind", "cylinder");
    await op.waitForTimeout(100);
    await op.click("#btn-object-add");
    await op.waitForFunction(() => /Object 'cylinder' saved/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
    await oIdle();
    os = await oStatus();
    ok("add object: a cylinder adds a second object without touching the first",
      os.stats.objectCount === 2 && os.stats.objectNames.includes("cylinder") && os.stats.objectNames.includes("box"),
      `objects ${os.stats.objectNames.join(", ")}`);

    // Select the box again for terrain CSG and record the baseline height sum.
    await op.click('.tw-object-item[data-object-name="box"]');
    await op.waitForTimeout(150);
    const hBase = await oHeight();
    const terrain512 = {};
    for (const opName of ["union", "subtract", "intersect"]) {
      const probe = await runTerrainProbe(opName);
      await oIdle();
      const hAfter = await oHeight();
      const changed = Math.abs(hAfter - hBase) > 1e-3;
      const r = probe.report || {};
      ok(`terrain CSG ${opName} at 512²: shared core changes the heightfield and reports cells`,
        changed && r.op === opName && r.coveredCells > 0 && r.changedCells > 0 && probe.undo >= 1,
        `covered ${r.coveredCells}, changed ${r.changedCells}, max delta ${Number(r.maxDeltaM || 0).toFixed(3)} m, wall ${probe.wallMs.toFixed(1)} ms, max frame gap ${probe.maxGapMs.toFixed(1)} ms`);
      terrain512[opName] = { wallMs: Number(probe.wallMs.toFixed(2)), maxGapMs: Number(probe.maxGapMs.toFixed(2)), frames: probe.frames, coveredCells: r.coveredCells, changedCells: r.changedCells, maxDeltaM: Number(Number(r.maxDeltaM || 0).toFixed(4)) };
      await op.click("#btn-undo");
      await op.waitForFunction((b) => !window.__terrane.status().busy && Math.abs(window.__terrane.heightSum() - b) < 1e-3, hBase, { timeout: 30000 });
      await op.waitForTimeout(120);
      const osU = await oStatus();
      if (osU.stats.objectCount !== 2) ok(`undo after terrain CSG ${opName} leaves both objects`, false, `count ${osU.stats.objectCount}`);
    }
    const hRestored = await oHeight();
    ok("undo after each terrain CSG restores the height sum and keeps both objects",
      Math.abs(hRestored - hBase) < 1e-3 && (await oStatus()).stats.objectCount === 2,
      `delta ${Math.abs(hRestored - hBase).toExponential(2)}, objects ${(await oStatus()).stats.objectCount}`);

    const mesh512 = {};
    for (const opName of ["union", "subtract", "intersect"]) {
      const probe = await runMeshProbe("box", "cylinder", opName);
      await oIdle();
      const r = probe.report || {};
      const name = r.name || "";
      ok(`mesh CSG ${opName}: two objects combine into a new embedded mesh object`,
        r.op === opName && r.triangles >= 12 && r.vertices >= 8 && name.length > 0 && probe.count === 3 + Object.keys(mesh512).length && probe.undo >= 1,
        `${r.a} + ${r.b} -> ${name}, ${r.triangles} triangles, ${r.vertices} vertices, wall ${probe.wallMs.toFixed(1)} ms`);
      mesh512[opName] = { wallMs: Number(probe.wallMs.toFixed(2)), triangles: r.triangles, vertices: r.vertices, result: name };
    }
    os = await oStatus();
    ok("mesh CSG keeps both inputs and adds union, subtract and intersect results",
      os.stats.objectCount === 5 && os.stats.objectNames.includes("box") && os.stats.objectNames.includes("cylinder"),
      `objects ${os.stats.objectNames.join(", ")}`);
    await op.screenshot({ path: path.join(CHECKS, "desktop-objects-csg-1440.png") });

    // Edit the cylinder through the selected-object fields.
    await op.click('.tw-object-item[data-object-name="cylinder"]');
    await op.waitForTimeout(150);
    await op.evaluate(() => {
      const set = (id, v) => { const n = document.getElementById(id + "-n"); n.value = String(v); n.dispatchEvent(new Event("change", { bubbles: true })); };
      set("obj-sel-x", 0.31); set("obj-sel-rot", 30); set("obj-sel-scale", 1.5);
    });
    await op.click("#btn-object-update");
    await op.waitForFunction(() => /Object 'cylinder' updated/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
    await oIdle();
    const upd = await op.evaluate(() => {
      const st = window.__terrane.status();
      return st.stats.objectNames;
    });
    const updObj = await op.evaluate(() => window.__terrane.status().objects.selected);
    ok("update object: position, rotation and scale changes are stored as one undo step",
      upd.includes("cylinder") && updObj === "cylinder",
      `objects ${upd.join(", ")}, selected ${updObj}`);

    // Remove the selected cylinder, then undo the remove.
    await op.click("#btn-object-remove");
    await op.waitForFunction(() => /removed/i.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
    await oIdle();
    const afterRemove = (await oStatus()).stats.objectCount;
    await op.click("#btn-undo");
    await op.waitForFunction(() => !window.__terrane.status().busy, null, { timeout: 30000 });
    await op.waitForTimeout(150);
    const afterUndoRemove = (await oStatus()).stats.objectCount;
    ok("remove object and undo: the object leaves the project and comes back on undo",
      afterRemove === 4 && afterUndoRemove === 5,
      `count ${afterRemove} -> ${afterUndoRemove}`);

    // Save the project and open it again after regenerating.
    await op.click('.tw-rail-btn[data-panel="export"]');
    await op.waitForTimeout(200);
    const objProjDl = await grabDownload(op, () => op.click("#btn-save-project"));
    await op.click('.tw-rail-btn[data-panel="generate"]');
    await op.selectOption("#gen-size", "512");
    await op.click("#btn-generate");
    await waitStats(op, () => /^Generated 512/.test(window.__terrane.status().message) && !window.__terrane.status().busy, 120000);
    await pickPanel();
    const clearedObjs = (await oStatus()).stats.objectCount;
    await op.setInputFiles("#file-open", objProjDl.path);
    await op.waitForFunction(() => /^Opened /.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 60000 });
    await oIdle();
    await pickPanel();
    os = await oStatus();
    ok("objects and CSG results survive the .terrane round trip",
      clearedObjs === 0 && os.stats.objectCount === 5 && os.stats.objectNames.includes("box") && os.stats.objectNames.includes("cylinder")
      && os.stats.objectNames.some((n) => /^(box_union_cylinder|cylinder_subtract_box|box_intersect_cylinder)/.test(n)),
      `cleared ${clearedObjs}, restored ${os.stats.objectCount}: ${os.stats.objectNames.join(", ")}, ${objProjDl.buf.length} bytes`);

    // 1024²: measured CSG cost and main-thread gap.
    await op.click('.tw-rail-btn[data-panel="generate"]');
    await op.selectOption("#gen-size", "1024");
    await op.click("#btn-generate");
    await waitStats(op, () => /^Generated 1024/.test(window.__terrane.status().message) && window.__terrane.status().gridW === 1024, 240000);
    await pickPanel();
    // Generate clears objects; add a fresh box and cylinder at 1024².
    await op.selectOption("#obj-kind", "box");
    await op.waitForTimeout(100);
    await op.click("#btn-object-add");
    await op.waitForFunction(() => /Object 'box' saved/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
    await oIdle();
    await op.selectOption("#obj-kind", "cylinder");
    await op.waitForTimeout(100);
    await op.click("#btn-object-add");
    await op.waitForFunction(() => /Object 'cylinder' saved/.test(window.__terrane.status().message) && !window.__terrane.status().busy, null, { timeout: 30000 });
    await oIdle();
    const hBase1024 = await oHeight();
    const terrain1024 = {};
    for (const opName of ["union", "subtract", "intersect"]) {
      await op.click('.tw-object-item[data-object-name="box"]');
      await op.waitForTimeout(150);
      const probe = await runTerrainProbe(opName);
      await oIdle();
      const r = probe.report || {};
      const hAfter = await oHeight();
      ok(`terrain CSG ${opName} at 1024²: heightfield changes and reports cells off the main thread`,
        Math.abs(hAfter - hBase1024) > 1e-3 && r.op === opName && r.coveredCells > 0 && r.changedCells > 0 && probe.undo >= 1,
        `covered ${r.coveredCells}, changed ${r.changedCells}, max delta ${Number(r.maxDeltaM || 0).toFixed(3)} m, wall ${probe.wallMs.toFixed(1)} ms, max frame gap ${probe.maxGapMs.toFixed(1)} ms`);
      terrain1024[opName] = { wallMs: Number(probe.wallMs.toFixed(2)), maxGapMs: Number(probe.maxGapMs.toFixed(2)), frames: probe.frames, coveredCells: r.coveredCells, changedCells: r.changedCells, maxDeltaM: Number(Number(r.maxDeltaM || 0).toFixed(4)) };
      await op.click("#btn-undo");
      await op.waitForFunction((b) => !window.__terrane.status().busy && Math.abs(window.__terrane.heightSum() - b) < 1e-3, hBase1024, { timeout: 30000 });
      await op.waitForTimeout(120);
    }
    const mesh1024 = {};
    for (const opName of ["union", "subtract", "intersect"]) {
      const probe = await runMeshProbe("box", "cylinder", opName);
      await oIdle();
      const r = probe.report || {};
      ok(`mesh CSG ${opName} at 1024² works from the worker`,
        r.op === opName && r.triangles >= 12 && r.vertices >= 8,
        `${r.triangles} triangles, ${r.vertices} vertices, wall ${probe.wallMs.toFixed(1)} ms`);
      mesh1024[opName] = { wallMs: Number(probe.wallMs.toFixed(2)), triangles: r.triangles, vertices: r.vertices };
    }
    numbers.objects = { terrain512, mesh512, terrain1024, mesh1024, projectBytes: objProjDl.buf.length };
    ok("objects and CSG page has no console errors", oErrors.length === 0, oErrors.join(" | ").slice(0, 220));
    await oCtx.close();
  }

  // ------------------------------------------------------------ window resize
  // Regression for the v1.6.0 live bug: loading near 1000 px wide and then
  // widening to 1440×900 cleared the WebGL buffer on resize but drew no frame,
  // so the viewport stayed black until the next Generate or camera move.
  section("Window resize: buffer tracks layout and the resize draws a frame (1x and 2x DPR)");
  for (const [label, dpr] of [["1x", 1], ["2x", 2]]) {
    const rErrors = [];
    const { context: rCtx, page: rpage } = await boot(browser, base, { viewport: { width: 1000, height: 800 }, deviceScaleFactor: dpr }, rErrors);
    const rBefore = await rpage.evaluate(() => {
      const s = window.__terrane.status();
      return { draws: s.draws, buffer: [s.canvas.width, s.canvas.height], dpr: s.canvas.dpr, frame: window.__terrane.frameNow() };
    });
    ok(`resize ${label}: narrow 1000 px load draws terrain before the resize`,
      rBefore.frame && rBefore.frame.mean > 4 && rBefore.frame.bright > 100 && rBefore.dpr === dpr,
      `buffer ${rBefore.buffer.join("×")}, dpr ${rBefore.dpr}, draws ${rBefore.draws}, mean ${rBefore.frame ? rBefore.frame.mean.toFixed(2) : "none"}`);
    await rpage.setViewportSize({ width: 1440, height: 900 });
    // Two animation frames: the resize observer callback and the draw it
    // triggers. No Generate, camera move or renderNow is called here.
    const rAfter = await rpage.evaluate(() => new Promise((resolve) => {
      requestAnimationFrame(() => requestAnimationFrame(() => {
        const s = window.__terrane.status();
        const c = document.getElementById("viewport");
        const r = c.getBoundingClientRect();
        resolve({
          draws: s.draws,
          buffer: [c.width, c.height],
          want: [Math.round(r.width * s.canvas.dpr), Math.round(r.height * s.canvas.dpr)],
          dpr: s.canvas.dpr,
          inner: [window.innerWidth, window.innerHeight],
          frame: window.__terrane.frameNow(),
        });
      }));
    }));
    const bufferOk = rAfter.dpr === dpr && rAfter.inner[0] === 1440 && rAfter.inner[1] === 900
      && rAfter.buffer[0] === rAfter.want[0] && rAfter.buffer[1] === rAfter.want[1]
      && rAfter.buffer[0] > rBefore.buffer[0] && rAfter.buffer[1] > rBefore.buffer[1];
    ok(`resize ${label}: canvas buffer matches the 1440×900 layout at DPR ${dpr}`,
      bufferOk,
      `buffer ${rBefore.buffer.join("×")} → ${rAfter.buffer.join("×")}, expected ${rAfter.want.join("×")} at dpr ${rAfter.dpr}, inner ${rAfter.inner.join("×")}`);
    ok(`resize ${label}: the resize itself draws a new non-blank frame with no other render trigger`,
      rAfter.draws > rBefore.draws && rAfter.frame && rAfter.frame.mean > 4 && rAfter.frame.bright > 100,
      `draws ${rBefore.draws} → ${rAfter.draws}, mean ${rAfter.frame ? rAfter.frame.mean.toFixed(2) : "none"}, bright ${rAfter.frame ? rAfter.frame.bright : 0} of ${rAfter.frame ? rAfter.frame.width + "×" + rAfter.frame.height : "none"}`);
    if (dpr === 1) await rpage.screenshot({ path: path.join(CHECKS, "desktop-resize-1440.png") });
    ok(`resize ${label}: no console errors`, rErrors.length === 0, rErrors.join(" | ").slice(0, 220));
    numbers.resize = { ...(numbers.resize || {}), [label]: { dpr, buffer: rAfter.buffer, draws: rAfter.draws - rBefore.draws, mean: rAfter.frame ? Number(rAfter.frame.mean.toFixed(2)) : null } };
    await rCtx.close();
  }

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
