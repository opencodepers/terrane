// Rivers and roads in the browser: editable polyline paths drawn over the
// viewport, the core carve parameters, and the carved-river / road masks.
//
// The core (terrane-core::carve) owns validation, carving and mask generation;
// this module is the editor around the worker calls (engine.paths). Paths live
// in the project's rivers/roads lists, so .terrane save and open keep them.
import { icon } from "./icons.js";

const engineOf = (ctx) => ctx.state.engine;

const paths = {
  kind: "river", // "river" | "road"
  rivers: [],
  roads: [],
  pads: [],
  activePad: -1,
  pendingPad: "",
  padCfg: { radius: 120, falloff: 40, height: 0, autoHeight: true },
  padReport: "",
  padOverlayPads: null,
  masks: [],
  activeRiver: 0,
  activeRoad: 0,
  selectedPoint: -1,
  reports: { river: null, road: null },
  snap: false,
  snapDiv: 64,
  drag: null,
  overlay: null,
  scheduled: false,
  ctx: null,
};

const RIVER_DEFAULTS = {
  width: 60,
  depth: 12,
  bed_slope: 0.01,
  meander: 0,
  meander_frequency: 2,
  meander_seed: 1,
  bank_falloff: 25,
  flow_detail: 0.5,
  enabled: true,
};
const ROAD_DEFAULTS = {
  width: 12,
  shoulder: 6,
  mode: "both",
  max_cut_slope: 1,
  max_fill_slope: 1,
  crown: 0.08,
  smoothing: 30,
  enabled: true,
};

function activeList() {
  return paths.kind === "river" ? paths.rivers : paths.roads;
}
function activeIndex() {
  return paths.kind === "river" ? paths.activeRiver : paths.activeRoad;
}
function setActiveIndex(i) {
  if (paths.kind === "river") paths.activeRiver = i;
  else paths.activeRoad = i;
  paths.selectedPoint = -1;
}
function activePath() {
  const list = activeList();
  return list[activeIndex()] || null;
}
function uniqueName(base, list) {
  const used = new Set(list.map((p) => p.name));
  for (let i = 1; i < 1000; i++) {
    const name = `${base} ${i}`;
    if (!used.has(name)) return name;
  }
  return `${base} ${Date.now()}`;
}

// Only paths with at least two points go to the core (it validates >= 2).
function completePaths() {
  const ok = (p) => Array.isArray(p.points) && p.points.length >= 2;
  return {
    rivers: paths.rivers.filter(ok).map(cleanRiver),
    roads: paths.roads.filter(ok).map(cleanRoad),
  };
}
function cleanRiver(r) {
  return {
    name: r.name,
    points: r.points.map((p) => [Number(p[0].toFixed(5)), Number(p[1].toFixed(5))]),
    width: r.width,
    depth: r.depth,
    bed_slope: r.bed_slope,
    meander: r.meander,
    meander_frequency: r.meander_frequency,
    meander_seed: r.meander_seed,
    bank_falloff: r.bank_falloff,
    flow_detail: r.flow_detail,
    enabled: r.enabled !== false,
  };
}
function cleanRoad(r) {
  return {
    name: r.name,
    points: r.points.map((p) => [Number(p[0].toFixed(5)), Number(p[1].toFixed(5))]),
    width: r.width,
    shoulder: r.shoulder,
    mode: r.mode,
    max_cut_slope: r.max_cut_slope,
    max_fill_slope: r.max_fill_slope,
    crown: r.crown,
    smoothing: r.smoothing,
    enabled: r.enabled !== false,
  };
}

async function syncPaths(ctx) {
  const engine = engineOf(ctx);
  if (!engine || !ctx.state.ready) return null;
  try {
    const res = await engine.paths({ action: "set", ...completePaths() });
    paths.masks = res.masks || paths.masks;
    // The worker snapshots the project when paths change; keep the undo/redo
    // counts in the page state so the Undo button is enabled after an edit.
    if (res && typeof res.undo === "number") ctx.state.stats = res;
    ctx.updateReadoutNow();
    return res;
  } catch (err) {
    ctx.setMessage(String((err && err.message) || err), true);
    return null;
  }
}

// Reads the paths back from the worker (after generate, open, undo, redo).
export async function pathsAfterStats(ctx) {
  if (ctx) paths.ctx = ctx;
  const c = paths.ctx;
  if (!c || !c.state.engine) return;
  try {
    const res = await c.state.engine.paths({ action: "get" });
    paths.rivers = res.rivers || [];
    paths.roads = res.roads || [];
    paths.pads = res.pads || [];
    paths.masks = res.masks || [];
    if (paths.activeRiver >= paths.rivers.length) paths.activeRiver = Math.max(0, paths.rivers.length - 1);
    if (paths.activeRoad >= paths.roads.length) paths.activeRoad = Math.max(0, paths.roads.length - 1);
    if (paths.pendingPad) {
      const found = paths.pads.findIndex((x) => x.name === paths.pendingPad);
      if (found >= 0) paths.activePad = found;
      paths.pendingPad = "";
    }
    if (paths.activePad >= paths.pads.length) paths.activePad = paths.pads.length - 1;
    paths.selectedPoint = -1;
    pathsScheduleOverlay();
    if (c.state.panel === "paths") renderPathsPanelInto(c);
  } catch (err) {
    // A fresh worker without terrain has no paths yet.
  }
}

