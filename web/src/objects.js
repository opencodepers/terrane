// Mesh objects and CSG in the browser: boxes, cylinders and cones stored in
// the project, terrain CSG (union, subtract, intersect) and mesh-to-mesh CSG.
// The core owns the geometry: terrane-core csg_terrain_heightfield and
// csg_mesh_objects run inside the Web Worker through engine.objects.
import { icon } from "./icons.js";

const objects = {
  ctx: null,
  list: [],
  selected: "",
  report: "",
  meshReport: "",
  lastReport: null,
  lastMeshReport: null,
  cfg: {
    kind: "box",
    name: "",
    x: 0.5,
    y: 0.5,
    width: 60,
    depth: 60,
    height: 40,
    radius: 20,
    segments: 16,
    rotation_deg: 0,
    scale: 1,
    offset_m: 0,
    op: "subtract",
    meshOp: "union",
    a: "",
    b: "",
    resultName: "",
  },
};

function esc(text) {
  return String(text == null ? "" : text).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
}

function rowRange(id, label, value, min, max, step, hint = "") {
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
      .map(([v, l]) => `<option value="${esc(v)}"${v === value ? " selected" : ""}>${esc(l)}</option>`)
      .join("")}</select></div></div>
  </div>`;
}
function rowText(id, label, value, hint = "", extra = "") {
  return `<div class="s2-Field tw-row">
    <div class="s2-Field-head"><label class="s2-Field-label" for="${id}">${label}</label><span class="s2-Field-hint">${hint}</span></div>
    <div class="s2-Field-controls s2-Field-controls--single"><input class="s2-TextField" type="text" id="${id}" ${extra} value="${esc(value)}"></div>
  </div>`;
}

function shapeFields(prefix, obj, cfg, useCfg) {
  const kind = useCfg ? cfg.kind : (obj && obj.kind ? obj.kind.type : "box");
  const pick = (name, def) => (useCfg ? cfg[name] : obj && obj.kind && obj.kind[name] != null ? obj.kind[name] : def);
  if (kind === "cylinder" || kind === "cone") {
    return `
      ${rowRange(`${prefix}-radius`, "Radius (m)", pick("radius", kind === "cone" ? 25 : 20), 1, 1000, 1, "metres")}
      ${rowRange(`${prefix}-height`, "Height (m)", pick("height", kind === "cone" ? 50 : 60), 1, 1000, 1, "metres")}
      ${rowRange(`${prefix}-segments`, "Segments", pick("segments", 16), 3, 128, 1, "radial segments")}`;
  }
  return `
    ${rowRange(`${prefix}-width`, "Width (m)", pick("width", 60), 1, 1000, 1, "local X, metres")}
    ${rowRange(`${prefix}-depth`, "Depth (m)", pick("depth", 60), 1, 1000, 1, "local Z, metres")}
    ${rowRange(`${prefix}-height`, "Height (m)", pick("height", 40), 1, 1000, 1, "local Y, metres")}`;
}

function shapePayload(prefix, kind) {
  const val = (id) => Number(document.getElementById(id + "-n")?.value ?? document.getElementById(id)?.value);
  if (kind === "cylinder" || kind === "cone") {
    return { radius: val(`${prefix}-radius`), height: val(`${prefix}-height`), segments: Math.round(val(`${prefix}-segments`)) };
  }
  return { width: val(`${prefix}-width`), depth: val(`${prefix}-depth`), height: val(`${prefix}-height`) };
}

function bindRange(id, obj, key) {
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
  };
  setFill();
  range.addEventListener("input", () => set(range.value));
  num.addEventListener("change", () => set(num.value));
}

function fillCfgFrom(kind, o) {
  const c = objects.cfg;
  c.position = [o.position[0], o.position[1]];
  c.x = o.position[0];
  c.y = o.position[1];
  c.rotation_deg = o.rotation_deg || 0;
  c.scale = o.scale || 1;
  c.offset_m = o.offset_m || 0;
  for (const key of ["width", "depth", "height", "radius", "segments"]) {
    if (o.kind && o.kind[key] != null) c[key] = o.kind[key];
  }
}

export function objectsStatus() {
  return {
    count: objects.list.length,
    names: objects.list.map((o) => o.name),
    selected: objects.selected,
    report: objects.report,
    meshReport: objects.meshReport,
    lastReport: objects.lastReport,
    lastMeshReport: objects.lastMeshReport,
  };
}

export async function objectsAfterStats(ctx) {
  if (ctx) objects.ctx = ctx;
  const c = objects.ctx;
  if (!c || !c.state.engine) return;
  try {
    const res = await c.state.engine.objects({ action: "get" });
    objects.list = res.objects || [];
    if (!objects.list.some((o) => o.name === objects.selected)) {
      objects.selected = objects.list.length ? objects.list[0].name : "";
    }
    const a = objects.list.find((o) => o.name === objects.cfg.a);
    if (!a && objects.list[0]) objects.cfg.a = objects.list[0].name;
    const b = objects.list.find((o) => o.name === objects.cfg.b);
    if (!b) objects.cfg.b = (objects.list.find((o) => o.name !== objects.cfg.a) || {}).name || "";
    if (c.state.panel === "objects") {
      const body = document.getElementById("panel-body");
      if (body) renderObjectsPanel(body, c);
    }
  } catch (err) {
    objects.list = [];
  }
}

async function callObjects(ctx, payload, label) {
  if (!ctx.state.engine || !ctx.state.ready) {
    ctx.setMessage("Generate terrain first", true);
    return null;
  }
  ctx.setBusy(label);
  await new Promise((r) => setTimeout(r, 20));
  try {
    const t0 = performance.now();
    const res = await ctx.state.engine.objects(payload);
    const ms = performance.now() - t0;
    objects.list = res.objects || objects.list;
    if (payload.action === "add" && res.name) objects.selected = res.name;
    if (res.report) {
      if (payload.action === "terrain") {
        objects.lastReport = res.report;
        objects.report = `Terrain CSG ${res.report.op}: ${res.report.coveredCells} covered cells, ${res.report.changedCells} changed, max delta ${Number(res.report.maxDeltaM).toFixed(3)} m (${ms.toFixed(1)} ms)`;
      } else if (payload.action === "mesh") {
        objects.lastMeshReport = res.report;
        objects.meshReport = `Mesh CSG ${res.report.op}: ${res.report.a} + ${res.report.b} -> ${res.report.name} (${res.report.triangles} triangles, ${res.report.vertices} vertices, ${ms.toFixed(1)} ms)`;
        objects.selected = res.report.name;
      }
    }
    ctx.setMessage(res.message || "Objects updated");
    await ctx.applyStats(res);
    return res;
  } catch (err) {
    ctx.setMessage(String((err && err.message) || err), true);
    return null;
  } finally {
    ctx.setBusy(null);
    renderObjectsPanelInto(ctx);
  }
}

export function renderObjectsPanel(body, ctx) {
  objects.ctx = ctx;
  const c = objects.cfg;
  const sel = objects.list.find((o) => o.name === objects.selected) || null;
  const names = objects.list.map((o) => o.name);
  const selKind = sel && sel.kind ? sel.kind.type : "box";
  const kindOpts = SEP_OPTIONS;
  body.innerHTML = `
    <div class="tw-section">
      <div class="s2-Section-header">${icon("file-binary", 16)} Mesh objects</div>
      <p class="s2-Section-note">Boxes, cylinders and cones run through <code>terrane-core</code> mesh objects (<code>validate_objects</code>, <code>csg_terrain_heightfield</code>, <code>csg_mesh_objects</code>) inside the Web Worker, so the page stays responsive. Each add, edit, remove or CSG run is one undo step. Objects are saved in the <code>.terrane</code> project, local slots and <code>.tses</code> sessions.</p>
      ${rowSelect("obj-kind", "Shape", c.kind, kindOpts, "core primitive")}
      ${rowText("obj-name", "Name", c.name, "empty: next free name", 'maxlength="48" autocomplete="off" spellcheck="false"')}
      ${rowRange("obj-x", "Position X", c.x, 0, 1, 0.01, "tile 0..1")}
      ${rowRange("obj-y", "Position Y", c.y, 0, 1, 0.01, "tile 0..1")}
      ${shapeFields("obj-add", null, c, true)}
      <div class="tw-btn-row">
        <button class="s2-Button s2-Button--primary s2-Button--S" id="btn-object-add" type="button">${icon("plus", 16)} Add object</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-object-clear" type="button"${objects.list.length ? "" : " disabled"}>${icon("trash", 16)} Remove all</button>
      </div>
    </div>
    <div class="tw-section">
      <div class="s2-Section-header">${icon("graph", 16)} Objects in the project (${objects.list.length})</div>
      ${objects.list.length
        ? `<div class="tw-btn-row" role="group" aria-label="Mesh objects">${objects.list.map((o) => `<button class="s2-Button s2-Button--${o.name === objects.selected ? "primary" : "secondary"} s2-Button--S tw-object-item" type="button" data-object-name="${esc(o.name)}">${esc(o.name)} · ${esc(o.kind ? o.kind.type : "?")}</button>`).join("")}</div>`
        : `<p class="s2-Section-note">No objects yet. Add a box, cylinder or cone above.</p>`}
    </div>
    ${sel ? `
    <div class="tw-section">
      <div class="s2-Section-header">${icon("gear", 16)} Selected object: ${esc(sel.name)}</div>
      ${rowRange("obj-sel-x", "Position X", sel.position[0], 0, 1, 0.01, "tile 0..1")}
      ${rowRange("obj-sel-y", "Position Y", sel.position[1], 0, 1, 0.01, "tile 0..1")}
      ${rowRange("obj-sel-rot", "Rotation Y", sel.rotation_deg || 0, -180, 180, 1, "degrees")}
      ${rowRange("obj-sel-scale", "Scale", sel.scale || 1, 0.05, 10, 0.05, "uniform")}
      ${rowRange("obj-sel-offset", "Offset Y", sel.offset_m || 0, -200, 200, 0.5, "metres")}
      ${shapeFields("obj-sel", sel, c, false)}
      <div class="tw-btn-row">
        <button class="s2-Button s2-Button--primary s2-Button--S" id="btn-object-update" type="button">${icon("check", 16)} Update object</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-object-remove" type="button">${icon("trash", 16)} Remove object</button>
      </div>
    </div>
    <div class="tw-section">
      <div class="s2-Section-header">${icon("zap", 16)} CSG with the heightfield</div>
      <p class="s2-Section-note">Uses <code>csg_terrain_heightfield</code>: union raises covered cells to the mesh top, subtract lowers them to the mesh bottom, intersect clamps inside the footprint and flattens cells outside it to zero. One undo step.</p>
      ${rowSelect("obj-terrain-op", "Operation", c.op, [["union", "Union (add)"], ["subtract", "Subtract (cut)"], ["intersect", "Intersect"]], "with terrain")}
      <div class="tw-btn-row">
        <button class="s2-Button s2-Button--primary s2-Button--S" id="btn-object-terrain" type="button">${icon("play", 16)} Apply to terrain</button>
      </div>
      <div class="s2-InlineAlert tw-info-box" id="obj-terrain-report"${objects.report ? "" : " hidden"}>${esc(objects.report)}</div>
    </div>
    <div class="tw-section">
      <div class="s2-Section-header">${icon("graph", 16)} CSG between two objects</div>
      <p class="s2-Section-note">Uses <code>csg_mesh_objects</code> (BSP clipping in world metres). Both inputs stay in the scene; the result is added as a new embedded mesh object. One undo step.</p>
      ${rowSelect("obj-mesh-a", "Object A", c.a, [["", "Pick object A"], ...names.map((n) => [n, n])], "first solid")}
      ${rowSelect("obj-mesh-b", "Object B", c.b, [["", "Pick object B"], ...names.map((n) => [n, n])], "second solid")}
      ${rowSelect("obj-mesh-op", "Operation", c.meshOp, [["union", "Union (add)"], ["subtract", "Subtract (A - B)"], ["intersect", "Intersect"]], "mesh to mesh")}
      ${rowText("obj-result-name", "Result name", c.resultName, "empty: A_op_B", 'maxlength="48" autocomplete="off" spellcheck="false"')}
      <div class="tw-btn-row">
        <button class="s2-Button s2-Button--primary s2-Button--S" id="btn-object-mesh" type="button"${c.a && c.b && c.a !== c.b ? "" : " disabled"}>${icon("play", 16)} Run mesh CSG</button>
      </div>
      <div class="s2-InlineAlert tw-info-box" id="obj-mesh-report"${objects.meshReport ? "" : " hidden"}>${esc(objects.meshReport)}</div>
    </div>` : ""}`;

  const rerender = () => renderObjectsPanelInto(ctx);
  document.getElementById("obj-kind").addEventListener("change", (ev) => { c.kind = ev.target.value; rerender(); });
  document.getElementById("obj-name").addEventListener("input", (ev) => { c.name = ev.target.value; });
  bindRange("obj-x", c, "x");
  bindRange("obj-y", c, "y");
  bindRange("obj-add-width", c, "width");
  bindRange("obj-add-depth", c, "depth");
  bindRange("obj-add-height", c, "height");
  bindRange("obj-add-radius", c, "radius");
  bindRange("obj-add-segments", c, "segments");
  document.getElementById("btn-object-add").addEventListener("click", () => {
    const payload = { action: "add", kind: c.kind, position: [Number(c.x), Number(c.y)], ...shapePayload("obj-add", c.kind) };
    if (c.name.trim()) payload.name = c.name.trim();
    callObjects(ctx, payload, "Adding mesh object…");
  });
  document.getElementById("btn-object-clear").addEventListener("click", () => callObjects(ctx, { action: "clear" }, "Removing objects…"));
  for (const b of body.querySelectorAll(".tw-object-item")) {
    b.addEventListener("click", () => {
      objects.selected = b.dataset.objectName;
      const o = objects.list.find((x) => x.name === objects.selected);
      if (o) fillCfgFrom(o.kind.type, o);
      rerender();
    });
  }
  if (sel) {
    bindRange("obj-sel-x", c, "x");
    bindRange("obj-sel-y", c, "y");
    bindRange("obj-sel-rot", c, "rotation_deg");
    bindRange("obj-sel-scale", c, "scale");
    bindRange("obj-sel-offset", c, "offset_m");
    bindRange("obj-sel-width", c, "width");
    bindRange("obj-sel-depth", c, "depth");
    bindRange("obj-sel-height", c, "height");
    bindRange("obj-sel-radius", c, "radius");
    bindRange("obj-sel-segments", c, "segments");
    document.getElementById("btn-object-update").addEventListener("click", () => {
      const payload = { action: "update", name: sel.name, position: [Number(c.x), Number(c.y)], rotation_deg: Number(c.rotation_deg), scale: Number(c.scale), offset_m: Number(c.offset_m), ...shapePayload("obj-sel", selKind) };
      callObjects(ctx, payload, "Updating mesh object…");
    });
    document.getElementById("btn-object-remove").addEventListener("click", () => callObjects(ctx, { action: "remove", name: sel.name }, "Removing mesh object…"));
    document.getElementById("obj-terrain-op").addEventListener("change", (ev) => { c.op = ev.target.value; });
    document.getElementById("btn-object-terrain").addEventListener("click", () => callObjects(ctx, { action: "terrain", name: sel.name, op: c.op }, "Running terrain CSG…"));
    document.getElementById("obj-mesh-a").addEventListener("change", (ev) => { c.a = ev.target.value; rerender(); });
    document.getElementById("obj-mesh-b").addEventListener("change", (ev) => { c.b = ev.target.value; rerender(); });
    document.getElementById("obj-mesh-op").addEventListener("change", (ev) => { c.meshOp = ev.target.value; });
    document.getElementById("obj-result-name").addEventListener("input", (ev) => { c.resultName = ev.target.value; });
    document.getElementById("btn-object-mesh").addEventListener("click", () => {
      const payload = { action: "mesh", a: c.a, b: c.b, op: c.meshOp };
      if (c.resultName.trim()) payload.name = c.resultName.trim();
      callObjects(ctx, payload, "Running mesh CSG…");
    });
  }
}

const SEP_OPTIONS = [["box", "Box"], ["cylinder", "Cylinder"], ["cone", "Cone"]];

export function renderObjectsPanelInto(ctx) {
  if (!ctx || ctx.state.panel !== "objects") return;
  const body = document.getElementById("panel-body");
  if (!body) return;
  renderObjectsPanel(body, ctx);
}