export function pathsStatus() {
  return {
    kind: paths.kind,
    activeRiver: paths.activeRiver,
    activeRoad: paths.activeRoad,
    selectedPoint: paths.selectedPoint,
    rivers: paths.rivers.map((r) => ({ ...r, points: r.points.map((p) => [...p]) })),
    roads: paths.roads.map((r) => ({ ...r, points: r.points.map((p) => [...p]) })),
    pads: paths.pads.map((r) => ({ ...r, center: [...r.center] })),
    activePad: paths.activePad,
    padReport: paths.padReport,
    masks: paths.masks.slice(),
    reports: paths.reports,
    snap: paths.snap,
    snapDiv: paths.snapDiv,
    draft: paths.rivers.concat(paths.roads).some((p) => !p.points || p.points.length < 2),
  };
}

// ---------------------------------------------------------------------------
// Overlay canvas: polylines and point handles over the WebGL viewport.
// ---------------------------------------------------------------------------
function ensureOverlay() {
  if (paths.overlay) return paths.overlay;
  const host = document.getElementById("canvas-wrap");
  if (!host) return null;
  const c = document.createElement("canvas");
  c.id = "path-overlay";
  c.className = "tw-path-overlay";
  c.setAttribute("aria-hidden", "true");
  host.appendChild(c);
  paths.overlay = c;
  return c;
}

function tokenColour(name, fallback) {
  try {
    const v = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
    return v || fallback;
  } catch (err) {
    return fallback;
  }
}

function screenOf(ctx, u, v) {
  const cv = ctx.canvas;
  const w = cv.clientWidth;
  const h = cv.clientHeight;
  if (ctx.state.view === "map") {
    if (w >= h) {
      const side = h;
      const x0 = (w - side) / 2;
      return { x: x0 + u * side, y: v * side };
    }
    const side = w;
    const y0 = (h - side) / 2;
    return { x: u * side, y: y0 + v * side };
  }
  return ctx.projectTerrain(u, v);
}

export function pathsScheduleOverlay() {
  if (paths.scheduled) return;
  paths.scheduled = true;
  requestAnimationFrame(() => {
    paths.scheduled = false;
    pathsDrawOverlay();
  });
}

export function pathsDrawOverlay() {
  const c = paths.overlay;
  if (!c) return;
  const ctx = paths.ctx;
  if (!ctx) return;
  const cv = ctx.canvas;
  const w = cv.clientWidth;
  const h = cv.clientHeight;
  const dpr = window.devicePixelRatio || 1;
  if (c.width !== Math.round(w * dpr) || c.height !== Math.round(h * dpr)) {
    c.width = Math.round(w * dpr);
    c.height = Math.round(h * dpr);
  }
  const g = c.getContext("2d");
  if (!g) return;
  g.setTransform(dpr, 0, 0, dpr, 0, 0);
  g.clearRect(0, 0, w, h);
  if (ctx.state.panel !== "paths" || !ctx.state.ready) return;
  const accent = tokenColour("--s2-accent-background-color-default", "currentColor");
  const notice = tokenColour("--s2-notice-background-color-default", "currentColor");
  const neutral = tokenColour("--s2-neutral-content-color-default", "currentColor");
  const base = tokenColour("--s2-background-base-color", "Canvas");
  const drawKind = (list, kind, colour) => {
    const active = activeIndex();
    list.forEach((p, idx) => {
      if (!p.points || p.points.length === 0) return;
      const isActive = paths.kind === kind && idx === active;
      g.lineJoin = "round";
      g.lineCap = "round";
      g.strokeStyle = colour;
      g.globalAlpha = isActive ? 1 : 0.55;
      g.lineWidth = isActive ? 3 : 2;
      g.beginPath();
      p.points.forEach((pt, i) => {
        const s = screenOf(ctx, pt[0], pt[1]);
        if (i === 0) g.moveTo(s.x, s.y);
        else g.lineTo(s.x, s.y);
      });
      g.stroke();
      g.globalAlpha = 1;
      p.points.forEach((pt, i) => {
        const s = screenOf(ctx, pt[0], pt[1]);
        const selected = isActive && i === paths.selectedPoint;
        g.beginPath();
        g.arc(s.x, s.y, selected ? 7 : 5, 0, Math.PI * 2);
        g.fillStyle = selected ? base : colour;
        g.fill();
        g.lineWidth = 2;
        g.strokeStyle = selected ? colour : base;
        g.stroke();
      });
    });
  };
  if (paths.kind === "pads") {
    const list = paths.padOverlayPads || paths.pads;
    const world = Math.max(1, Number(ctx.state.stats && ctx.state.stats.worldSizeM) || 1024);
    const radiusPx = (center, radiusM) => {
      const a = screenOf(ctx, center[0], center[1]);
      const du = Math.min(1, center[0] + radiusM / world) - center[0];
      const dv = Math.min(1, center[1] + radiusM / world) - center[1];
      const b = screenOf(ctx, center[0] + (du || radiusM / world), center[1] + (dv || 0));
      return Math.hypot(b.x - a.x, b.y - a.y);
    };
    list.forEach((p, idx) => {
      const isActive = idx === paths.activePad;
      const c = screenOf(ctx, p.center[0], p.center[1]);
      const rPx = radiusPx(p.center, p.radius_m);
      const fPx = radiusPx(p.center, p.radius_m + (p.falloff_m || 0));
      g.save();
      g.lineCap = "butt";
      g.globalAlpha = isActive ? 0.85 : 0.5;
      g.strokeStyle = neutral;
      g.lineWidth = 1.5;
      g.setLineDash([5, 4]);
      g.beginPath();
      g.arc(c.x, c.y, Math.max(2, fPx), 0, Math.PI * 2);
      g.stroke();
      g.setLineDash([]);
      g.strokeStyle = isActive ? accent : notice;
      g.lineWidth = isActive ? 3 : 2;
      g.beginPath();
      g.arc(c.x, c.y, Math.max(2, rPx), 0, Math.PI * 2);
      g.stroke();
      g.globalAlpha = 1;
      g.beginPath();
      g.arc(c.x, c.y, isActive ? 7 : 5, 0, Math.PI * 2);
      g.fillStyle = isActive ? base : accent;
      g.fill();
      g.lineWidth = 2;
      g.strokeStyle = accent;
      g.stroke();
      g.restore();
    });
    g.globalAlpha = 1;
    return;
  }
  drawKind(paths.rivers, "river", accent);
  drawKind(paths.roads, "road", notice);
  g.globalAlpha = 1;
  if (neutral) g.strokeStyle = neutral;
}

// ---------------------------------------------------------------------------
// Pointer editing: click on the viewport adds a point to the active path,
// press near a point starts a drag (a click without movement selects it).
// Capture phase + stopPropagation keeps the camera/brush handlers out of it.
// ---------------------------------------------------------------------------
function nearestPoint(ctx, clientX, clientY, radius = 12) {
  const p = activePath();
  if (!p || !p.points) return -1;
  const rect = ctx.canvas.getBoundingClientRect();
  const x = clientX - rect.left;
  const y = clientY - rect.top;
  let best = -1;
  let bestD = radius * radius;
  p.points.forEach((pt, i) => {
    const s = screenOf(ctx, pt[0], pt[1]);
    const dx = s.x - x;
    const dy = s.y - y;
    const d = dx * dx + dy * dy;
    if (d <= bestD) {
      bestD = d;
      best = i;
    }
  });
  return best;
}

// Snap a normalized u,v to the 1/64 grid when the snap switch is on.
function snapPoint(u, v) {
  const clamp = (t) => Math.min(1, Math.max(0, t));
  if (!paths.snap) return [clamp(u), clamp(v)];
  const d = paths.snapDiv;
  return [clamp(Math.round(u * d) / d), clamp(Math.round(v * d) / d)];
}

function pointFromEvent(ctx, ev) {
  const p = ctx.pointerToTerrain(ev);
  if (!p) return null;
  return snapPoint(p.x, p.y);
}

function nearestPad(ctx, clientX, clientY, radius = 14) {
  const rect = ctx.canvas.getBoundingClientRect();
  const x = clientX - rect.left;
  const y = clientY - rect.top;
  let best = -1;
  let bestD = radius * radius;
  paths.pads.forEach((p, i) => {
    const s = screenOf(ctx, p.center[0], p.center[1]);
    const dx = s.x - x;
    const dy = s.y - y;
    const d = dx * dx + dy * dy;
    if (d <= bestD) { bestD = d; best = i; }
  });
  return best;
}

function padAtPoint(ctx, u, v) {
  const world = Math.max(1, Number(ctx.state.stats && ctx.state.stats.worldSizeM) || 1024);
  for (let i = paths.pads.length - 1; i >= 0; i--) {
    const p = paths.pads[i];
    const dx = (u - p.center[0]) * world;
    const dy = (v - p.center[1]) * world;
    if (Math.hypot(dx, dy) <= p.radius_m) return i;
  }
  return -1;
}

function fillPadCfg(pad) {
  if (!pad) return;
  paths.padCfg.radius = pad.radius_m;
  paths.padCfg.falloff = pad.falloff_m;
  paths.padCfg.autoHeight = pad.height_m == null;
  paths.padCfg.height = pad.height_m == null ? 0 : pad.height_m;
}

function padPayload() {
  const c = paths.padCfg;
  const out = { radius_m: Number(c.radius), falloff_m: Number(c.falloff) };
  out.height_m = c.autoHeight ? null : Number(c.height);
  return out;
}

async function padAction(ctx, payload, label, selectName) {
  const engine = engineOf(ctx);
  if (!engine || !ctx.state.ready) return null;
  ctx.setBusy(label);
  await new Promise((r) => setTimeout(r, 20));
  try {
    const res = await engine.paths(payload);
    paths.pads = res.pads || paths.pads;
    if (res.report) {
      paths.padReport = `${res.report.name}: ${res.report.changedCells} cells flattened (${res.report.radiusM} m radius, ${res.report.falloffM} m falloff)`;
    }
    paths.pendingPad = selectName || (res.report && res.report.name) || "";
    ctx.setMessage(res.message || "Pads updated");
    await ctx.applyStats(res);
    return res;
  } catch (err) {
    ctx.setMessage(String((err && err.message) || err), true);
    return null;
  } finally {
    ctx.setBusy(null);
    pathsScheduleOverlay();
    renderPathsPanelInto(ctx);
  }
}

function onPointerDown(ev) {
  const ctx = paths.ctx;
  if (!ctx || ctx.state.panel !== "paths" || !ctx.state.ready) return;
  if (ev.button !== 0 || ev.shiftKey || ev.ctrlKey || ev.metaKey || ev.altKey) return;
  if (ctx.state.busy) return;
  if (paths.kind === "pads") {
    const nearPad = nearestPad(ctx, ev.clientX, ev.clientY);
    ev.stopImmediatePropagation();
    ev.preventDefault();
    if (nearPad >= 0) {
      paths.activePad = nearPad;
      fillPadCfg(paths.pads[nearPad]);
      ctx.canvas.setPointerCapture(ev.pointerId);
      paths.drag = { kind: "pad", index: nearPad, moved: false, startX: ev.clientX, startY: ev.clientY };
      pathsScheduleOverlay();
      renderPathsPanelInto(ctx);
      return;
    }
    const ptPad = pointFromEvent(ctx, ev);
    if (!ptPad) return;
    const inside = padAtPoint(ctx, ptPad[0], ptPad[1]);
    if (inside >= 0) {
      paths.activePad = inside;
      fillPadCfg(paths.pads[inside]);
      pathsScheduleOverlay();
      renderPathsPanelInto(ctx);
      return;
    }
    const cfgNow = { ...paths.padCfg };
    padAction(ctx, { action: "addPad", center: ptPad, ...padPayload() }, "Adding pad…");
    paths.padCfg = cfgNow;
    return;
  }
  const near = nearestPoint(ctx, ev.clientX, ev.clientY);
  ev.stopImmediatePropagation();
  ev.preventDefault();
  ctx.canvas.setPointerCapture(ev.pointerId);
  if (near >= 0) {
    paths.selectedPoint = near;
    paths.drag = { index: near, moved: false, startX: ev.clientX, startY: ev.clientY };
  } else {
    const pt = pointFromEvent(ctx, ev);
    if (!pt) return;
    let p = activePath();
    if (!p) {
      p = paths.kind === "river"
        ? { name: uniqueName("River", paths.rivers), points: [], ...RIVER_DEFAULTS }
        : { name: uniqueName("Road", paths.roads), points: [], ...ROAD_DEFAULTS };
      activeList().push(p);
      setActiveIndex(activeList().length - 1);
      p = activePath();
    }
    p.points.push(pt);
    paths.selectedPoint = p.points.length - 1;
    paths.drag = null;
    syncPaths(ctx).then(() => {
      pathsScheduleOverlay();
      renderPathsPanelInto(ctx);
    });
  }
  pathsScheduleOverlay();
  renderPathsPanelInto(ctx);
}

function onPointerMove(ev) {
  const ctx = paths.ctx;
  if (!ctx || !paths.drag) return;
  const dx = ev.clientX - paths.drag.startX;
  const dy = ev.clientY - paths.drag.startY;
  if (!paths.drag.moved && dx * dx + dy * dy < 9) return;
  paths.drag.moved = true;
  ev.stopImmediatePropagation();
  ev.preventDefault();
  if (paths.drag.kind === "pad") {
    const pad = paths.pads[paths.drag.index];
    if (!pad) return;
    const pt = pointFromEvent(ctx, ev);
    if (!pt) return;
    pad.center = pt;
    paths.activePad = paths.drag.index;
    paths.padOverlayPads = paths.pads;
    pathsScheduleOverlay();
    return;
  }
  const p = activePath();
  if (!p) return;
  const pt = pointFromEvent(ctx, ev);
  if (!pt) return;
  p.points[paths.drag.index] = pt;
  paths.selectedPoint = paths.drag.index;
  pathsScheduleOverlay();
}

function onPointerUp(ev) {
  const ctx = paths.ctx;
  if (!ctx || !paths.drag) return;
  const moved = paths.drag.moved;
  const dragKind = paths.drag.kind;
  const dragIndex = paths.drag.index;
  paths.drag = null;
  try { ctx.canvas.releasePointerCapture(ev.pointerId); } catch (e) {}
  if (dragKind === "pad") {
    paths.padOverlayPads = null;
    if (moved) {
      const pad = paths.pads[dragIndex];
      if (pad) {
        const snapPad = { ...pad, center: [...pad.center] };
        padAction(ctx, { action: "updatePad", name: pad.name, center: snapPad.center, flatten: true }, "Updating pad…", pad.name);
      }
    }
    pathsScheduleOverlay();
    renderPathsPanelInto(ctx);
    return;
  }
  if (moved) {
    syncPaths(ctx).then(() => {
      pathsScheduleOverlay();
      renderPathsPanelInto(ctx);
    });
  }
  pathsScheduleOverlay();
  renderPathsPanelInto(ctx);
}

export function initPaths(ctx) {
  paths.ctx = ctx;
  ensureOverlay();
  const cv = ctx.canvas;
  cv.addEventListener("pointerdown", onPointerDown, true);
  cv.addEventListener("pointermove", onPointerMove, true);
  cv.addEventListener("pointerup", onPointerUp, true);
  cv.addEventListener("pointercancel", onPointerUp, true);
}

// ---------------------------------------------------------------------------
// Panel (rendered into #panel-body by app.js renderPanel for panel "paths").
// ---------------------------------------------------------------------------
function rowRange(id, label, value, min, max, step, hint = "", digits = 0) {
  return `<div class="s2-Field tw-row">
    <div class="s2-Field-head"><label class="s2-Field-label" for="${id}">${label}</label><span class="s2-Field-hint">${hint}</span></div>
    <div class="s2-Field-controls">
      <input class="s2-Slider tw-range" type="range" id="${id}" min="${min}" max="${max}" step="${step}" value="${value}" aria-label="${label}">
      <input class="s2-NumberField tw-num" type="number" id="${id}-n" aria-label="${label} value" min="${min}" max="${max}" step="${step}" value="${value}">
    </div>
  </div>`;
}

function rowSelect(id, label, value, options, hint = "") {
  return `<div class="s2-Field tw-row">
    <div class="s2-Field-head"><label class="s2-Field-label" for="${id}">${label}</label><span class="s2-Field-hint">${hint}</span></div>
    <div class="s2-Field-controls s2-Field-controls--single"><div class="s2-Picker"><select class="s2-Picker-input" id="${id}">${options
      .map(([v, l]) => `<option value="${v}"${v === value ? " selected" : ""}>${l}</option>`)
      .join("")}</select></div></div>
  </div>`;
}

function esc(text) {
  return String(text == null ? "" : text).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
}

function bindRange(id, obj, key, ctx, digits = 2) {
  const range = document.getElementById(id);
  const num = document.getElementById(id + "-n");
  if (!range || !num) return;
  const setFill = () => {
    const min = Number(range.min || 0);
    const max = Number(range.max || 100);
    const v = Number(range.value);
    const pct = max > min ? Math.min(100, Math.max(0, ((v - min) / (max - min)) * 100)) : 0;
    range.style.setProperty("--s2-slider-fill", pct.toFixed(2) + "%");
  };
  const set = (v) => {
    const n = Number(v);
    if (!Number.isFinite(n)) return;
    obj[key] = n;
    range.value = String(n);
    num.value = String(n);
    setFill();
    syncPaths(ctx);
  };
  setFill();
  range.addEventListener("input", () => set(range.value));
  num.addEventListener("change", () => set(num.value));
}

function pathListButtons(ctx, list, kind) {
  if (!list.length) return `<p class="s2-Section-note">No ${kind} paths yet. Click the viewport to add the first point.</p>`;
  const active = activeIndex();
  return `<div class="tw-btn-row" role="group" aria-label="${kind} paths">${list
    .map((p, i) => `<button class="s2-Button s2-Button--${paths.kind === kind && i === active ? "primary" : "secondary"} s2-Button--S tw-path-item" type="button" data-path-kind="${kind}" data-path-index="${i}">${esc(p.name)} · ${p.points.length} pt${p.points.length === 1 ? "" : "s"}</button>`)
    .join("")}</div>`;
}

export function renderPathsPanel(body, ctx) {
  paths.ctx = ctx;
  ensureOverlay();
  const list = activeList();
  const p = activePath();
  const isRiver = paths.kind === "river";
  const reports = paths.reports[paths.kind];
  const maskName = isRiver ? "river-carved" : "road-carved";
  const hasMask = paths.masks.includes(maskName);
  if (paths.kind === "pads") {
    renderPadsPanelInto(body, ctx);
    return;
  }
  let params = "";
  if (p && isRiver) {
    params = `
      ${rowRange("path-river-width", "Width", p.width, 2, 400, 1, "metres at the bank top", 0)}
      ${rowRange("path-river-depth", "Depth", p.depth, 0.5, 120, 0.5, "metres below the bed start", 1)}
      ${rowRange("path-river-bedslope", "Bed slope", p.bed_slope, 0, 0.2, 0.001, "m per m downstream", 3)}
      ${rowRange("path-river-meander", "Meander noise", p.meander, 0, 200, 1, "lateral amplitude, m", 0)}
      ${rowRange("path-river-meanderfreq", "Meander frequency", p.meander_frequency, 0.2, 10, 0.1, "cycles per 1000 m", 1)}
      ${rowRange("path-river-bank", "Bank falloff", p.bank_falloff, 0, 200, 1, "blend width outside the channel, m", 0)}`;
  } else if (p) {
    params = `
      ${rowRange("path-road-width", "Width", p.width, 1, 200, 0.5, "road surface, metres", 1)}
      ${rowRange("path-road-shoulder", "Shoulder", p.shoulder, 0, 100, 0.5, "blend width, metres", 1)}
      ${rowSelect("path-road-mode", "Cut/fill mode", p.mode, [["both", "Cut and fill"], ["cut", "Cut only"], ["fill", "Fill only"]], "roads")}
      ${rowRange("path-road-maxcut", "Max cut slope", p.max_cut_slope, 0.05, 10, 0.05, "m rise per m run", 2)}
      ${rowRange("path-road-maxfill", "Max fill slope", p.max_fill_slope, 0.05, 10, 0.05, "m rise per m run", 2)}
      ${rowRange("path-road-crown", "Crown", p.crown, 0, 5, 0.01, "centre height, metres", 2)}`;
  }
  body.innerHTML = `
    <div class="tw-section">
      <div class="s2-Section-header">${icon("code", 16)} Rivers and roads</div>
      <p class="s2-Section-note">Click the Terrain or Map view to add a point to the active path. Drag a point to move it. Click a point, then <strong>Delete point</strong>, to remove it. Right-drag orbits the Terrain view. Point edits and carving are undoable. A path with fewer than 2 points stays a draft in this session and is not written to <code>.terrane</code> until it has 2 points. Complete paths and parameters are saved in the <code>.terrane</code> project.</p>
      ${rowSelect("path-kind", "Edit paths", paths.kind, [["river", "Rivers"], ["road", "Roads"], ["pads", "Pads"]], "click to add · drag to move")}
      <div class="s2-Field-row tw-row-toggle"><label for="path-snap">Snap points to the 1/${paths.snapDiv} grid</label><input class="s2-Switch" type="checkbox" id="path-snap"${paths.snap ? " checked" : ""}></div>
      <p class="s2-Section-note tw-path-points" id="path-points">${p ? `${esc(p.name)}: ${p.points.length} point${p.points.length === 1 ? "" : "s"}${p.points.length < 2 ? " · draft (needs 2 points to carve)" : ""}${paths.selectedPoint >= 0 ? ` · point ${paths.selectedPoint + 1} selected` : ""}${paths.snap ? ` · snap 1/${paths.snapDiv}` : ""}` : "No active path: click the viewport to start one."}</p>
      <div class="tw-btn-row">
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-path-new" type="button">${icon("plus", 16)} New ${isRiver ? "river" : "road"}</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-path-delete-point" type="button"${paths.selectedPoint >= 0 ? "" : " disabled"}>${icon("trash", 16)} Delete point</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-path-delete" type="button"${p ? "" : " disabled"}>${icon("trash", 16)} Delete ${isRiver ? "river" : "road"}</button>
      </div>
    </div>
    <div class="tw-section">
      <div class="s2-Section-header">${icon("graph", 16)} ${isRiver ? "River" : "Road"} paths</div>
      ${pathListButtons(ctx, isRiver ? paths.rivers : paths.roads, isRiver ? "river" : "road")}
    </div>
    <div class="tw-section">
      <div class="s2-Section-header">${icon("gear", 16)} ${isRiver ? "River shape" : "Road shape"}</div>
      ${p ? params : `<p class="s2-Section-note">Add or pick a ${isRiver ? "river" : "road"} path to edit its shape.</p>`}
      <div class="tw-btn-row">
        <button class="s2-Button s2-Button--primary s2-Button--S" id="btn-carve-${isRiver ? "rivers" : "roads"}" type="button"${p && p.points.length >= 2 ? "" : " disabled"}>${icon("play", 16)} Carve ${isRiver ? "rivers" : "roads"}</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-${isRiver ? "river" : "road"}-mask" type="button"${hasMask ? "" : " disabled"}>${icon("image", 16)} View ${isRiver ? "river" : "road"} mask</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-path-clear-masks" type="button"${paths.masks.some((m) => m === "river-carved" || m === "road-carved") ? "" : " disabled"}>Clear path masks</button>
      </div>
      <div class="s2-InlineAlert tw-info-box" id="path-report"${reports ? "" : " hidden"}>${reports ? esc(reports) : ""}</div>
    </div>`;

  const $ = (id) => document.getElementById(id);
  $("path-kind").addEventListener("change", (ev) => {
    paths.kind = ev.target.value === "road" ? "road" : ev.target.value === "pads" ? "pads" : "river";
    paths.selectedPoint = -1;
    if (paths.kind === "pads" && paths.activePad >= 0 && paths.pads[paths.activePad]) fillPadCfg(paths.pads[paths.activePad]);
    pathsScheduleOverlay();
    renderPathsPanelInto(ctx);
  });
  $("path-snap").addEventListener("change", (ev) => {
    paths.snap = Boolean(ev.target.checked);
    pathsScheduleOverlay();
    renderPathsPanelInto(ctx);
  });
  $("btn-path-new").addEventListener("click", () => {
    const list2 = activeList();
    if (isRiver) paths.rivers.push({ name: uniqueName("River", paths.rivers), points: [], ...RIVER_DEFAULTS });
    else paths.roads.push({ name: uniqueName("Road", paths.roads), points: [], ...ROAD_DEFAULTS });
    setActiveIndex(list2.length - 1);
    pathsScheduleOverlay();
    renderPathsPanelInto(ctx);
  });
  $("btn-path-delete-point").addEventListener("click", async () => {
    const ap = activePath();
    if (!ap || paths.selectedPoint < 0) return;
    ap.points.splice(paths.selectedPoint, 1);
    paths.selectedPoint = -1;
    await syncPaths(ctx);
    pathsScheduleOverlay();
    renderPathsPanelInto(ctx);
  });
  $("btn-path-delete").addEventListener("click", async () => {
    const list2 = activeList();
    if (!list2[activeIndex()]) return;
    list2.splice(activeIndex(), 1);
    setActiveIndex(Math.max(0, Math.min(activeIndex(), list2.length - 1)));
    await syncPaths(ctx);
    pathsScheduleOverlay();
    renderPathsPanelInto(ctx);
  });
  for (const b of body.querySelectorAll(".tw-path-item")) {
    b.addEventListener("click", () => {
      paths.kind = b.dataset.pathKind === "road" ? "road" : "river";
      setActiveIndex(Number(b.dataset.pathIndex) || 0);
      pathsScheduleOverlay();
      renderPathsPanelInto(ctx);
    });
  }
  if (p && isRiver) {
    bindRange("path-river-width", p, "width", ctx, 0);
    bindRange("path-river-depth", p, "depth", ctx, 1);
    bindRange("path-river-bedslope", p, "bed_slope", ctx, 3);
    bindRange("path-river-meander", p, "meander", ctx, 0);
    bindRange("path-river-meanderfreq", p, "meander_frequency", ctx, 1);
    bindRange("path-river-bank", p, "bank_falloff", ctx, 0);
  } else if (p) {
    bindRange("path-road-width", p, "width", ctx, 1);
    bindRange("path-road-shoulder", p, "shoulder", ctx, 1);
    $("path-road-mode").addEventListener("change", (ev) => { p.mode = ev.target.value; syncPaths(ctx); });
    bindRange("path-road-maxcut", p, "max_cut_slope", ctx, 2);
    bindRange("path-road-maxfill", p, "max_fill_slope", ctx, 2);
    bindRange("path-road-crown", p, "crown", ctx, 2);
  }
  $("btn-carve-rivers")?.addEventListener("click", () => carvePath(ctx, "river"));
  $("btn-carve-roads")?.addEventListener("click", () => carvePath(ctx, "road"));
  $("btn-river-mask")?.addEventListener("click", () => viewPathMask(ctx, "river-carved"));
  $("btn-road-mask")?.addEventListener("click", () => viewPathMask(ctx, "road-carved"));
  $("btn-path-clear-masks")?.addEventListener("click", async () => {
    await syncPaths(ctx);
    try {
      const res = await engineOf(ctx).paths({ action: "clearMasks" });
      paths.masks = res.masks || [];
      ctx.setMessage("Cleared carved-path masks");
      pathsScheduleOverlay();
      renderPathsPanelInto(ctx);
    } catch (err) {
      ctx.setMessage(String((err && err.message) || err), true);
    }
  });
}

export function renderPathsPanelInto(ctx) {
  if (!ctx || ctx.state.panel !== "paths") return;
  const body = document.getElementById("panel-body");
  if (!body) return;
  renderPathsPanel(body, ctx);
}

function bindPadRange(id, key) {
  const range = document.getElementById(id);
  const num = document.getElementById(id + "-n");
  if (!range || !num) return;
  const setFill = () => {
    const min = Number(range.min || 0);
    const max = Number(range.max || 100);
    const v = Number(range.value);
    const pct = max > min ? Math.min(100, Math.max(0, ((v - min) / (max - min)) * 100)) : 0;
    range.style.setProperty("--s2-slider-fill", pct.toFixed(2) + "%");
  };
  const set = (v) => {
    const n = Number(v);
    if (!Number.isFinite(n)) return;
    paths.padCfg[key] = n;
    range.value = String(n);
    num.value = String(n);
    setFill();
  };
  setFill();
  range.addEventListener("input", () => set(range.value));
  num.addEventListener("change", () => set(num.value));
}

function renderPadsPanelInto(body, ctx) {
  const pads = paths.pads;
  const active = paths.activePad >= 0 && paths.activePad < pads.length ? paths.activePad : -1;
  const sel = active >= 0 ? pads[active] : null;
  const c = paths.padCfg;
  body.innerHTML = `
    <div class="tw-section">
      <div class="s2-Section-header">${icon("code", 16)} Rivers, roads and pads</div>
      <p class="s2-Section-note">Pads use the shared core (<code>PadSpec</code>, <code>validate_pads</code>, <code>flatten_pads</code>) and are stored in <code>project.pads</code>, so they are saved in <code>.terrane</code> and <code>.tses</code>. Click an empty place on the Terrain or Map view to add a pad there; it is flattened into the terrain at once. Drag a pad centre to move it (it is flattened again at the new place). Click a pad ring or its list button to edit radius, falloff and target height. Each add, move, edit or remove is one undo step. Pads join the project protect mask used by erosion Protect, together with rivers, roads and the painted <code>protect</code> layer.</p>
      ${rowSelect("path-kind", "Edit paths", "pads", [["river", "Rivers"], ["road", "Roads"], ["pads", "Pads"]], "click to add · drag to move")}
      <div class="s2-Field-row tw-row-toggle"><label for="path-snap">Snap points to the 1/${paths.snapDiv} grid</label><input class="s2-Switch" type="checkbox" id="path-snap"${paths.snap ? " checked" : ""}></div>
      <p class="s2-Section-note tw-path-points" id="path-points">${sel ? `${esc(sel.name)}: radius ${sel.radius_m} m · falloff ${sel.falloff_m} m · ${sel.height_m == null ? "centre height" : Number(sel.height_m).toFixed(1) + " m target"}` : "No pad selected: click the viewport to add one."}</p>
      <div class="tw-btn-row">
        <button class="s2-Button s2-Button--primary s2-Button--S" id="btn-pad-add" type="button">${icon("plus", 16)} Add pad</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-pad-update" type="button"${sel ? "" : " disabled"}>${icon("check", 16)} Update pad</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-pad-remove" type="button"${sel ? "" : " disabled"}>${icon("trash", 16)} Remove pad</button>
      </div>
    </div>
    <div class="tw-section">
      <div class="s2-Section-header">${icon("graph", 16)} Pads (${pads.length})</div>
      ${pads.length
        ? `<div class="tw-btn-row" role="group" aria-label="Pads">${pads.map((p, i) => `<button class="s2-Button s2-Button--${i === active ? "primary" : "secondary"} s2-Button--S tw-pad-item" type="button" data-pad-index="${i}">${esc(p.name)} · ${p.radius_m} m</button>`).join("")}</div>`
        : `<p class="s2-Section-note">No pads yet. Click the viewport or Add pad to place one.</p>`}
    </div>
    <div class="tw-section">
      <div class="s2-Section-header">${icon("gear", 16)} Pad shape</div>
      ${rowRange("pad-radius", "Radius (m)", c.radius, 10, 1000, 5, "flat area radius", 0)}
      ${rowRange("pad-falloff", "Falloff (m)", c.falloff, 0, 500, 5, "blend outside the flat", 0)}
      <div class="s2-Field-row tw-row-toggle"><label for="pad-auto-height">Flatten to the centre height</label><input class="s2-Switch" type="checkbox" id="pad-auto-height"${c.autoHeight ? " checked" : ""}></div>
      ${c.autoHeight ? "" : rowRange("pad-height", "Target height (m)", c.height, -500, 2000, 1, "absolute target", 1)}
      <div class="s2-InlineAlert tw-info-box" id="path-report"${paths.padReport ? "" : " hidden"}>${esc(paths.padReport)}</div>
    </div>`;

  const $ = (id) => document.getElementById(id);
  $("path-kind").addEventListener("change", (ev) => {
    paths.kind = ev.target.value === "pads" ? "pads" : ev.target.value === "road" ? "road" : "river";
    paths.selectedPoint = -1;
    pathsScheduleOverlay();
    renderPathsPanelInto(ctx);
  });
  $("path-snap").addEventListener("change", (ev) => {
    paths.snap = Boolean(ev.target.checked);
    pathsScheduleOverlay();
    renderPathsPanelInto(ctx);
  });
  bindPadRange("pad-radius", "radius");
  bindPadRange("pad-falloff", "falloff");
  bindPadRange("pad-height", "height");
  $("pad-auto-height").addEventListener("change", (ev) => {
    paths.padCfg.autoHeight = Boolean(ev.target.checked);
    renderPathsPanelInto(ctx);
  });
  $("btn-pad-add").addEventListener("click", () => {
    padAction(ctx, { action: "addPad", center: [0.5, 0.5], ...padPayload() }, "Adding pad…");
  });
  $("btn-pad-update").addEventListener("click", () => {
    if (!sel) return;
    padAction(ctx, { action: "updatePad", name: sel.name, center: sel.center, ...padPayload(), flatten: true }, "Updating pad…", sel.name);
  });
  $("btn-pad-remove").addEventListener("click", () => {
    if (!sel) return;
    padAction(ctx, { action: "removePad", name: sel.name }, "Removing pad…");
  });
  for (const b of body.querySelectorAll(".tw-pad-item")) {
    b.addEventListener("click", () => {
      paths.activePad = Number(b.dataset.padIndex) || 0;
      fillPadCfg(paths.pads[paths.activePad]);
      pathsScheduleOverlay();
      renderPathsPanelInto(ctx);
    });
  }
}

async function carvePath(ctx, kind) {
  const engine = engineOf(ctx);
  if (!engine || !ctx.state.ready) return;
  // Make sure the worker has the latest points and parameters first.
  await syncPaths(ctx);
  ctx.setBusy(kind === "river" ? "Carving rivers…" : "Carving roads…");
  await new Promise((r) => setTimeout(r, 20));
  try {
    const res = await engine.paths({ action: kind === "river" ? "carveRivers" : "carveRoads" });
    paths.rivers = res.rivers || paths.rivers;
    paths.roads = res.roads || paths.roads;
    paths.masks = res.masks || [];
    const reports = res.reports || [];
    if (kind === "river") {
      paths.reports.river = reports.map((r) => `${r.name}: ${r.carved_cells} cells carved, max cut ${Number(r.max_cut_m).toFixed(3)} m, mean cut ${Number(r.mean_cut_m).toFixed(3)} m`).join(" · ");
    } else {
      paths.reports.road = reports.map((r) => `${r.name}: ${r.changed_cells} cells changed (cut ${r.cut_cells}, fill ${r.fill_cells}), max cut ${Number(r.max_cut_m).toFixed(3)} m, max fill ${Number(r.max_fill_m).toFixed(3)} m`).join(" · ");
    }
    ctx.setMessage(res.message || "Paths carved");
    await ctx.applyStats(res);
  } catch (err) {
    ctx.setMessage(String((err && err.message) || err), true);
  } finally {
    ctx.setBusy(null);
    pathsScheduleOverlay();
    renderPathsPanelInto(ctx);
  }
}

async function viewPathMask(ctx, name) {
  if (!ctx.state.engine || !ctx.state.ready) return;
  try {
    ctx.state.mapMask = name;
    ctx.switchView("map");
    pathsScheduleOverlay();
  } catch (err) {
    ctx.setMessage(String((err && err.message) || err), true);
  }
}
