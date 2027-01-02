// Terrane Web: browser editor around terrane-core (WebAssembly) and a WebGL
// viewport. The core does the real work: procedural generators, hydraulic and
// thermal erosion, brush edits, map rendering, PNG/OBJ/STL and project
// encoding. This file is the Primer workspace, the camera, the WebGL mesh and
// map views, and the export buttons.

import { createEngine } from "./engine-client.js";
import { icon } from "./icons.js";
import { initPaths, pathsAfterStats, pathsScheduleOverlay, pathsStatus, renderPathsPanel } from "./paths.js";
import { objectsAfterStats, objectsStatus, renderObjectsPanel } from "./objects.js";
import {
  persistenceSupported, saveStoredParts, loadStoredSession, deleteSlot, createSlot, renameSlot,
  listStoredSessions, getActiveSlot, setActiveSlot, validSlot, SLOT_COUNT, SLOT_BUDGET_BYTES,
  getLibrary, createFolder, renameFolder, deleteFolder, moveSlotToFolder, addSlotTag, removeSlotTag,
  setSlotTags,
} from "./persist.js";
import { filterSlots, allTags, folderCounts, normalizeTags } from "./library.js";

const enginePromise = createEngine();

const state = {
  engine: null,
  backend: "WebGL 2",
  gl: null,
  gl2: false,
  ready: false,
  view: "terrain",
  panel: "generate",
  mapKind: "shaded",
  stats: null,
  height: null,
  gridW: 0,
  gridH: 0,
  mapData: null,
  mapMask: null,
  camera: { yaw: 0.72, pitch: 0.62, dist: 2.35 },
  brush: { tool: "raise", radius: 0.18, strength: 0.35 },
  gen: {
    preset: "alpine",
    kind: "fbm",
    frequency: 3,
    octaves: 7,
    lacunarity: 2,
    gain: 0.5,
    warpStrength: 0.09,
    warpFrequency: 2,
    warpOctaves: 4,
    seed: 7,
    size: 256,
    name: "Terrane",
    worldSizeM: 4096,
    heightScaleM: 900,
    seaLevelM: 0,
  },
  ero: {
    droplets: 20000,
    capacity: 4,
    erosionRate: 0.3,
    depositionRate: 0.3,
    inertia: 0.05,
    gravity: 4,
    evaporation: 0.01,
    minSlope: 0.01,
    brushRadius: 3,
    maxSteps: 64,
    waveSize: 512,
    seed: 7,
    useThermal: true,
    talusAngleDeg: 36,
    thermalIterations: 12,
    thermalRate: 0.35,
    strata: false,
    strataLayers: 8,
    strataSeed: 1,
    mask: "",
    protect: false,
    protectMargin: 0,
    protectFeather: 12,
    proc: "fluvial",
    procIterations: 8,
    procSeed: 7,
  },
  aux: { masks: [], active: "", splat: null, maskBytes: 0, splatBytes: 0, lastMessage: "", lastRefused: "", lastPaint: null, exportBytes: 0, exportMessage: "" },
  auxPreview: null,
  maskCfg: {
    active: "", name: "slope", generator: "slope",
    slopeMin: 0, slopeMax: 60, hLow: 0, hHigh: 1, curvStrength: 8, wetRadius: 3,
    noiseSeed: 7, noiseFreq: 4, noiseOct: 5, noiseLac: 2, noiseGain: 0.5, noiseOffset: 0,
    paintedName: "painted", createValue: 0,
    op: "invert", opRadius: 2, opBLayer: "", opTarget: "",
    lvInLow: 0, lvInHigh: 1, lvGamma: 1, lvOutLow: 0, lvOutHigh: 1,
    combMode: "multiply", combAmount: 0.5,
    paintX: 0.5, paintY: 0.5, paintRadius: 0.1, paintStrength: 0.8, paintValue: 1, paintLayer: "",
    protectMargin: 0, protectFeather: 12,
  },
  splatCfg: { material: "rock", fromMask: "", weight: 0.7, replace: false, previewPlane: false, newMaterial: "" },
  graphView: null,
  graphPlugins: [],
  graphCfg: { addKind: "generator", from: "", to: "", selected: "", pluginName: "" },
  materialsCfg: { newName: "", paintBrush: "", paintRadius: 0.08, paintStrength: 0.8 },
  materialsView: null,
  albedoView: null,
  albedoCfg: {
    newName: "", newKind: "colour", newTexture: "", newMaterial: "",
    newTiling: 2, newScale: 1, newRotation: 0, newTriplanar: true,
    textureName: "", textureKind: "albedo", channel: "albedo",
  },
  meshMax: 65536,
  exportMapKind: "shaded",
  importFormat: "auto",
  importWidth: 64,
  importHeight: 64,
  lastMs: 0,
  draws: 0,
  lastErosion: null,
  lastBrush: null,
  // Byte length of the last downloaded export buffer. The page keeps the
  // bytes resident until the next export replaces them, so the resident
  // memory plan counts them toward the 1,024 MiB ceiling.
  lastExportBytes: 0,
  exportBakeLayers: false,
  pointer: { down: false, painting: false, orbiting: false, lastX: 0, lastY: 0, lastPaint: 0 },
  busy: false,
  busyTimer: null,
  paintChain: Promise.resolve(),
  editSeq: 0,
  persist: {
    supported: persistenceSupported(),
    state: persistenceSupported() ? "idle" : "unsupported",
    slot: 1,
    slotName: "",
    slots: [],
    encoding: null,
    bytes: 0,
    savedAt: "",
    undo: 0,
    redo: 0,
    droppedUndo: 0,
    droppedRedo: 0,
    grid: null,
    error: "",
    saves: 0,
    saveMs: 0,
    idbMs: 0,
    restoreMs: 0,
    timer: null,
    chain: Promise.resolve(),
    suppress: false,
  },
  library: {
    folders: [],
    filter: { query: "", folder: "all", tag: "" },
    editingFolder: null,
    error: "",
  },
  memory: { peakWasmBytes: 0, memoryBytes: 0, wasmBytes: 0, workerPeakWasmBytes: 0, workerIndex: 1, lastExportBytes: 0 },
  recycle: { count: 0, last: null, lastError: "", timer: null, chain: Promise.resolve() },
  lastRefusal: null,
  message: "",
  lastError: "",
};

// ---------------------------------------------------------------------------
// Grid memory plan and the 1,024 MiB resident ceiling.
//
// Written plan (web/README.md "Memory plan"):
//   heights 4 B/cell + five maps 20 B/cell = 24 B/cell for a project with all
//   maps; the stacks hold at most undoLimit snapshots (8 at 256² and below,
//   4 above 256² up to 2048², 1 at 4096²); a session encode makes a temporary
//   copy capped at 128 MiB; and the last export buffer (the bytes of the last
//   downloaded export) stays resident until it is replaced, so it counts
//   toward the same ceiling.
// Resident plan = cells * 24 * (1 + undoLimit) + 128 MiB + lastExportBytes.
//   2048²: 4,194,304 * 24 * 5 + 128 MiB = 480 + 128 = 608 MiB.
//   4096²: 16,777,216 * 24 * 2 + 128 MiB = 768 + 128 = 896 MiB, leaving
//          128 MiB for the last export buffer (a 4096² 16-bit PNG/EXR is
//          32-64 MiB; a 4096² .tses export is refused by the 512 MiB budget).
//   8192²: 67,108,864 * 24 * 2 + 128 MiB = 3,072 + 128 = 3,200 MiB, refused.
// The ceiling is 1,024 MiB resident; anything above it is refused before any
// wasm allocation, with the current terrain left intact.
// ---------------------------------------------------------------------------
const MEMORY_BUDGET_BYTES = 1024 * 1024 * 1024;
const SESSION_COPY_BYTES = 128 * 1024 * 1024;
const GRID_MIN = 64;
const GRID_MAX = 4096;
const MB = 1024 * 1024;
const MAX_UNDO_STEPS = 8;
const SINGLE_BLOB_CAP_BYTES = 128 * 1024 * 1024;

function undoLimitFor(size) {
  if (size * size > 2048 * 2048) return 1;
  return size * size > 256 * 256 ? 4 : 8;
}

function gridPlan(size, lastExportBytes = state.lastExportBytes || 0) {
  const cells = size * size;
  const undoLimit = undoLimitFor(size);
  const projectWithMaps = cells * 24;
  const rawSnapshots = projectWithMaps * (1 + undoLimit);
  const residentBytes = rawSnapshots + SESSION_COPY_BYTES + lastExportBytes;
  return {
    size,
    cells,
    undoLimit,
    bytesPerCellWithMaps: 24,
    projectWithMapsBytes: projectWithMaps,
    snapshotsWithMaps: 1 + undoLimit,
    rawSnapshotsBytes: rawSnapshots,
    sessionCopyBytes: SESSION_COPY_BYTES,
    lastExportBytes,
    plannedWorstBytes: residentBytes,
    residentBytes,
    budgetBytes: MEMORY_BUDGET_BYTES,
    fits: residentBytes <= MEMORY_BUDGET_BYTES,
  };
}

function mibOf(n) {
  return `${Number((n / MB).toFixed(1)).toLocaleString("en-US")} MiB`;
}

function planMessage(plan) {
  const exportNote = plan.lastExportBytes > 0
    ? ` plus the ${mibOf(plan.lastExportBytes)} last export buffer still resident`
    : "";
  return `Requested ${plan.size}×${plan.size} refused: the written memory plan needs about ${mibOf(plan.plannedWorstBytes)} resident worst case (${mibOf(plan.rawSnapshotsBytes)} for ${plan.snapshotsWithMaps} map-bearing projects at ${plan.undoLimit} undo step${plan.undoLimit === 1 ? "" : "s"}, plus a ${mibOf(plan.sessionCopyBytes)} session encode copy${exportNote}), above the ${mibOf(plan.budgetBytes)} resident ceiling. Nothing was allocated; the current terrain is unchanged. The browser ceiling stays ${GRID_MAX}×${GRID_MAX}.`;
}

// Import guard: refuse a session or project import before anything is staged
// when its resident worst case plus the last export buffer is above the
// 1,024 MiB ceiling. `undoSteps` is the number of snapshots the import holds
// in addition to the current one; default is the plan's undo limit for the
// grid. Returns a message, or null when the import fits.
function residentImportGuard(size, undoSteps = undefined, lastExportBytes = undefined) {
  const n = Number(size);
  if (!Number.isFinite(n) || n <= 0) return null;
  const cells = n * n;
  const limit = undoLimitFor(n);
  const undo = undoSteps === undefined ? limit : Math.min(Math.max(0, Number(undoSteps) || 0), limit);
  const lastExport = lastExportBytes === undefined
    ? (state.lastExportBytes || 0)
    : Math.max(0, Number(lastExportBytes) || 0);
  const needed = cells * 24 * (1 + undo) + SESSION_COPY_BYTES + lastExport;
  if (needed <= MEMORY_BUDGET_BYTES) return null;
  const exportNote = lastExport > 0 ? ` and the ${mibOf(lastExport)} last export buffer still resident` : "";
  return `Import refused before staging anything: ${n}×${n} with ${undo} undo snapshot${undo === 1 ? "" : "s"} needs about ${mibOf(needed)} resident (terrain and undo plus a ${mibOf(SESSION_COPY_BYTES)} session copy${exportNote}), above the ${mibOf(MEMORY_BUDGET_BYTES)} resident ceiling. The current terrain is unchanged.`;
}

const $ = (id) => document.getElementById(id);
const canvas = $("viewport");

// ---------------------------------------------------------------------------
// Tiny 4x4 column-major matrix helpers for the camera and the brush ray.
// ---------------------------------------------------------------------------
function perspective(fovy, aspect, near, far) {
  const f = 1 / Math.tan(fovy / 2);
  const nf = 1 / (near - far);
  return new Float32Array([
    f / aspect, 0, 0, 0,
    0, f, 0, 0,
    0, 0, (far + near) * nf, -1,
    0, 0, 2 * far * near * nf, 0,
  ]);
}
function normalize3(v) {
  const l = Math.hypot(v[0], v[1], v[2]) || 1;
  return [v[0] / l, v[1] / l, v[2] / l];
}
function cross3(a, b) {
  return [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
}
function dot3(a, b) { return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]; }
function lookAt(eye, target, up) {
  const z = normalize3([eye[0] - target[0], eye[1] - target[1], eye[2] - target[2]]);
  const x = normalize3(cross3(up, z));
  const y = cross3(z, x);
  return new Float32Array([
    x[0], y[0], z[0], 0,
    x[1], y[1], z[1], 0,
    x[2], y[2], z[2], 0,
    -dot3(x, eye), -dot3(y, eye), -dot3(z, eye), 1,
  ]);
}
function mul4(a, b) {
  const out = new Float32Array(16);
  for (let c = 0; c < 4; c++) {
    for (let r = 0; r < 4; r++) {
      out[c * 4 + r] =
        a[r] * b[c * 4] + a[4 + r] * b[c * 4 + 1] + a[8 + r] * b[c * 4 + 2] + a[12 + r] * b[c * 4 + 3];
    }
  }
  return out;
}
function invert4(m) {
  const inv = new Float32Array(16);
  inv[0] = m[5] * m[10] * m[15] - m[5] * m[11] * m[14] - m[9] * m[6] * m[15] + m[9] * m[7] * m[14] + m[13] * m[6] * m[11] - m[13] * m[7] * m[10];
  inv[4] = -m[4] * m[10] * m[15] + m[4] * m[11] * m[14] + m[8] * m[6] * m[15] - m[8] * m[7] * m[14] - m[12] * m[6] * m[11] + m[12] * m[7] * m[10];
  inv[8] = m[4] * m[9] * m[15] - m[4] * m[11] * m[13] - m[8] * m[5] * m[15] + m[8] * m[7] * m[13] + m[12] * m[5] * m[11] - m[12] * m[7] * m[9];
  inv[12] = -m[4] * m[9] * m[14] + m[4] * m[10] * m[13] + m[8] * m[5] * m[14] - m[8] * m[6] * m[13] - m[12] * m[5] * m[10] + m[12] * m[6] * m[9];
  inv[1] = -m[1] * m[10] * m[15] + m[1] * m[11] * m[14] + m[9] * m[2] * m[15] - m[9] * m[3] * m[14] - m[13] * m[2] * m[11] + m[13] * m[3] * m[10];
  inv[5] = m[0] * m[10] * m[15] - m[0] * m[11] * m[14] - m[8] * m[2] * m[15] + m[8] * m[3] * m[14] + m[12] * m[2] * m[11] - m[12] * m[3] * m[10];
  inv[9] = -m[0] * m[9] * m[15] + m[0] * m[11] * m[13] + m[8] * m[1] * m[15] - m[8] * m[3] * m[13] - m[12] * m[1] * m[11] + m[12] * m[3] * m[9];
  inv[13] = m[0] * m[9] * m[14] - m[0] * m[10] * m[13] - m[8] * m[1] * m[14] + m[8] * m[2] * m[13] + m[12] * m[1] * m[10] - m[12] * m[2] * m[9];
  inv[2] = m[1] * m[6] * m[15] - m[1] * m[7] * m[14] - m[5] * m[2] * m[15] + m[5] * m[3] * m[14] + m[13] * m[2] * m[7] - m[13] * m[3] * m[6];
  inv[6] = -m[0] * m[6] * m[15] + m[0] * m[7] * m[14] + m[4] * m[2] * m[15] - m[4] * m[3] * m[14] - m[12] * m[2] * m[7] + m[12] * m[3] * m[6];
  inv[10] = m[0] * m[5] * m[15] - m[0] * m[7] * m[13] - m[4] * m[1] * m[15] + m[4] * m[3] * m[13] + m[12] * m[1] * m[7] - m[12] * m[3] * m[5];
  inv[14] = -m[0] * m[5] * m[14] + m[0] * m[6] * m[13] + m[4] * m[1] * m[14] - m[4] * m[2] * m[13] - m[12] * m[1] * m[6] + m[12] * m[2] * m[5];
  inv[3] = -m[1] * m[6] * m[11] + m[1] * m[7] * m[10] + m[5] * m[2] * m[11] - m[5] * m[3] * m[10] - m[9] * m[2] * m[7] + m[9] * m[3] * m[6];
  inv[7] = m[0] * m[6] * m[11] - m[0] * m[7] * m[10] - m[4] * m[2] * m[11] + m[4] * m[3] * m[10] + m[8] * m[2] * m[7] - m[8] * m[3] * m[6];
  inv[11] = -m[0] * m[5] * m[11] + m[0] * m[7] * m[9] + m[4] * m[1] * m[11] - m[4] * m[3] * m[9] - m[8] * m[1] * m[7] + m[8] * m[3] * m[5];
  inv[15] = m[0] * m[5] * m[10] - m[0] * m[6] * m[9] - m[4] * m[1] * m[10] + m[4] * m[2] * m[9] + m[8] * m[1] * m[6] - m[8] * m[2] * m[5];
  let det = m[0] * inv[0] + m[1] * inv[4] + m[2] * inv[8] + m[3] * inv[12];
  det = 1 / (det || 1);
  for (let i = 0; i < 16; i++) inv[i] *= det;
  return inv;
}

function cameraMatrices() {
  const { yaw, pitch, dist } = state.camera;
  const cp = Math.cos(pitch);
  const eye = [dist * cp * Math.sin(yaw), dist * Math.sin(pitch), dist * cp * Math.cos(yaw)];
  const view = lookAt(eye, [0, 0, 0], [0, 1, 0]);
  const aspect = canvas.width > 0 && canvas.height > 0 ? canvas.width / canvas.height : 1.6;
  const proj = perspective((45 * Math.PI) / 180, aspect, 0.05, 60);
  return { eye, view, proj, vp: mul4(proj, view) };
}

// ---------------------------------------------------------------------------
// WebGL setup: one shader set in GLSL ES 1.00 that runs on WebGL 2 and 1.
// ---------------------------------------------------------------------------
const terrainVS = `
attribute vec3 a_pos; attribute vec3 a_nrm; attribute vec3 a_col;
uniform mat4 u_mvp; varying vec3 v_nrm; varying vec3 v_col;
void main() { v_nrm = a_nrm; v_col = a_col; gl_Position = u_mvp * vec4(a_pos, 1.0); }`;
const terrainFS = `
precision mediump float;
varying vec3 v_nrm; varying vec3 v_col; uniform float u_wire;
void main() {
  if (u_wire > 0.5) { gl_FragColor = vec4(v_col, 1.0); return; }
  vec3 n = normalize(v_nrm);
  vec3 l = normalize(vec3(0.48, 0.86, 0.38));
  float d = max(dot(n, l), 0.0);
  float sky = 0.5 + 0.5 * n.y;
  vec3 c = v_col * (0.26 + 0.72 * d + 0.14 * sky);
  gl_FragColor = vec4(pow(c, vec3(0.9)), 1.0);
}`;
const mapVS = `
attribute vec2 a_pos; attribute vec2 a_uv; uniform vec2 u_scale; varying vec2 v_uv;
void main() { v_uv = a_uv; gl_Position = vec4(a_pos * u_scale, 0.0, 1.0); }`;
const mapFS = `
precision mediump float; uniform sampler2D u_tex; varying vec2 v_uv;
void main() { gl_FragColor = texture2D(u_tex, v_uv); }`;

const gfx = {
  terrainProg: null,
  mapProg: null,
  solid: null,
  wire: null,
  mapTex: null,
  quad: null,
};

function compileShader(type, src) {
  const gl = state.gl;
  const s = gl.createShader(type);
  gl.shaderSource(s, src);
  gl.compileShader(s);
  if (!gl.getShaderParameter(s, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(s) || "shader compile failed");
  return s;
}
function linkProgram(vs, fs) {
  const gl = state.gl;
  const p = gl.createProgram();
  gl.attachShader(p, compileShader(gl.VERTEX_SHADER, vs));
  gl.attachShader(p, compileShader(gl.FRAGMENT_SHADER, fs));
  gl.linkProgram(p);
  if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p) || "program link failed");
  return p;
}

function initGL() {
  const opts = { antialias: true, preserveDrawingBuffer: true, alpha: false };
  const force1 = new URLSearchParams(location.search).get("gl") === "1";
  let gl = null;
  if (!force1) {
    try { gl = canvas.getContext("webgl2", opts); } catch (e) { gl = null; }
  }
  state.gl2 = Boolean(gl);
  if (!gl) gl = canvas.getContext("webgl", opts) || canvas.getContext("experimental-webgl", opts);
  if (!gl) throw new Error("WebGL is not available in this browser");
  state.gl = gl;
  state.backend = state.gl2 ? "WebGL 2" : "WebGL 1";
  gfx.terrainProg = linkProgram(terrainVS, terrainFS);
  gfx.mapProg = linkProgram(mapVS, mapFS);
  gfx.quad = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, gfx.quad);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 0, 0, 1, -1, 1, 0, -1, 1, 0, 1, 1, 1, 1, 1]), gl.STATIC_DRAW);
  resizeCanvas();
  if (typeof ResizeObserver !== "undefined") new ResizeObserver(resizeCanvas).observe($("canvas-wrap"));
  window.addEventListener("resize", resizeCanvas);
}
// Fit the drawing buffer to the wrapper at the clamped device pixel ratio.
// Returns true when the size changed; changing canvas.width/height clears the
// buffer to black, so the caller must draw in the same task.
function fitCanvas() {
  if (!state.gl) return false;
  const wrap = $("canvas-wrap");
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  const w = Math.max(1, Math.round(wrap.clientWidth * dpr));
  const h = Math.max(1, Math.round(wrap.clientHeight * dpr));
  if (canvas.width === w && canvas.height === h) return false;
  canvas.width = w;
  canvas.height = h;
  state.gl.viewport(0, 0, w, h);
  return true;
}
// ResizeObserver and window resize entry point: resize and redraw a frame.
function resizeCanvas() {
  if (fitCanvas()) draw();
}

// ---------------------------------------------------------------------------
// Terrain geometry for the WebGL views.
// ---------------------------------------------------------------------------
function rampColor(t) {
  const stops = [
    [0.0, [0.52, 0.48, 0.33]],
    [0.16, [0.25, 0.44, 0.24]],
    [0.48, [0.40, 0.38, 0.33]],
    [0.72, [0.58, 0.57, 0.56]],
    [0.86, [0.90, 0.92, 0.95]],
    [1.0, [0.97, 0.98, 1.0]],
  ];
  if (t <= 0) return stops[0][1];
  for (let i = 1; i < stops.length; i++) {
    if (t <= stops[i][0]) {
      const a = stops[i - 1];
      const b = stops[i];
      const f = (t - a[0]) / (b[0] - a[0] || 1);
      return [a[1][0] + (b[1][0] - a[1][0]) * f, a[1][1] + (b[1][1] - a[1][1]) * f, a[1][2] + (b[1][2] - a[1][2]) * f];
    }
  }
  return stops[stops.length - 1][1];
}

function buildMesh(maxSide, wire) {
  const gl = state.gl;
  if (!gl || !state.height || !state.gridW) return null;
  const W = state.gridW;
  const H = state.gridH;
  const h = state.height;
  const stride = Math.max(1, Math.ceil((Math.max(W, H) - 1) / (maxSide - 1)));
  const xs = [];
  for (let x = 0; x < W; x += stride) xs.push(x);
  if (xs[xs.length - 1] !== W - 1) xs.push(W - 1);
  const ys = [];
  for (let y = 0; y < H; y += stride) ys.push(y);
  if (ys[ys.length - 1] !== H - 1) ys.push(H - 1);
  const cols = xs.length;
  const rows = ys.length;
  const n = cols * rows;
  const pos = new Float32Array(n * 3);
  const nrm = new Float32Array(n * 3);
  const col = new Float32Array(n * 3);
  const stats = state.stats || {};
  const seaNorm = stats.heightScaleM ? (stats.seaLevelM || 0) / stats.heightScaleM : 0;
  const sx = (W - 1) / 2;
  const sy = (H - 1) / 2;
  for (let j = 0; j < rows; j++) {
    const gy = ys[j];
    for (let i = 0; i < cols; i++) {
      const gx = xs[i];
      const idx = j * cols + i;
      const hv = h[gy * W + gx];
      pos[idx * 3] = (gx / (W - 1)) * 2 - 1;
      pos[idx * 3 + 1] = 0.9 * (hv - 0.5);
      pos[idx * 3 + 2] = (gy / (H - 1)) * 2 - 1;
      const xm = h[gy * W + Math.max(gx - 1, 0)];
      const xp = h[gy * W + Math.min(gx + 1, W - 1)];
      const ym = h[Math.max(gy - 1, 0) * W + gx];
      const yp = h[Math.min(gy + 1, H - 1) * W + gx];
      const slopeX = 0.9 * (xp - xm) * sx;
      const slopeZ = 0.9 * (yp - ym) * sy;
      const nn = normalize3([-slopeX, 1, -slopeZ]);
      nrm[idx * 3] = nn[0];
      nrm[idx * 3 + 1] = nn[1];
      nrm[idx * 3 + 2] = nn[2];
      let c;
      if (hv <= seaNorm) {
        const d = seaNorm > 0 ? Math.min(1, Math.max(0, hv / seaNorm)) : 0;
        c = [0.06 + 0.12 * d, 0.19 + 0.22 * d, 0.34 + 0.22 * d];
        if (wire) c = [0.35, 0.68, 0.82];
      } else {
        const t = Math.min(1, (hv - seaNorm) / Math.max(1e-6, 1 - seaNorm));
        c = rampColor(t);
        const steep = Math.min(1, Math.max(0, (1 - nn[1] - 0.04) * 2.2));
        c = [c[0] + (0.34 - c[0]) * steep * 0.6, c[1] + (0.32 - c[1]) * steep * 0.6, c[2] + (0.31 - c[2]) * steep * 0.6];
        if (wire) c = [0.42, 0.88, 0.72];
      }
      col[idx * 3] = c[0];
      col[idx * 3 + 1] = c[1];
      col[idx * 3 + 2] = c[2];
    }
  }
  let indices;
  if (wire) {
    const edges = [];
    for (let j = 0; j < rows; j++) {
      for (let i = 0; i < cols; i++) {
        const a = j * cols + i;
        if (i + 1 < cols) edges.push(a, a + 1);
        if (j + 1 < rows) edges.push(a, a + cols);
      }
    }
    indices = new Uint16Array(edges);
  } else {
    indices = new Uint16Array((cols - 1) * (rows - 1) * 6);
    let k = 0;
    for (let j = 0; j < rows - 1; j++) {
      for (let i = 0; i < cols - 1; i++) {
        const a = j * cols + i;
        const b = a + 1;
        const c = a + cols;
        const d = c + 1;
        indices[k++] = a; indices[k++] = c; indices[k++] = b;
        indices[k++] = b; indices[k++] = c; indices[k++] = d;
      }
    }
  }
  const vbo = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, vbo);
  gl.bufferData(gl.ARRAY_BUFFER, pos, gl.STATIC_DRAW);
  const nbo = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, nbo);
  gl.bufferData(gl.ARRAY_BUFFER, nrm, gl.STATIC_DRAW);
  const cbo = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, cbo);
  gl.bufferData(gl.ARRAY_BUFFER, col, gl.STATIC_DRAW);
  const ibo = gl.createBuffer();
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, ibo);
  gl.bufferData(gl.ELEMENT_ARRAY_BUFFER, indices, gl.STATIC_DRAW);
  return { vbo, nbo, cbo, ibo, count: indices.length, wire, cols, rows };
}

function disposeMesh(m) {
  const gl = state.gl;
  if (!m || !gl) return;
  for (const key of ["vbo", "nbo", "cbo", "ibo"]) if (m[key]) gl.deleteBuffer(m[key]);
}

function rebuildGeometry() {
  if (!state.gl || !state.height) return;
  const prevSolid = gfx.solid;
  const prevWire = gfx.wire;
  gfx.solid = buildMesh(160, false);
  gfx.wire = buildMesh(96, true);
  disposeMesh(prevSolid);
  disposeMesh(prevWire);
}

function uploadMapTexture() {
  const gl = state.gl;
  if (!gl || !state.mapData) return;
  const { width, height, raster } = state.mapData;
  if (!gfx.mapTex) gfx.mapTex = gl.createTexture();
  gl.bindTexture(gl.TEXTURE_2D, gfx.mapTex);
  gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, true);
  gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, false);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
  gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
  gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, width, height, 0, gl.RGBA, gl.UNSIGNED_BYTE, raster);
  gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, false);
}

function draw() {
  pathsScheduleOverlay();
  const gl = state.gl;
  if (!gl) return;
  fitCanvas();
  gl.viewport(0, 0, canvas.width, canvas.height);
  state.draws++;
  gl.clearColor(0.016, 0.027, 0.04, 1);
  gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
  gl.disable(gl.DEPTH_TEST);
  gl.disable(gl.CULL_FACE);
  // Old mesh buffers may be deleted while an attribute array still points at
  // them; WebGL rejects the draw call until every unused array is disabled.
  for (let i = 0; i < 8; i++) gl.disableVertexAttribArray(i);
  if (!state.ready) return;

  if (state.view === "map") {
    if (!gfx.mapTex || !state.mapData) return;
    gl.useProgram(gfx.mapProg);
    gl.bindBuffer(gl.ARRAY_BUFFER, gfx.quad);
    const stride = 16;
    const aPos = gl.getAttribLocation(gfx.mapProg, "a_pos");
    const aUv = gl.getAttribLocation(gfx.mapProg, "a_uv");
    gl.enableVertexAttribArray(aPos);
    gl.vertexAttribPointer(aPos, 2, gl.FLOAT, false, stride, 0);
    gl.enableVertexAttribArray(aUv);
    gl.vertexAttribPointer(aUv, 2, gl.FLOAT, false, stride, 8);
    const w = canvas.width;
    const h = canvas.height;
    const scale = w >= h ? [h / w, 1] : [1, w / h];
    gl.uniform2f(gl.getUniformLocation(gfx.mapProg, "u_scale"), scale[0], scale[1]);
    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, gfx.mapTex);
    gl.uniform1i(gl.getUniformLocation(gfx.mapProg, "u_tex"), 0);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    return;
  }

  const mesh = state.view === "mesh" ? gfx.wire : gfx.solid;
  if (!mesh) return;
  const { vp } = cameraMatrices();
  gl.enable(gl.DEPTH_TEST);
  gl.useProgram(gfx.terrainProg);
  gl.uniformMatrix4fv(gl.getUniformLocation(gfx.terrainProg, "u_mvp"), false, vp);
  gl.uniform1f(gl.getUniformLocation(gfx.terrainProg, "u_wire"), mesh.wire ? 1 : 0);
  const aPos = gl.getAttribLocation(gfx.terrainProg, "a_pos");
  const aNrm = gl.getAttribLocation(gfx.terrainProg, "a_nrm");
  const aCol = gl.getAttribLocation(gfx.terrainProg, "a_col");
  gl.bindBuffer(gl.ARRAY_BUFFER, mesh.vbo);
  gl.enableVertexAttribArray(aPos);
  gl.vertexAttribPointer(aPos, 3, gl.FLOAT, false, 0, 0);
  gl.bindBuffer(gl.ARRAY_BUFFER, mesh.nbo);
  gl.enableVertexAttribArray(aNrm);
  gl.vertexAttribPointer(aNrm, 3, gl.FLOAT, false, 0, 0);
  gl.bindBuffer(gl.ARRAY_BUFFER, mesh.cbo);
  gl.enableVertexAttribArray(aCol);
  gl.vertexAttribPointer(aCol, 3, gl.FLOAT, false, 0, 0);
  gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, mesh.ibo);
  if (mesh.wire) gl.drawElements(gl.LINES, mesh.count, gl.UNSIGNED_SHORT, 0);
  else gl.drawElements(gl.TRIANGLES, mesh.count, gl.UNSIGNED_SHORT, 0);
}

function readFrameStats() {
  const gl = state.gl;
  if (!gl) return null;
  const w = canvas.width;
  const h = canvas.height;
  const px = new Uint8Array(w * h * 4);
  gl.readPixels(0, 0, w, h, gl.RGBA, gl.UNSIGNED_BYTE, px);
  let sum = 0;
  let bright = 0;
  let warm = 0;
  const step = Math.max(1, Math.floor((w * h) / 20000));
  let count = 0;
  for (let i = 0; i < w * h; i += step) {
    const r = px[i * 4], g = px[i * 4 + 1], b = px[i * 4 + 2];
    const lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    sum += lum;
    count++;
    if (lum > 80) bright++;
    if (r > g + 20 && r > b + 20) warm++;
  }
  return { width: w, height: h, mean: count ? sum / count : 0, bright, warm };
}
function readPixelStats() {
  draw();
  return readFrameStats();
}

// ---------------------------------------------------------------------------
// Pointer interaction: orbit, zoom and brush strokes.
// ---------------------------------------------------------------------------
function sampleHeight(u, v) {
  const W = state.gridW;
  const H = state.gridH;
  const h = state.height;
  if (!h || !W) return 0.5;
  const cu = Math.min(1, Math.max(0, u));
  const cv = Math.min(1, Math.max(0, v));
  const fx = cu * (W - 1);
  const fy = cv * (H - 1);
  const x0 = Math.floor(fx);
  const y0 = Math.floor(fy);
  const x1 = Math.min(W - 1, x0 + 1);
  const y1 = Math.min(H - 1, y0 + 1);
  const tx = fx - x0;
  const ty = fy - y0;
  const a = h[y0 * W + x0] * (1 - tx) + h[y0 * W + x1] * tx;
  const b = h[y1 * W + x0] * (1 - tx) + h[y1 * W + x1] * tx;
  return a * (1 - ty) + b * ty;
}

function unproject(inv, nx, ny, nz) {
  const x = inv[0] * nx + inv[4] * ny + inv[8] * nz + inv[12];
  const y = inv[1] * nx + inv[5] * ny + inv[9] * nz + inv[13];
  const z = inv[2] * nx + inv[6] * ny + inv[10] * nz + inv[14];
  const w = inv[3] * nx + inv[7] * ny + inv[11] * nz + inv[15] || 1;
  return [x / w, y / w, z / w];
}

function pointerToTerrain(ev) {
  const rect = canvas.getBoundingClientRect();
  if (rect.width < 1 || rect.height < 1) return null;
  const px = (ev.clientX - rect.left) / rect.width;
  const py = (ev.clientY - rect.top) / rect.height;
  if (state.view === "map") {
    const w = rect.width;
    const h = rect.height;
    let u, v;
    if (w >= h) {
      const side = h;
      const x0 = (w - side) / 2;
      u = (ev.clientX - rect.left - x0) / side;
      v = (ev.clientY - rect.top) / side;
    } else {
      const side = w;
      const y0 = (h - side) / 2;
      u = (ev.clientX - rect.left) / side;
      v = (ev.clientY - rect.top - y0) / side;
    }
    if (u < 0 || u > 1 || v < 0 || v > 1) return null;
    return { x: u, y: v };
  }
  const { vp } = cameraMatrices();
  const inv = invert4(vp);
  const ndcx = px * 2 - 1;
  const ndcy = 1 - py * 2;
  const p0 = unproject(inv, ndcx, ndcy, -1);
  const p1 = unproject(inv, ndcx, ndcy, 1);
  const dir = normalize3([p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]]);
  if (Math.abs(dir[1]) < 1e-5) return null;
  let t = (0.9 * (sampleHeight(0.5, 0.5) - 0.5) - p0[1]) / dir[1];
  if (t < 0) return null;
  let pt = [0, 0, 0];
  for (let i = 0; i < 5; i++) {
    pt = [p0[0] + dir[0] * t, p0[1] + dir[1] * t, p0[2] + dir[2] * t];
    const u = (pt[0] + 1) / 2;
    const v = (pt[2] + 1) / 2;
    if (u < -0.1 || u > 1.1 || v < -0.1 || v > 1.1) return null;
    const hgt = 0.9 * (sampleHeight(u, v) - 0.5);
    t = (hgt - p0[1]) / dir[1];
  }
  const u = (pt[0] + 1) / 2;
  const v = (pt[2] + 1) / 2;
  if (u < 0 || u > 1 || v < 0 || v > 1) return null;
  return { x: u, y: v };
}

// Screen position (CSS pixels inside the canvas) of a normalized terrain point.
// Used by the river/road path overlay to draw points on the 3D mesh.
function projectTerrainPoint(u, v) {
  const { vp } = cameraMatrices();
  const x = u * 2 - 1;
  const y = 0.9 * (sampleHeight(u, v) - 0.5);
  const z = v * 2 - 1;
  const cx = vp[0] * x + vp[4] * y + vp[8] * z + vp[12];
  const cy = vp[1] * x + vp[5] * y + vp[9] * z + vp[13];
  const cw = vp[3] * x + vp[7] * y + vp[11] * z + vp[15] || 1;
  return {
    x: (cx / cw * 0.5 + 0.5) * canvas.clientWidth,
    y: (1 - (cy / cw * 0.5 + 0.5)) * canvas.clientHeight,
  };
}

canvas.addEventListener("pointerdown", (ev) => {
  if (!state.ready) return;
  canvas.setPointerCapture(ev.pointerId);
  const p = state.pointer;
  p.down = true;
  p.lastX = ev.clientX;
  p.lastY = ev.clientY;
  const weightBrush = state.panel === "materials" && state.materialsCfg.paintBrush && ev.button === 0;
  const brushMode = state.panel === "brush" && ev.button === 0 && !ev.shiftKey;
  if (weightBrush) {
    p.painting = true;
    p.weightBrush = true;
    p.orbiting = false;
    p.lastPaint = 0;
    paintWeightAtEvent(ev);
  } else if (brushMode) {
    p.painting = true;
    p.weightBrush = false;
    p.orbiting = false;
    p.lastPaint = 0;
    paintAtEvent(ev, true);
  } else {
    p.orbiting = true;
    p.painting = false;
  }
});
canvas.addEventListener("pointermove", (ev) => {
  const p = state.pointer;
  if (!p.down) return;
  if (p.painting) {
    const now = performance.now();
    if (now - p.lastPaint >= (p.weightBrush ? 120 : 55)) {
      p.lastPaint = now;
      if (p.weightBrush) paintWeightAtEvent(ev);
      else paintAtEvent(ev, false);
    }
    return;
  }
  if (p.orbiting) {
    const dx = ev.clientX - p.lastX;
    const dy = ev.clientY - p.lastY;
    state.camera.yaw -= dx * 0.008;
    let pitch = state.camera.pitch + dy * 0.006;
    pitch = Math.min(1.45, Math.max(0.1, pitch));
    state.camera.pitch = pitch;
    p.lastX = ev.clientX;
    p.lastY = ev.clientY;
  }
});
function endPointer(ev) {
  const p = state.pointer;
  p.down = false;
  p.painting = false;
  p.weightBrush = false;
  p.orbiting = false;
  try { canvas.releasePointerCapture(ev.pointerId); } catch (e) {}
}
canvas.addEventListener("pointerup", endPointer);
canvas.addEventListener("pointercancel", endPointer);
canvas.addEventListener("contextmenu", (ev) => ev.preventDefault());
canvas.addEventListener("wheel", (ev) => {
  ev.preventDefault();
  const d = state.camera.dist * Math.exp(ev.deltaY * 0.0011);
  state.camera.dist = Math.min(6, Math.max(1.05, d));
}, { passive: false });
canvas.addEventListener("dblclick", () => resetCamera());

function resetCamera() {
  state.camera.yaw = 0.72;
  state.camera.pitch = 0.62;
  state.camera.dist = 2.35;
}

// ---------------------------------------------------------------------------
// Core calls and UI state updates.
// ---------------------------------------------------------------------------
function paintBusy() {
  const el = $("busy-msg");
  if (!state.busyLabel) return;
  const elapsed = `${((performance.now() - state.busyT0) / 1000).toFixed(1)} s elapsed`;
  const p = state.busyProgress;
  let progress = "";
  if (p && p.hydraulic && p.dropletsTotal > 0) {
    const pct = Math.floor((p.dropletsDone / p.dropletsTotal) * 100);
    progress = p.finished
      ? ` · hydraulic ${p.dropletsDone.toLocaleString("en-US")} / ${p.dropletsTotal.toLocaleString("en-US")} droplets (100%)${p.thermalPending ? " · thermal erosion" : ""}`
      : ` · hydraulic ${p.dropletsDone.toLocaleString("en-US")} / ${p.dropletsTotal.toLocaleString("en-US")} droplets (${pct}%)`;
  } else if (p && p.thermalPending && p.finished) {
    progress = " · thermal erosion";
  }
  el.textContent = `${state.busyLabel.replace(/…$/, "")}${progress} · ${elapsed} · running in Web Worker`;
}
function setBusy(text) {
  state.busy = Boolean(text);
  const el = $("busy-msg");
  if (state.busyTimer) { clearInterval(state.busyTimer); state.busyTimer = null; }
  if (text) {
    state.busyLabel = text;
    state.busyT0 = performance.now();
    state.busyProgress = null;
    paintBusy();
    el.hidden = false;
    state.busyTimer = setInterval(paintBusy, 100);
  } else {
    state.busyLabel = "";
    state.busyProgress = null;
    el.hidden = true;
  }
}
function setMessage(text, isError = false) {
  state.message = text;
  state.lastError = isError ? text : "";
  $("banner-text").textContent = text;
  const light = $("banner-dot").parentElement;
  light.classList.toggle("s2-StatusLight--negative", isError);
  light.classList.toggle("s2-StatusLight--positive", !isError);
  $("toast").hidden = true;
}

async function runCore(label, fn, params) {
  setBusy(label + "…");
  await new Promise((r) => setTimeout(r, 20));
  const t0 = performance.now();
  try {
    const stats = await fn(params);
    state.lastMs = performance.now() - t0;
    await applyStats(stats);
    return stats;
  } catch (err) {
    setMessage(String(err.message || err), true);
    return null;
  } finally {
    setBusy(null);
  }
}

async function applyStats(stats) {
  state.editSeq = (state.editSeq || 0) + 1;
  state.stats = stats;
  if (state.aux) {
    const s0 = stats || {};
    if (Number(s0.maskCount || 0) === 0 && !s0.hasSplat && (state.aux.masks.length || state.aux.splat)) {
      state.aux.masks = []; state.aux.active = ""; state.aux.splat = null; state.aux.maskBytes = 0; state.aux.splatBytes = 0; state.aux.lastMessage = ""; state.aux.lastPaint = null;
      state.auxPreview = null;
      state.maskCfg.active = "";
    }
  }
  state.ready = true;
  state.gridW = stats.width;
  state.gridH = stats.height;
  state.height = await state.engine.height();
  await pathsAfterStats(pathsCtx);
  await objectsAfterStats(pathsCtx);
  await sampleMemory();
  rebuildGeometry();
  if (state.view === "map") await refreshMap();
  updateStatus();
  updateReadout();
  draw();
  if (state.ready && !state.graphSyncing) { state.graphSyncing = true; refreshGraph().finally(() => { state.graphSyncing = false; }); }
  if (!state.persist.suppress) schedulePersist();
}

// ---------------------------------------------------------------------------
// Local persistence (IndexedDB): the worker's current terrain and undo/redo
// snapshots are saved separately after edits and restored on load. Slots have
// names; slots 1..3 exist by default and extra named slots can be created. The
// active slot is stored too.
// ---------------------------------------------------------------------------
async function sampleMemory() {
  if (!state.engine || !state.engine.memory) return;
  try {
    const m = await state.engine.memory();
    if (!m) return;
    const mem = state.memory;
    // peakWasmBytes is the whole-session high-water mark; workerPeakWasmBytes
    // is the high-water mark of the current worker only (it starts again at
    // 0 when a worker is recycled).
    mem.workerPeakWasmBytes = Math.max(Number(mem.workerPeakWasmBytes) || 0, Number(m.peakWasmBytes) || 0);
    mem.peakWasmBytes = Math.max(Number(mem.peakWasmBytes) || 0, mem.workerPeakWasmBytes);
    mem.memoryBytes = m.memoryBytes || 0;
    mem.wasmBytes = m.wasmBytes || 0;
  } catch (err) {
    // Memory sampling must never break a run.
  }
}
function mibText(n) { return `${Number((Number(n || 0) / MB).toFixed(1)).toLocaleString("en-US")} MiB`; }
function slotLayers(s) {
  const masks = Array.isArray(s.masks) ? s.masks : [];
  const splat = s.splat && Array.isArray(s.splat.materials) ? s.splat : null;
  const text = [];
  if (masks.length) text.push(`mask${masks.length === 1 ? "" : "s"}: ${masks.map((m) => m.name).join(", ")}`);
  if (splat && splat.materials.length) text.push(`splat: ${splat.materials.join(", ")}`);
  return { masks, splat, text };
}
function slotSummaryText(s) {
  if (!s) return "";
  const label = `${s.name} (slot ${s.slot})`;
  if (s.empty) return `${label}: empty`;
  const grid = s.grid ? `${s.grid[0]}×${s.grid[1]}` : "?";
  const layers = slotLayers(s).text;
  return `${label}: ${Number(s.bytes).toLocaleString("en-US")} bytes · ${grid} · ${s.undo} undo / ${s.redo} redo${layers.length ? " · " + layers.join(" · ") : ""} · ${s.savedAt ? s.savedAt.slice(11, 19) + " UTC" : "saved"}`;
}
function slotLayersHtml(s) {
  if (!s || s.empty) return "";
  const { masks, splat } = slotLayers(s);
  if (!masks.length && !(splat && splat.materials.length)) return `<div class="tw-lib-slot-layers"><span class="tw-lib-no-layers">No mask or splat layers</span></div>`;
  const badges = [];
  for (const m of masks) {
    const mib = Number(m.bytes || 0) ? ` · ${mibText(m.bytes)}` : "";
    badges.push(`<span class="s2-Badge s2-Badge--info tw-slot-layer-mask">mask: ${esc(m.name)}${mib}</span>`);
  }
  if (splat && splat.materials.length) {
    for (const name of splat.materials) {
      badges.push(`<span class="s2-Badge s2-Badge--info tw-slot-layer-splat">splat: ${esc(name)}</span>`);
    }
    if (Number(splat.bytes || 0)) badges.push(`<span class="s2-Badge s2-Badge--notice">splat weights: ${mibText(splat.bytes)} (${splat.planes} planes)</span>`);
  }
  return `<div class="tw-lib-slot-layers">${badges.join("")}</div>`;
}
function renderSlotOptions() {
  const sel = $("persist-slot");
  if (!sel) return;
  const p = state.persist;
  const list = p.slots && p.slots.length
    ? p.slots
    : Array.from({ length: SLOT_COUNT }, (_, i) => ({ slot: i + 1, name: `Slot ${i + 1}`, empty: true }));
  sel.innerHTML = list.map((s) => {
    const grid = s.grid ? `${s.grid[0]}×${s.grid[1]}, ` : "";
    const label = s.empty ? `${s.name} — empty` : `${s.name} — ${grid}${Number(s.bytes).toLocaleString("en-US")} B`;
    return `<option value="${s.slot}"${s.slot === p.slot ? " selected" : ""}>${esc(label)}</option>`;
  }).join("");
}
function syncSlotNameInput() {
  const inp = $("slot-name");
  if (!inp) return;
  if (document.activeElement !== inp) inp.value = state.persist.slotName || "";
}
async function refreshSlots() {
  const p = state.persist;
  if (!p.supported) { p.slots = []; updatePersistUi(); return; }
  try {
    p.slots = await listStoredSessions();
    const lib = await getLibrary();
    state.library.folders = lib.folders || [];
    const f = state.library.filter;
    if (f.folder !== "all" && f.folder !== "unfiled" && !state.library.folders.some((x) => x.id === f.folder)) f.folder = "all";
    const cur = p.slots.find((x) => x.slot === p.slot);
    if (cur) p.slotName = cur.name;
  } catch (err) { /* reported by the save/restore path */ }
  renderSlotOptions();
  syncSlotNameInput();
  updatePersistUi();
}
function updatePersistUi() {
  const p = state.persist;
  const el = $("status-persist");
  const fmt = (n) => Number(n || 0).toLocaleString("en-US");
  let line = "local save —";
  const slotTag = `'${p.slotName || "slot " + p.slot}'`;
  if (!p.supported) line = "local save unavailable";
  else if (p.state === "pending" || p.state === "saving") line = `local save (slot ${slotTag}): ${p.state === "pending" ? "pending…" : "saving…"}`;
  else if (p.state === "saved") line = `local save (slot ${slotTag}): ${fmt(p.bytes)} bytes · ${p.undo} undo / ${p.redo} redo · saved ${p.savedAt.slice(11, 19)} UTC`;
  else if (p.state === "restored") line = `local save (slot ${slotTag}): restored ${fmt(p.bytes)} bytes · ${p.undo} undo / ${p.redo} redo`;
  else if (p.state === "loading") line = `local save (slot ${slotTag}): loading…`;
  else if (p.state === "cleared") line = `local save (slot ${slotTag}): cleared`;
  else if (p.state === "error") line = `local save failed (slot ${slotTag}): ${p.error}`;
  if (el) el.textContent = line;
  // Persistent refusal alert: stays visible in the Local save and Project
  // library panels until a later save succeeds or a different slot is shown.
  const refusalText = p.supported && p.state === "error" && p.error
    ? `Local save refused: ${p.error}`
    : "";
  for (const id of ["persist-refusal", "lib-persist-refusal"]) {
    const box = $(id);
    if (!box) continue;
    box.hidden = !refusalText;
    box.textContent = refusalText;
  }
  const info = $("persist-info");
  if (info) {
    if (!p.supported) info.textContent = "Local save: unavailable (this browser has no IndexedDB).";
    else if (p.state === "error") info.textContent = `Local save failed: ${p.error}`;
    else if (p.state === "saved" || p.state === "restored") {
      const dropped = p.droppedUndo + p.droppedRedo > 0
        ? ` (${p.droppedUndo} oldest undo / ${p.droppedRedo} redo snapshots were dropped when this old record was saved under the earlier 128 MiB cap)`
        : "";
      const parts = p.encoding
        ? `; stored as separate snapshots (${fmt(p.encoding.current)} B current + ${p.encoding.undo.map(fmt).join(", ") || "no"} undo) within the ${SLOT_BUDGET_BYTES >> 20} MiB budget`
        : "";
      const layerText = slotLayers({ masks: p.masks, splat: p.splat }).text;
      info.textContent = `Slot ${slotTag} (IndexedDB): ${fmt(p.bytes)} bytes, ${p.undo} undo and ${p.redo} redo snapshots${layerText.length ? `, ${layerText.join(", ")}` : ""}${dropped}${parts}; ${p.state === "restored" ? "restored on load" : "saved " + p.savedAt.slice(11, 19) + " UTC"}${p.saveMs ? `, last save ${p.saveMs.toFixed(0)} ms` : ""}. Kept in this browser only.`;
    } else if (p.state === "cleared") info.textContent = `Slot ${slotTag}: cleared. The current terrain stays open until reload or the next edit.`;
    else info.textContent = `Slot ${slotTag} (IndexedDB): no saved session yet in this slot.`;
  }
  const slotsEl = $("persist-slots");
  if (slotsEl) {
    slotsEl.textContent = p.supported && p.slots.length
      ? p.slots.map(slotSummaryText).join(" · ")
      : "Slots: —";
  }
  const memEl = $("persist-memory");
  if (memEl) {
    const m = state.memory || {};
    const rc = state.recycle || {};
    memEl.textContent = m.peakWasmBytes
      ? `Wasm memory: ${mibText(m.peakWasmBytes)} peak so far (${m.memoryBytes ? mibText(m.memoryBytes) : "?"} now) · worker ${m.workerIndex || 1}${rc.count ? ` (${rc.count} recycle${rc.count === 1 ? "" : "s"}; this worker peak ${mibText(m.workerPeakWasmBytes)})` : ""}; measured as WebAssembly.Memory.buffer.byteLength after every worker call.`
      : "Wasm memory: —";
  }
  const busy = p.state === "saving" || p.state === "pending" || p.state === "loading";
  for (const id of ["btn-rename-slot", "btn-save-as-slot", "btn-delete-slot"]) {
    const b = $(id);
    if (b) b.disabled = !p.supported || busy;
  }
  for (const id of ["btn-export-session", "btn-import-session"]) {
    const b = $(id);
    if (b) b.disabled = !p.supported;
  }
  const sel = $("persist-slot");
  if (sel && Number(sel.value) !== p.slot) sel.value = String(p.slot);
  syncSlotNameInput();
}

async function initPersist() {
  const p = state.persist;
  if (!p.supported) { updatePersistUi(); return; }
  try { p.slot = await getActiveSlot(); } catch (err) { p.slot = 1; }
  await refreshSlots();
  const cur = p.slots.find((x) => x.slot === p.slot);
  p.slotName = cur ? cur.name : `Slot ${p.slot}`;
}

function schedulePersist(delay = 350) {
  const p = state.persist;
  if (!p.supported || !state.ready || p.suppress) return;
  if (p.timer) clearTimeout(p.timer);
  if (p.state !== "saving") {
    p.state = "pending";
    updatePersistUi();
  }
  p.timer = setTimeout(() => {
    p.timer = null;
    p.chain = p.chain.then(() => persistNow()).catch(() => {});
  }, delay);
}

// Load a stored session record: new records stage the separate snapshots one
// at a time; old records (TSES blobs) still go through tw_session_load.
async function stageRecord(rec) {
  if (rec.legacy) return state.engine.sessionLoad(rec.blob);
  await state.engine.sessionStageBegin();
  try {
    // Hand each snapshot over and drop the page's reference to it as soon as
    // it is staged (the buffer is transferred to the worker), so the page does
    // not keep every part of a large session in memory at once.
    await state.engine.sessionStageTarget("current", 0);
    await state.engine.sessionStagePart(rec.parts.current);
    rec.parts.current = null;
    for (let i = 0; i < rec.parts.undo.length; i++) {
      await state.engine.sessionStageTarget("undo", i);
      await state.engine.sessionStagePart(rec.parts.undo[i]);
      rec.parts.undo[i] = null;
    }
    for (let i = 0; i < rec.parts.redo.length; i++) {
      await state.engine.sessionStageTarget("redo", i);
      await state.engine.sessionStagePart(rec.parts.redo[i]);
      rec.parts.redo[i] = null;
    }
    return await state.engine.sessionCommit();
  } catch (err) {
    try { await state.engine.sessionStageBegin(); } catch (e) {}
    throw err;
  }
}

async function persistNow() {
  const p = state.persist;
  if (!p.supported || !state.ready) return;
  if (state.busy) {
    // Do not snapshot while erosion is mid-run; try again when it ends.
    schedulePersist(500);
    return;
  }
  const slot = p.slot;
  p.state = "saving";
  updatePersistUi();
  const t0 = performance.now();
  try {
    const plan = await state.engine.sessionPlan();
    if (!plan || !plan.fits) {
      const need = `${Number((Number(plan ? plan.totalBytes : 0) / MB).toFixed(1)).toLocaleString("en-US")} MiB`;
      const why = plan && plan.memoryRefused
        ? `with masks/splat held, the ${need} working copy takes the browser past the 1,024 MiB resident memory budget at this grid; export .terrane or use a smaller grid`
        : `above the ${SLOT_BUDGET_BYTES >> 20} MiB per-slot budget`;
      throw new Error(`local save refused before encoding: ${need} needed for ${plan ? plan.undo : 0} undo and ${plan ? plan.redo : 0} redo snapshots, ${why}; nothing was written and the last saved session in this slot is kept`);
    }
    const seq0 = state.editSeq;
    const lens = { current: 0, undo: [], redo: [] };
    let fetchMs = 0;
    const stale = () => {
      const err = new Error("session changed while it was being stored");
      err.stale = true;
      return err;
    };
    const fetchPart = async (kind, index) => {
      if (state.editSeq !== seq0) throw stale();
      const tf = performance.now();
      const blob = await state.engine.sessionPart(kind, index);
      fetchMs += performance.now() - tf;
      if (state.editSeq !== seq0) throw stale();
      if (kind === "current") lens.current = blob.byteLength;
      else lens[kind][index] = blob.byteLength;
      return blob;
    };
    let saved;
    try {
      // One snapshot at a time: each blob is stored in its own transaction
      // under a new generation, then the slot's metadata switches to it.
      saved = await saveStoredParts(slot, {
        grid: plan.grid,
        undoLimit: state.stats ? state.stats.undoLimit : null,
        budgetBytes: plan.budgetBytes,
        masks: Array.isArray(plan.masks) ? plan.masks : [],
        splat: plan.splat || null,
      }, fetchPart, { undoCount: plan.undo, redoCount: plan.redo, canCommit: () => state.editSeq === seq0 });
    } catch (err) {
      if (err && err.stale) {
        // Another edit landed while the snapshots were being written. The
        // staged generation was removed and the previous save is intact; try
        // again once the edits settle.
        p.state = "pending";
        updatePersistUi();
        if (!p.timer) {
          p.timer = setTimeout(() => {
            p.timer = null;
            p.chain = p.chain.then(() => persistNow()).catch(() => {});
          }, 400);
        }
        return;
      }
      throw err;
    }
    const ms = performance.now() - t0;
    await sampleMemory();
    if (p.slot === slot) {
      p.bytes = saved.bytes;
      p.saveMs = fetchMs;
      p.idbMs = Math.max(0, ms - fetchMs);
      p.saves++;
      p.undo = lens.undo.length;
      p.redo = lens.redo.length;
      p.droppedUndo = 0;
      p.droppedRedo = 0;
      p.grid = plan.grid || null;
      p.masks = Array.isArray(plan.masks) ? plan.masks : [];
      p.splat = plan.splat || null;
      p.savedAt = saved.savedAt;
      p.error = "";
      p.encoding = { current: lens.current, undo: lens.undo.slice(), redo: lens.redo.slice() };
    }
    // Refresh the slot list before marking the save complete, so a reader of
    // status() never sees "saved" with a stale slots summary.
    await refreshSlots();
    if (p.slot === slot) {
      p.state = "saved";
      updatePersistUi();
    }
  } catch (err) {
    if (p.slot === slot) {
      p.state = "error";
      p.error = String((err && err.message) || err);
      setMessage(`Local save failed: ${p.error}`, true);
    }
  }
  updatePersistUi();
}

async function restoreLocalSession() {
  const p = state.persist;
  if (!p.supported) {
    p.state = "unsupported";
    updatePersistUi();
    return null;
  }
  let rec = null;
  try {
    rec = await loadStoredSession(p.slot);
  } catch (err) {
    p.state = "error";
    p.error = String((err && err.message) || err);
    updatePersistUi();
    return { error: p.error };
  }
  if (!rec) {
    updatePersistUi();
    return null;
  }
  try {
    p.suppress = true;
    const t0 = performance.now();
    const encoding = rec.parts
      ? { current: rec.parts.current.byteLength, undo: rec.parts.undo.map((b) => b.byteLength), redo: rec.parts.redo.map((b) => b.byteLength) }
      : null;
    const stats = await stageRecord(rec);
    await applyStats(stats);
    await sampleMemory();
    p.restoreMs = performance.now() - t0;
    p.suppress = false;
    state.lastMs = 0;
    p.state = "restored";
    p.bytes = rec.bytes;
    p.savedAt = rec.savedAt || "";
    p.undo = stats.restored ? stats.restored.undo : stats.undo;
    p.redo = stats.restored ? stats.restored.redo : stats.redo;
    p.droppedUndo = stats.restored ? stats.restored.droppedUndo : 0;
    p.droppedRedo = stats.restored ? stats.restored.droppedRedo : 0;
    p.grid = [stats.width, stats.height];
    p.error = "";
    p.encoding = encoding;
    const cur = p.slots.find((x) => x.slot === p.slot);
    if (cur) p.slotName = cur.name;
    updatePersistUi();
    return stats;
  } catch (err) {
    p.suppress = false;
    const msg = String((err && err.message) || err);
    p.state = "error";
    p.error = msg;
    // A record the core rejects would fail every load; remove it and say so.
    try { await deleteSlot(p.slot); } catch (e) {}
    refreshSlots();
    return { error: msg };
  }
}

// Load one slot into the page (empty slots leave the current terrain and are
// saved there when `saveIfEmpty` is true).
async function applySlot(slot, opts = {}) {
  await waitIdle();
  const p = state.persist;
  p.suppress = true;
  p.slot = slot;
  p.state = "loading";
  updatePersistUi();
  let rec = null;
  let error = "";
  try { rec = await loadStoredSession(slot); } catch (err) { error = String((err && err.message) || err); }
  if (!rec || error) {
    p.suppress = false;
    p.state = "idle";
    p.bytes = 0;
    p.undo = 0;
    p.redo = 0;
    p.droppedUndo = 0;
    p.droppedRedo = 0;
    p.grid = null;
    p.savedAt = "";
    p.encoding = null;
    p.timer = null;
    try { await setActiveSlot(slot); } catch (err) {}
    await refreshSlots();
    if (error) {
      p.state = "error";
      p.error = error;
      setMessage(`Could not read slot '${p.slotName}': ${error}`, true);
    } else if (opts.saveIfEmpty) {
      setMessage(`Slot '${p.slotName}' is empty (was '${opts.prevName || "slot " + (opts.prev || 0)}'); the current terrain will be saved there`);
      // Save the current terrain into the empty slot.
      p.chain = p.chain.then(() => persistNow()).catch(() => {});
    } else {
      setMessage(`Slot '${p.slotName}' is empty`);
    }
    updatePersistUi();
    return { slot, restored: false, empty: true, error };
  }
  try {
    const t0 = performance.now();
    const encoding = rec.parts
      ? { current: rec.parts.current.byteLength, undo: rec.parts.undo.map((b) => b.byteLength), redo: rec.parts.redo.map((b) => b.byteLength) }
      : null;
    const stats = await stageRecord(rec);
    await applyStats(stats);
    await sampleMemory();
    p.restoreMs = performance.now() - t0;
    p.suppress = false;
    state.lastMs = 0;
    p.state = "restored";
    p.bytes = rec.bytes;
    p.savedAt = rec.savedAt || "";
    p.undo = stats.restored ? stats.restored.undo : stats.undo;
    p.redo = stats.restored ? stats.restored.redo : stats.redo;
    p.droppedUndo = stats.restored ? stats.restored.droppedUndo : 0;
    p.droppedRedo = stats.restored ? stats.restored.droppedRedo : 0;
    p.grid = [stats.width, stats.height];
    p.error = "";
    p.encoding = encoding;
    try { await setActiveSlot(slot); } catch (err) {}
    await refreshSlots();
    setMessage(`Loaded slot '${p.slotName}': ${stats.width}×${stats.height}, ${p.undo} undo / ${p.redo} redo (${rec.bytes.toLocaleString("en-US")} bytes) in ${p.restoreMs.toFixed(0)} ms`);
    return { slot, restored: true };
  } catch (err) {
    p.suppress = false;
    const msg = String((err && err.message) || err);
    // Keep the current terrain; the bad slot record is left untouched so the
    // user can clear or overwrite it deliberately.
    p.state = "error";
    p.error = msg;
    updatePersistUi();
    setMessage(`Slot '${p.slotName}' could not be restored: ${msg}`, true);
    return { slot, restored: false, error: msg };
  }
}

async function switchSlot(slot) {
  const p = state.persist;
  if (!p.supported || !validSlot(slot)) return null;
  if (slot === p.slot) return p.slot;
  // Flush a pending save into the old slot before switching so no edit is lost.
  if (p.timer) {
    clearTimeout(p.timer);
    p.timer = null;
    if (!state.busy) { try { await p.chain; await persistNow(); } catch (err) {} }
  } else {
    try { await p.chain; } catch (err) {}
  }
  const prev = p.slot;
  const prevName = p.slotName;
  return applySlot(slot, { saveIfEmpty: true, prev, prevName });
}

async function renameActiveSlot() {
  const p = state.persist;
  if (!p.supported) return null;
  const inp = $("slot-name");
  try {
    const res = await renameSlot(p.slot, inp ? inp.value : "");
    p.slotName = res.name;
    if (inp) inp.value = res.name;
    await refreshSlots();
    setMessage(`Slot ${p.slot} renamed to '${res.name}'`);
    return res;
  } catch (err) {
    const msg = String((err && err.message) || err);
    setMessage(`Rename failed: ${msg}`, true);
    return null;
  }
}

async function saveAsNewSlot() {
  const p = state.persist;
  if (!p.supported || !state.ready) return null;
  const inp = $("slot-name");
  try {
    const created = await createSlot(inp ? inp.value : "");
    // Flush the current terrain into the old slot first so no edit is lost.
    if (p.timer) { clearTimeout(p.timer); p.timer = null; }
    try { await p.chain; if (state.ready && !state.busy) await persistNow(); } catch (e) {}
    p.slot = created.slot;
    p.slotName = created.name;
    try { await setActiveSlot(p.slot); } catch (e) {}
    p.state = "saving";
    updatePersistUi();
    await persistNow();
    await refreshSlots();
    updatePersistUi();
    setMessage(`Saved current terrain as new slot '${created.name}' (slot ${created.slot})`);
    return created;
  } catch (err) {
    const msg = String((err && err.message) || err);
    setMessage(`New slot failed: ${msg}`, true);
    return null;
  }
}

async function deleteActiveSlot() {
  const p = state.persist;
  if (!p.supported) return null;
  const slot = p.slot;
  const name = p.slotName;
  if (p.timer) { clearTimeout(p.timer); p.timer = null; }
  try {
    await p.chain;
    const res = await deleteSlot(slot);
    p.state = "cleared";
    p.bytes = 0;
    p.undo = 0;
    p.redo = 0;
    p.droppedUndo = 0;
    p.droppedRedo = 0;
    p.savedAt = "";
    p.error = "";
    p.encoding = null;
    p.grid = null;
    await refreshSlots();
    if (res.removed) {
      setMessage(`Slot '${name}' deleted`);
      const nextSlot = (p.slots.find((s) => !s.empty) || p.slots.find((s) => s.slot === 1) || { slot: 1 }).slot;
      return await applySlot(nextSlot, { saveIfEmpty: false });
    }
    setMessage(`Slot '${name}' cleared; the terrain stays open until reload`);
    updatePersistUi();
    return { slot, cleared: true };
  } catch (err) {
    p.state = "error";
    p.error = String((err && err.message) || err);
    setMessage(`Could not delete the slot: ${p.error}`, true);
    updatePersistUi();
    return null;
  }
}

// ---------------------------------------------------------------------------
// Worker recycle.
//
// The wasm linear memory of a Web Worker only grows. After a large session
// export or import the worker's linear memory stays at its high-water mark for
// the rest of the page's life, so every later operation pays for it. When a
// large operation finishes and the engine is idle, the page drops the worker,
// starts a new one (fresh wasm linear memory) and re-imports the current
// terrain and undo/redo stacks through the same part-based path as .tses
// import (tw_session_plan / tw_session_part / sessionStagePart /
// sessionCommit). After an export the parts already fetched for the file are
// reused, so no snapshot is encoded twice; for an import they are encoded
// again by the old worker first. The current slot record, undo/redo counts and
// page state survive. The page reports the whole-session peak and the current
// worker's peak separately.
// ---------------------------------------------------------------------------
async function waitIdle() {
  while (state.busy) await new Promise((r) => setTimeout(r, 30));
}

async function stagePartsInto(engine, parts) {
  await engine.sessionStageBegin();
  try {
    await engine.sessionStageTarget("current", 0);
    await engine.sessionStagePart(parts.current);
    parts.current = null;
    for (let i = 0; i < parts.undo.length; i++) {
      await engine.sessionStageTarget("undo", i);
      await engine.sessionStagePart(parts.undo[i]);
      parts.undo[i] = null;
    }
    for (let i = 0; i < parts.redo.length; i++) {
      await engine.sessionStageTarget("redo", i);
      await engine.sessionStagePart(parts.redo[i]);
      parts.redo[i] = null;
    }
    return await engine.sessionCommit();
  } catch (err) {
    try { await engine.sessionStageBegin(); } catch (e) {}
    throw err;
  }
}

async function recycleEngine(reason = "manual", prefetched = null) {
  if (!state.engine) return null;
  if (state.busy || state.persist.state === "loading" || state.persist.state === "saving") {
    // Only recycle when the engine is idle; try again shortly.
    scheduleRecycle(reason, 50, prefetched);
    return null;
  }
  const p = state.persist;
  if (p.timer) {
    // Flush a pending autosave before the worker is replaced so no edit is lost.
    clearTimeout(p.timer);
    p.timer = null;
    if (!state.busy) { try { await persistNow(); } catch (err) {} }
  }
  try { await p.chain; } catch (err) {}
  if (state.busy || !state.engine || p.state === "loading" || p.state === "saving") {
    scheduleRecycle(reason, 50, prefetched);
    return null;
  }
  setBusy("Recycling worker…");
  const t0 = performance.now();
  const old = state.engine;
  const seq0 = state.editSeq;
  let encodeMs = 0;
  let parts = null;
  try {
    const mBefore = await old.memory().catch(() => null);
    const before = {
      memoryBytes: mBefore ? mBefore.memoryBytes : 0,
      workerPeakWasmBytes: mBefore ? mBefore.peakWasmBytes : 0,
    };
    if (prefetched && prefetched.seq === seq0) {
      parts = prefetched.parts;
      encodeMs = prefetched.encodeMs || 0;
    } else {
      // Encode the current session part by part in the old worker.
      const plan = await old.sessionPlan();
      if (!plan || !plan.fits) {
        state.recycle.lastError = "session is over the 512 MiB budget; worker kept";
        state.recycle.last = { reason, ok: false, skipped: true, error: state.recycle.lastError };
        return { ok: false, skipped: true, reason: state.recycle.lastError };
      }
      const tEnc = performance.now();
      parts = { current: null, undo: [], redo: [] };
      parts.current = await old.sessionPart("current", 0);
      for (let i = 0; i < plan.undo; i++) parts.undo.push(await old.sessionPart("undo", i));
      for (let i = 0; i < plan.redo; i++) parts.redo.push(await old.sessionPart("redo", i));
      encodeMs = performance.now() - tEnc;
      if (state.editSeq !== seq0) throw new Error("terrain changed while it was being prepared for the new worker");
    }
    const tStage = performance.now();
    old.terminate();
    state.memory.workerPeakWasmBytes = 0;
    state.memory.workerIndex = (state.memory.workerIndex || 1) + 1;
    const next = await createEngine();
    state.engine = next;
    const stats = await stagePartsInto(next, parts);
    parts = null;
    p.suppress = true;
    await applyStats(stats);
    p.suppress = false;
    const mAfter = await next.memory().catch(() => null);
    const after = {
      memoryBytes: mAfter ? mAfter.memoryBytes : 0,
      workerPeakWasmBytes: mAfter ? mAfter.peakWasmBytes : 0,
    };
    const ms = performance.now() - t0;
    const rec = {
      reason, ok: true, ms: Number(ms.toFixed(1)), encodeMs: Number(encodeMs.toFixed(1)), stageMs: Number((performance.now() - tStage).toFixed(1)),
      grid: [stats.width, stats.height],
      undo: stats.restored ? stats.restored.undo : stats.undo,
      redo: stats.restored ? stats.restored.redo : stats.redo,
      before, after, workerIndex: state.memory.workerIndex,
    };
    state.recycle.count++;
    state.recycle.last = rec;
    state.recycle.lastError = "";
    updatePersistUi();
    return rec;
  } catch (err) {
    p.suppress = false;
    state.recycle.lastError = String((err && err.message) || err);
    throw err;
  } finally {
    setBusy(null);
  }
}

function scheduleRecycle(reason, delay = 0, prefetched = null) {
  const r = state.recycle;
  if (r.timer) clearTimeout(r.timer);
  r.timer = setTimeout(() => {
    r.timer = null;
    r.chain = r.chain.then(() => recycleEngine(reason, prefetched)).catch((err) => {
      r.lastError = String((err && err.message) || err);
    });
  }, delay);
  return r.chain;
}

async function exportSession() {
  const p = state.persist;
  if (!state.ready) { setMessage("Generate terrain first", true); return null; }
  await waitIdle();
  try {
    if (p.timer) { clearTimeout(p.timer); p.timer = null; }
    const t0 = performance.now();
    setBusy("Pricing session export…");
    await new Promise((r) => setTimeout(r, 20));
    // Price first, against the same 512 MiB budget as the local slots. Over
    // budget is refused here, before any snapshot is encoded.
    const plan = await state.engine.sessionPlan();
    if (!plan || !plan.fits) {
      const need = `${Number((Number(plan ? plan.totalBytes : 0) / MB).toFixed(1)).toLocaleString("en-US")} MiB`;
      const err = `Session export refused before encoding: ${need} needed for ${plan ? plan.undo : 0} undo and ${plan ? plan.redo : 0} redo snapshots, above the ${SLOT_BUDGET_BYTES >> 20} MiB .tses export budget; nothing was downloaded`;
      setMessage(err, true);
      return { ok: false, refused: true, error: err };
    }
    setBusy("Encoding session file part by part…");
    await new Promise((r) => setTimeout(r, 20));
    const seq0 = state.editSeq;
    const lens = { current: 0, undo: [], redo: [] };
    const parts = [];
    let encodeMs = 0;
    const fetchPart = async (kind, index) => {
      const tf = performance.now();
      const blob = await state.engine.sessionPart(kind, index);
      encodeMs += performance.now() - tf;
      if (state.editSeq !== seq0) throw new Error("session changed while it was being exported; try again");
      if (kind === "current") lens.current = blob.byteLength;
      else lens[kind][index] = blob.byteLength;
      parts.push(blob);
    };
    // One snapshot at a time, like the local slot store: no combined copy in
    // the worker. The file is a version 3 container: prefix + JSON header
    // listing the part byte lengths, then current, undo[0..], redo[0..].
    await fetchPart("current", 0);
    for (let i = 0; i < plan.undo; i++) await fetchPart("undo", i);
    for (let i = 0; i < plan.redo; i++) await fetchPart("redo", i);
    // The exported .tses carries the slot's name, folder name and tags as an
    // additive header field. It stays browser-local like the rest of the file.
    const lib = await getLibrary();
    const entry = lib.slots[String(p.slot)] || { folder: null, tags: [] };
    const folder = entry.folder ? ((lib.folders.find((f) => f.id === entry.folder) || {}).name || null) : null;
    const slotRec = (p.slots || []).find((x) => x.slot === p.slot);
    const slotLibrary = {
      name: p.slotName || (slotRec ? slotRec.name : `Slot ${p.slot}`),
      folder,
      tags: Array.isArray(entry.tags) ? entry.tags.slice() : [],
    };
    const header = await state.engine.sessionHeader({ current: lens.current, undo: lens.undo, redo: lens.redo, library: slotLibrary });
    const total = header.byteLength + lens.current + lens.undo.reduce((a, b) => a + b, 0) + lens.redo.reduce((a, b) => a + b, 0);
    const grid = `${plan.grid[0]}x${plan.grid[1]}`;
    const name = `terrane-session-slot${p.slot}-${grid}.tses`;
    recordExportResident(total);
    download(name, new Blob([header, ...parts], { type: "application/octet-stream" }));
    const ms = performance.now() - t0;
    await sampleMemory();
    setMessage(`Session exported: ${name}, ${total.toLocaleString("en-US")} bytes (${lens.undo.length + lens.redo.length} undo/redo snapshots, part-based TSES v3, slot '${slotLibrary.name}'${slotLibrary.folder ? ` in folder '${slotLibrary.folder}'` : ""} with ${slotLibrary.tags.length} tag${slotLibrary.tags.length === 1 ? "" : "s"}) in ${ms.toFixed(0)} ms`);
    // The worker usually sits at its highest linear-memory mark after an
    // export. Recycle it once the page is idle, reusing the parts already
    // fetched for the file so no snapshot is encoded twice.
    scheduleRecycle("export", 50, {
      seq: seq0,
      encodeMs,
      parts: { current: parts[0], undo: parts.slice(1, 1 + plan.undo), redo: parts.slice(1 + plan.undo) },
    });
    return { name, bytes: total, encodingMs: encodeMs, headerBytes: header.byteLength, partBytes: lens, undo: lens.undo.length, redo: lens.redo.length };
  } catch (err) {
    setMessage(`Session export failed: ${err.message || err}`, true);
    return null;
  } finally {
    setBusy(null);
  }
}

// Apply the slot name, folder and tags carried in a .tses header to the slot
// that received the import. Missing folders are created; invalid or clashing
// values are skipped with a note so the terrain import still succeeds.
async function applyImportedLibrary(slot, library) {
  const notes = [];
  const name = typeof library.name === "string" ? library.name.trim() : "";
  if (name) {
    const cur = (state.persist.slots || []).find((x) => x.slot === slot);
    if (!cur || cur.name !== name) {
      try {
        const res = await renameSlot(slot, name);
        if (slot === state.persist.slot) state.persist.slotName = res.name;
        notes.push(`slot name '${res.name}'`);
      } catch (err) {
        notes.push(`slot name kept (${String(err.message || err)})`);
      }
    } else {
      notes.push(`slot name '${name}'`);
    }
  }
  const rawFolder = library.folder == null ? null : String(library.folder).trim();
  let folderId = null;
  if (rawFolder) {
    try {
      const lib = await getLibrary();
      const found = lib.folders.find((f) => f.name.toLowerCase() === rawFolder.toLowerCase());
      if (found) folderId = found.id;
      else {
        const created = await createFolder(rawFolder);
        folderId = created.id;
      }
      await moveSlotToFolder(slot, folderId);
      notes.push(`folder '${rawFolder}'`);
    } catch (err) {
      notes.push(`folder skipped (${String(err.message || err)})`);
    }
  } else {
    try {
      await moveSlotToFolder(slot, null);
      notes.push("folder Unfiled");
    } catch (err) { /* slot stays in its folder */ }
  }
  if (Array.isArray(library.tags)) {
    const tags = normalizeTags(library.tags);
    try {
      await setSlotTags(slot, tags);
      notes.push(`${tags.length} tag${tags.length === 1 ? "" : "s"}`);
    } catch (err) {
      notes.push(`tags skipped (${String(err.message || err)})`);
    }
  }
  return notes.length ? `; library restored: ${notes.join(", ")}` : "";
}

async function importSession(file) {
  const p = state.persist;
  if (!p.supported) { setMessage("Session import needs IndexedDB", true); return null; }
  // A previous import may have scheduled a worker recycle. Cancel a pending
  // timer and wait for a running recycle so it cannot replace the worker or
  // overwrite the status while this import validates the picked file.
  const rec = state.recycle;
  if (rec.timer) { clearTimeout(rec.timer); rec.timer = null; }
  try { await rec.chain; } catch (err) {}
  await waitIdle();
  setBusy("Importing session…");
  await new Promise((r) => setTimeout(r, 20));
  try {
    const t0 = performance.now();
    let stats;
    let format = "single";
    let library = null;
    const byteLen = file.size;
    if (byteLen < 12) throw new Error("saved session is not a Terrane session blob");
    const pre = new Uint8Array(await file.slice(0, 12).arrayBuffer());
    if (String.fromCharCode(pre[0], pre[1], pre[2], pre[3]) !== "TSES") throw new Error("saved session is not a Terrane session blob");
    const view = new DataView(pre.buffer, pre.byteOffset, 12);
    const version = view.getUint32(4, true);
    if (version === 1) {
      // Old single-blob file: validated and restored by tw_session_load.
      if (byteLen > SINGLE_BLOB_CAP_BYTES) throw new Error(`saved session is ${byteLen.toLocaleString("en-US")} bytes, above the 128 MiB .tses session blob cap`);
      // The version 1 blob carries the same JSON header at offset 12; use its
      // grid for the resident guard, and fall back to the 128 MiB cap alone.
      const hlen = view.getUint32(8, true);
      if (hlen > 0 && 12 + hlen <= byteLen && hlen <= 65536) {
        try {
          const h = JSON.parse(new TextDecoder().decode(new Uint8Array(await file.slice(12, 12 + hlen).arrayBuffer())));
          const g = h && Array.isArray(h.grid) ? Number(h.grid[0]) : 0;
          if (g > 0) {
            const guard = residentImportGuard(g);
            if (guard) throw new Error(guard);
          }
        } catch (e) {
          if (/^Import refused/.test(String(e.message || e))) throw e;
        }
      }
      const bytes = new Uint8Array(await file.arrayBuffer());
      stats = await state.engine.sessionLoad(bytes);
    } else if (version === 2 || version === 3) {
      // Part-based container: prefix + JSON header + snapshot parts. Check
      // the header and the budget before reading any snapshot part, then
      // stage each part in the worker one at a time.
      format = "parts";
      const headerLen = view.getUint32(8, true);
      if (!headerLen || 12 + headerLen > byteLen) throw new Error("saved session header is truncated");
      const headerBytes = new Uint8Array(await file.slice(12, 12 + headerLen).arrayBuffer());
      let header;
      try { header = JSON.parse(new TextDecoder().decode(headerBytes)); } catch (e) { throw new Error(`saved session header is invalid: ${e.message}`); }
      if (!header || typeof header !== "object" || Array.isArray(header)) throw new Error("saved session header is invalid");
      if (header.version !== version) throw new Error("saved session header version does not match the file");
      if (header.library !== undefined) {
        if (!header.library || typeof header.library !== "object" || Array.isArray(header.library)) throw new Error("saved session header library metadata is invalid");
      }
      library = header.library || null;
      const lensOf = (key) => {
        const arr = header[key];
        if (!Array.isArray(arr)) throw new Error(`saved session header has no '${key}' list`);
        return arr.map((n) => {
          if (!Number.isInteger(n) || n <= 0) throw new Error(`saved session '${key}' length is not a valid byte count`);
          return n;
        });
      };
      const currentLen = header.current;
      if (!Number.isInteger(currentLen) || currentLen <= 0) throw new Error("saved session header has no current snapshot");
      const undoLens = lensOf("undo");
      const redoLens = lensOf("redo");
      if (undoLens.length > MAX_UNDO_STEPS || redoLens.length > MAX_UNDO_STEPS) throw new Error("saved session has more undo steps than the browser limit");
      if ((header.droppedUndo || 0) !== 0 || (header.droppedRedo || 0) !== 0) throw new Error("saved session is marked as having dropped snapshots; refusing it");
      // Resident guard: the import holds current + undo + redo snapshots plus
      // the session copy; the last export buffer is still resident too.
      const g = Array.isArray(header.grid) ? Number(header.grid[0]) : 0;
      if (g > 0) {
        const guard = residentImportGuard(g, undoLens.length + redoLens.length);
        if (guard) throw new Error(guard);
      }
      const total = currentLen + undoLens.reduce((a, b) => a + b, 0) + redoLens.reduce((a, b) => a + b, 0);
      const full = 12 + headerLen + total;
      if (full > SLOT_BUDGET_BYTES) throw new Error(`saved session needs ${full.toLocaleString("en-US")} bytes, above the ${SLOT_BUDGET_BYTES >> 20} MiB .tses export budget; nothing was loaded`);
      if (full > byteLen) throw new Error("saved session file is truncated: the header lists more snapshot bytes than the file holds");
      if (full < byteLen) throw new Error("saved session has trailing bytes");
      if (header.bytes !== undefined && header.bytes !== byteLen) throw new Error(`saved session header says ${header.bytes} bytes but the file is ${byteLen} bytes`);
      let off = 12 + headerLen;
      const stageOne = async (kind, index, len) => {
        let part = new Uint8Array(await file.slice(off, off + len).arrayBuffer());
        if (part.byteLength !== len) throw new Error(`saved session ${kind}[${index}] snapshot is truncated`);
        off += len;
        await state.engine.sessionStageTarget(kind, index);
        try {
          // The buffer is transferred to the worker and then released, so a
          // large file is never held in full on the page or in the worker JS.
          await state.engine.sessionStagePart(part);
        } finally {
          part = null;
        }
      };
      await state.engine.sessionStageBegin();
      await stageOne("current", 0, currentLen);
      for (let i = 0; i < undoLens.length; i++) await stageOne("undo", i, undoLens[i]);
      for (let i = 0; i < redoLens.length; i++) await stageOne("redo", i, redoLens[i]);
      stats = await state.engine.sessionCommit();
    } else {
      throw new Error(`unsupported session version ${version}`);
    }
    p.suppress = true;
    await applyStats(stats);
    await sampleMemory();
    p.suppress = false;
    state.lastMs = 0;
    p.state = "restored";
    p.bytes = byteLen;
    p.savedAt = "";
    p.undo = stats.restored ? stats.restored.undo : stats.undo;
    p.redo = stats.restored ? stats.restored.redo : stats.redo;
    p.droppedUndo = stats.restored ? stats.restored.droppedUndo : 0;
    p.droppedRedo = stats.restored ? stats.restored.droppedRedo : 0;
    p.grid = [stats.width, stats.height];
    p.error = "";
    const ms = performance.now() - t0;
    // Save the imported terrain into the active slot so a reload keeps it.
    setBusy(null);
    await persistNow();
    let libNote = "";
    if (library && format === "parts") {
      libNote = await applyImportedLibrary(p.slot, library);
      await refreshSlots();
      if (state.panel === "library") renderLibraryPanel();
    }
    setMessage(`Session ${file.name} imported: ${stats.width}×${stats.height}, ${p.undo} undo / ${p.redo} redo (${byteLen.toLocaleString("en-US")} bytes, ${format === "parts" ? "part-based TSES v3" : "old single-blob TSES v1"}) in ${ms.toFixed(0)} ms${libNote}`);
    // A large import raises the worker's linear memory. Recycle it once the
    // imported state is saved and the page is idle; the old worker encodes the
    // parts again for the new worker.
    scheduleRecycle("import", 50);
    return { ok: true, width: stats.width, height: stats.height, undo: p.undo, redo: p.redo, bytes: byteLen, format, loadMs: ms };
  } catch (err) {
    p.suppress = false;
    // Invalid files leave the current terrain and slot untouched; drop any
    // staged snapshots so their memory is released.
    try { await state.engine.sessionStageBegin(); } catch (e) {}
    const msg = String((err && err.message) || err);
    setMessage(`Session import failed: ${msg}`, true);
    return { ok: false, error: msg };
  } finally {
    await refreshSlots();
    setBusy(null);
  }
}

function updateReadout() {
  const s = state.stats;
  if (!s) return;
  $("stat-cells").textContent = Number(s.cells).toLocaleString("en-US");
  $("stat-min").textContent = Number(s.min).toFixed(3);
  $("stat-max").textContent = Number(s.max).toFixed(3);
  $("stat-mean").textContent = Number(s.mean).toFixed(3);
  $("stat-step").textContent = state.lastMs ? state.lastMs.toFixed(0) : "–";
  const noUndo = !(s.undo > 0);
  const noRedo = !(s.redo > 0);
  for (const id of ["btn-undo", "tb-undo", "act-undo"]) { const b = $(id); if (b) b.disabled = noUndo; }
  for (const id of ["btn-redo", "tb-redo", "act-redo"]) { const b = $(id); if (b) b.disabled = noRedo; }
  updateLayerCards();
  drawGraph();
}

function updateStatus() {
  const s = state.stats;
  const ver = state.engine ? state.engine.version : "?";
  $("status-solver").innerHTML = `Terrane core <b>${esc(ver)}</b> (wasm32)`;
  if (s) {
    $("status-grid").innerHTML = `grid <b>${s.width}×${s.height}</b> (${Number(s.cells).toLocaleString("en-US")} cells)`;
    $("status-backend").innerHTML = `renderer <b>${esc(state.backend)}</b>`;
    const res = state.lastExportBytes ? ` · last export buffer ${mibOf(state.lastExportBytes)} resident` : "";
    $("status-limits").innerHTML = `limits: grid 64–4096 (8192 refused by the 1,024 MiB resident plan; the last export buffer counts toward it${res}) · hydraulic + thermal erosion only (hydraulic waves report real progress) · core calls run in a Web Worker · undo ${s.undoLimit} steps · named local save slots in IndexedDB (512 MiB budget each, separate snapshots) with folders and tags + part-based .tses export/import (v3 header keeps slot name, folder and tags; 512 MiB budget; reads old v1/v2 files) · rivers, roads and pads with carved masks and pad flattening · mesh objects with CSG · masks and splat maps · material layers with core weights · node graph editing and evaluation (shared core)`;
  } else {
    $("status-grid").textContent = "grid —";
    $("status-backend").innerHTML = `renderer <b>${esc(state.backend)}</b>`;
    $("status-limits").textContent = "limits: grid 64–4096 · hydraulic + thermal erosion only · core calls run in a Web Worker";
  }
  if ($("project-name")) $("project-name").textContent = state.gen.name || "Terrane";
  updateLayerCards();
  drawGraph();
  updatePersistUi();
}

function esc(text) {
  return String(text).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
}

function currentGenParams() {
  const g = state.gen;
  if (g.preset !== "custom") {
    return { preset: g.preset, size: g.size, seed: g.seed, name: g.name };
  }
  return {
    size: g.size,
    seed: g.seed,
    name: g.name,
    generator: {
      kind: g.kind,
      frequency: g.frequency,
      octaves: g.octaves,
      lacunarity: g.lacunarity,
      gain: g.gain,
      warpStrength: g.warpStrength,
      warpFrequency: g.warpFrequency,
      warpOctaves: g.warpOctaves,
      worldSizeM: g.worldSizeM,
      heightScaleM: g.heightScaleM,
      seaLevelM: g.seaLevelM,
    },
  };
}

function refuseGridByPlan(size) {
  const plan = gridPlan(size);
  if (plan.fits) {
    state.lastRefusal = null;
    return null;
  }
  const message = planMessage(plan);
  state.lastRefusal = { size, message, plan };
  setMessage(message, true);
  updatePersistUi();
  return { refused: true, size, message, plan };
}

async function requestGenerate(size, seed) {
  const n = Number(size);
  if (!Number.isFinite(n) || !Number.isInteger(n)) {
    const message = `Requested grid '${size}' is not a whole number of cells; the current terrain is unchanged.`;
    state.lastRefusal = { size, message, plan: null };
    setMessage(message, true);
    return { refused: true, size, message, plan: null };
  }
  const refusal = refuseGridByPlan(n);
  if (refusal) return refusal;
  if (n < GRID_MIN || n > GRID_MAX) {
    const message = `Requested ${n}×${n} is outside the browser build grid limit (${GRID_MIN}..=${GRID_MAX}); the current terrain is unchanged.`;
    state.lastRefusal = { size: n, message, plan: gridPlan(n) };
    setMessage(message, true);
    return { refused: true, size: n, message, plan: gridPlan(n) };
  }
  const prevSize = state.gen.size;
  const prevSeed = state.gen.seed;
  state.gen.size = n;
  if (seed !== undefined && Number.isFinite(Number(seed))) state.gen.seed = Number(seed);
  const stats = await doGenerate();
  if (!stats) {
    // Core refusal: keep the requested values visible so the user can correct them.
    state.gen.size = prevSize;
    state.gen.seed = prevSeed;
    return { refused: true, size: n, message: state.message, plan: gridPlan(n) };
  }
  return { refused: false, size: n, stats };
}

async function doGenerate(overrides) {
  if (overrides) Object.assign(state.gen, overrides);
  const refusal = refuseGridByPlan(state.gen.size);
  if (refusal) return null;
  const params = currentGenParams();
  const stats = await runCore(`Generating ${params.preset || "terrain"} at ${params.size}²`, (p) => state.engine.generate(p), params);
  if (stats) {
    setMessage(`Generated ${stats.width}×${stats.height} (${Number(stats.cells).toLocaleString("en-US")} cells) with Terrane core ${stats.coreVersion} in ${state.lastMs.toFixed(0)} ms`);
  }
  return stats;
}

async function doErode(overrides) {
  if (!state.ready) { setMessage("Generate terrain first", true); return null; }
  if (overrides) Object.assign(state.ero, overrides);
  const e = state.ero;
  const params = {
    hydraulic: {
      droplets: e.droplets,
      capacity: e.capacity,
      erosionRate: e.erosionRate,
      depositionRate: e.depositionRate,
      inertia: e.inertia,
      gravity: e.gravity,
      evaporation: e.evaporation,
      minSlope: e.minSlope,
      brushRadius: e.brushRadius,
      maxSteps: e.maxSteps,
      waveSize: e.waveSize,
      seed: e.seed,
    },
  };
  if (e.useThermal) {
    params.thermal = { talusAngleDeg: e.talusAngleDeg, iterations: e.thermalIterations, rate: e.thermalRate };
  }
  if (e.strata) {
    if (!e.useThermal) {
      setMessage("Strata hardness needs thermal erosion: turn Thermal on or Strata off", true);
      return null;
    }
    params.strata = { layers: e.strataLayers, seed: e.strataSeed };
  }
  if (e.mask) params.mask = e.mask;
  if (e.protect) params.protect = { rivers: true, roads: true, marginM: e.protectMargin, featherM: e.protectFeather };
  state.progressLog = [];
  const stats = await runCore("Running hydraulic and thermal erosion…", (p) =>
    state.engine.erodeChunked(p, (progress) => {
      state.busyProgress = progress;
      state.progressLog.push({ ...progress });
      paintBusy();
    }), params);
  if (stats) {
    state.lastErosion = stats.erosion;
    const hyd = stats.erosion.hydraulic;
    const th = stats.erosion.thermal;
    const em = stats.erosion || {};
    const maskBits = [];
    if (em.maskLayer) maskBits.push(`mask '${em.maskLayer}'`);
    if (em.protect) maskBits.push("protect mask");
    const strataBit = em.usedHardness && em.strata ? `, strata hardness ${em.strata.layers} layers (seed ${em.strata.seed})` : "";
    setMessage(`Erosion done in ${state.lastMs.toFixed(0)} ms: ${hyd.droplets.toLocaleString("en-US")} droplets, max erosion ${Number(stats.maxErosion).toFixed(4)}${th ? `, thermal ${th.iterations} iterations` : ""}${strataBit}${maskBits.length ? `, applied ${maskBits.join(" + ")}` : ""}`);
    if (state.panel === "erosion") renderPanel();
  }
  return stats;
}

async function doProcess(overrides) {
  if (!state.ready) { setMessage("Generate terrain first", true); return null; }
  if (overrides) Object.assign(state.ero, overrides);
  const e = state.ero;
  const params = { kind: e.proc, iterations: e.procIterations, seed: e.procSeed };
  if (e.mask) params.mask = e.mask;
  if (e.protect) params.protect = { rivers: true, roads: true, marginM: e.protectMargin, featherM: e.protectFeather };
  const stats = await runCore(`Running ${e.proc} process…`, (p) => state.engine.process(p), params);
  if (stats) {
    if (stats.erosion && stats.erosion.hydraulic) state.lastErosion = stats.erosion;
    const pr = (stats.erosion || {}).process || {};
    const maskBits = [];
    if ((stats.erosion || {}).maskLayer) maskBits.push(`mask '${stats.erosion.maskLayer}'`);
    if ((stats.erosion || {}).protect) maskBits.push("protect mask");
    setMessage(`Process ${pr.operator || e.proc} done in ${state.lastMs.toFixed(0)} ms: total erosion ${Number(pr.total_erosion || 0).toFixed(4)}, total deposition ${Number(pr.total_deposition || 0).toFixed(4)}, max erosion ${Number(pr.max_erosion || 0).toFixed(4)}${maskBits.length ? `, applied ${maskBits.join(" + ")}` : ""}`);
    if (state.panel === "erosion") renderPanel();
  }
  return stats;
}

async function doBrush(params) {
  if (!state.ready) { setMessage("Generate terrain first", true); return null; }
  try {
    const t0 = performance.now();
    const stats = await state.engine.brush(params);
    state.lastMs = performance.now() - t0;
    state.lastBrush = stats.brush;
    await applyStats(stats);
    setMessage(`Brush ${stats.brush.tool}: ${stats.brush.changed_cells} cells changed, max delta ${Number(stats.brush.max_delta).toFixed(4)} (${state.lastMs.toFixed(0)} ms)`);
    if (state.panel === "brush") updateBrushReport();
    return stats;
  } catch (err) {
    setMessage(String(err.message || err), true);
    return null;
  }
}

async function doUndo() {
  if (!state.ready) return null;
  await waitIdle();
  try {
    await state.paintChain;
    await applyStats(await state.engine.undo());
    setMessage(`Undo (${state.stats.undo} left)`);
  } catch (err) { setMessage(String(err.message || err), true); }
  return state.stats;
}
async function doRedo() {
  if (!state.ready) return null;
  await waitIdle();
  try {
    await state.paintChain;
    await applyStats(await state.engine.redo());
    setMessage(`Redo (${state.stats.redo} left)`);
  } catch (err) { setMessage(String(err.message || err), true); }
  return state.stats;
}

function paintAtEvent(ev, begin) {
  // Convert the pointer position now; the core call itself runs in the worker.
  const p = pointerToTerrain(ev);
  if (!p) return;
  state.paintChain = (state.paintChain || Promise.resolve())
    .then(() => paintAtPoint(p, begin))
    .catch(() => {});
}

function paintWeightAtEvent(ev) {
  let p = null;
  if (state.view === "map") {
    const rect = canvas.getBoundingClientRect();
    p = {
      x: Math.min(1, Math.max(0, (ev.clientX - rect.left) / Math.max(1, rect.width))),
      y: Math.min(1, Math.max(0, (ev.clientY - rect.top) / Math.max(1, rect.height))),
    };
  } else {
    p = pointerToTerrain(ev);
  }
  if (!p) return;
  const name = state.materialsCfg.paintBrush;
  state.paintChain = (state.paintChain || Promise.resolve())
    .then(() => materialsCall({ action: "paint", name, x: p.x, y: p.y, radius: state.materialsCfg.paintRadius, strength: state.materialsCfg.paintStrength, preview: true }, "Painting material weight"))
    .catch(() => {});
}

async function paintAtPoint(p, begin) {
  if (!state.ready) return;
  try {
    const t0 = performance.now();
    const stats = await state.engine.brush({
      tool: state.brush.tool,
      x: p.x,
      y: p.y,
      radius: state.brush.radius,
      strength: state.brush.strength,
      begin,
    });
    state.lastMs = performance.now() - t0;
    state.lastBrush = stats.brush;
    state.editSeq = (state.editSeq || 0) + 1;
    state.stats = stats;
    setMessage(`Brush ${stats.brush.tool}: ${stats.brush.changed_cells} cells changed, max delta ${Number(stats.brush.max_delta).toFixed(4)} (${state.lastMs.toFixed(0)} ms)`);
    state.height = await state.engine.height();
    rebuildGeometry();
    updateReadout();
    updateStatus();
    if (state.panel === "brush") updateBrushReport();
    draw();
    schedulePersist();
  } catch (err) {
    setMessage(String(err.message || err), true);
  }
}

async function refreshMap() {
  if ($("map-kind")) $("map-kind").disabled = Boolean(state.auxPreview);
  if (!state.ready) return false;
  if (state.auxPreview) {
    const p = state.auxPreview;
    try {
      let data;
      if (p.kind === "albedo") {
        data = await state.engine.albedo({ action: "preview", channel: p.name || "albedo" });
        if (data.albedoView) state.albedoView = data.albedoView;
      } else {
        const payload = p.kind === "splat" ? { action: "preview", plane: p.plane || undefined } : { action: "preview", name: p.name };
        data = p.kind === "splat" ? await state.engine.splat(payload) : await state.engine.mask(payload);
      }
      if (!data.raster) throw new Error(data.message || "preview failed");
      state.mapData = { width: data.previewWidth, height: data.previewHeight, raster: data.raster };
      uploadMapTexture();
      $("canvas-msg").hidden = true;
      draw();
      return true;
    } catch (err) {
      state.mapData = null;
      $("canvas-msg").textContent = String((err && err.message) || err);
      $("canvas-msg").hidden = false;
      draw();
      return false;
    }
  }
  try {
    if (state.mapMask) {
      const res = await state.engine.paths({ action: "mask", name: state.mapMask });
      state.mapData = { width: res.width, height: res.height, raster: res.raster, map: res.map };
      uploadMapTexture();
      $("canvas-msg").hidden = true;
      draw();
      return true;
    }
    const data = await state.engine.map(state.mapKind);
    state.mapData = data;
    uploadMapTexture();
    $("canvas-msg").hidden = true;
    draw();
    return true;
  } catch (err) {
    state.mapData = null;
    const msg = String(err.message || err);
    $("canvas-msg").textContent = /map/i.test(msg) && /missing|no erosion|not/i.test(msg)
      ? `The ${state.mapKind} map needs erosion first. Open the Erosion panel and apply erosion.`
      : msg;
    $("canvas-msg").hidden = false;
    return false;
  }
}

function updateBrushReport() {
  const box = $("brush-report");
  if (!box) return;
  if (!state.lastBrush) { box.hidden = true; return; }
  const b = state.lastBrush;
  box.hidden = false;
  box.innerHTML = `<strong>Last dab</strong><br>tool ${esc(b.tool)} · affected ${b.affected_cells} cells · changed ${b.changed_cells} · max Δ ${Number(b.max_delta).toFixed(4)} · mean Δ ${Number(b.mean_delta).toFixed(5)}`;
}

function updateErosionReport() {
  const box = $("erosion-report");
  if (!box) return;
  if (!state.lastErosion) { box.hidden = true; return; }
  const h = state.lastErosion.hydraulic;
  const t = state.lastErosion.thermal;
  const lines = [];
  if (h) lines.push(`hydraulic: ${h.waves} waves, ${h.eroded_cells} eroded cells, ${h.deposited_cells} deposited cells, max erosion ${Number(h.max_erosion).toFixed(4)}, max deposition ${Number(h.max_deposition).toFixed(4)}`);
  if (t) lines.push(`thermal: ${t.iterations} iterations, ${t.moved_cells} cells moved, max change ${Number(t.max_change).toFixed(5)}`);
  if (state.lastErosion.usedHardness) {
    const st = state.lastErosion.strata || {};
    lines.push(`strata hardness: used, ${st.layers ?? "?"} layers, seed ${st.seed ?? "?"}`);
  }
  box.hidden = false;
  box.innerHTML = `<strong>Last run (${state.lastMs.toFixed(0)} ms)</strong><br>${lines.map(esc).join("<br>")}`;
}

// ---------------------------------------------------------------------------
// Masks and splat maps (browser session state, terrane-core backed)
// ---------------------------------------------------------------------------
function maskGeneratorPayload() {
  const c = state.maskCfg;
  switch (c.generator) {
    case "slope": return { type: "slope", min_deg: c.slopeMin, max_deg: c.slopeMax };
    case "height": return { type: "height", low: c.hLow, high: c.hHigh };
    case "curvature": return { type: "curvature", strength: c.curvStrength };
    case "flow": return { type: "flow" };
    case "wetness": return { type: "wetness", radius: Math.round(c.wetRadius) };
    case "noise": return { type: "noise", seed: Math.round(c.noiseSeed), frequency: c.noiseFreq, octaves: Math.round(c.noiseOct), lacunarity: c.noiseLac, gain: c.noiseGain, offset: c.noiseOffset };
    case "painted": return { type: "painted", name: (c.paintedName || "painted").trim() };
    case "protect": return { type: "protect", margin_m: c.protectMargin, feather_m: c.protectFeather };
    default: return { type: "noise" };
  }
}

function maskOpPayload() {
  const c = state.maskCfg;
  switch (c.op) {
    case "blur": return { op: "blur", radius: Math.round(c.opRadius) };
    case "erode": return { op: "erode", radius: Math.round(c.opRadius) };
    case "dilate": return { op: "dilate", radius: Math.round(c.opRadius) };
    case "levels": return { op: "levels", in_low: c.lvInLow, in_high: c.lvInHigh, gamma: c.lvGamma, out_low: c.lvOutLow, out_high: c.lvOutHigh };
    case "combine": return { op: "combine", mode: c.combMode, amount: c.combAmount };
    case "invert":
    default: return { op: "invert" };
  }
}

function maskReportHtml() {
  const a = state.aux;
  const lines = [];
  if (!a.masks.length) {
    lines.push("No mask layers yet. Create a painted base or generate a mask.");
  } else {
    lines.push("Masks: " + a.masks.map((m) => `${esc(m.name)} (mean ${Number(m.mean).toFixed(3)} · min ${Number(m.min).toFixed(3)} · max ${Number(m.max).toFixed(3)})`).join(" · "));
  }
  if (a.splat) {
    lines.push("Splat: " + a.splat.materials.map((m, i) => `${esc(m)} ${Number(a.splat.means[i]).toFixed(3)}`).join(" · "));
  } else {
    lines.push("Splat: not initialized (grass, rock, sand and snow are created on the first assign).");
  }
  lines.push(`Held by masks and splat: ${mibOf((a.maskBytes || 0) + (a.splatBytes || 0))} of the 1,024 MiB resident budget (the last export buffer counts toward it).`);
  if (a.lastMessage) lines.push(`Last: ${esc(a.lastMessage)}`);
  if (a.exportMessage) lines.push(`${esc(a.exportMessage)}`);
  if (a.lastRefused) lines.push(`Refused: ${esc(a.lastRefused)}`);
  return lines.map((l) => `<div>${l}</div>`).join("");
}

function applyAuxResult(res) {
  const a = state.aux;
  a.masks = res.masks || [];
  a.active = res.active || "";
  a.splat = res.splat || null;
  a.maskBytes = res.maskBytes || 0;
  a.splatBytes = res.splatBytes || 0;
  if (res.materialsView) state.materialsView = res.materialsView;
  a.lastMessage = res.message || "";
  a.lastRefused = "";
  if (res.paint) a.lastPaint = res.paint;
  if (state.stats) {
    state.stats.maskCount = a.masks.length;
    state.stats.maskNames = a.masks.map((m) => m.name);
    state.stats.maskBytes = a.maskBytes;
    state.stats.hasSplat = Boolean(a.splat);
  }
  if (a.active) state.maskCfg.active = a.active;
  if (res.preview && res.raster) {
    state.auxPreview = {
      kind: res.previewKind || "mask",
      name: res.previewName || "",
      plane: res.previewKind === "splat" && res.previewName !== "splat" ? res.previewName : "",
    };
    state.mapData = { width: res.previewWidth, height: res.previewHeight, raster: res.raster };
    uploadMapTexture();
    if (state.view !== "map") switchView("map");
    else {
      $("canvas-msg").hidden = true;
      draw();
    }
  }
  if (res.message) setMessage(res.message);
  updateLayerCards();
  // Mask and splat edits are part of the saved project: schedule the same
  // local save path as height edits (and the same large-grid refusal alert).
  if (!state.persist.suppress) schedulePersist();
}

async function auxCall(kind, payload, label) {
  if (!state.ready) { setMessage("Generate terrain first", true); return null; }
  setBusy(label + "…");
  await new Promise((r) => setTimeout(r, 20));
  try {
    const t0 = performance.now();
    const res = kind === "mask" ? await state.engine.mask(payload) : await state.engine.splat(payload);
    state.lastMs = performance.now() - t0;
    applyAuxResult(res);
    return res;
  } catch (err) {
    state.aux.lastRefused = String((err && err.message) || err);
    setMessage(state.aux.lastRefused, true);
    return null;
  } finally {
    setBusy(null);
    if (state.panel === "masks") renderMasksPanel();
  }
}

function doMaskGenerate() {
  const c = state.maskCfg;
  const name = (c.name || c.generator).trim();
  if (!name) { setMessage("Mask name must not be empty", true); return Promise.resolve(null); }
  return auxCall("mask", { action: "generate", name, generator: maskGeneratorPayload(), preview: true }, "Generating mask");
}

function doMaskCreate() {
  const c = state.maskCfg;
  return auxCall("mask", { action: "create", name: (c.paintedName || "painted").trim() || "painted", value: c.createValue, preview: true }, "Creating painted mask");
}

function doMaskOp() {
  const c = state.maskCfg;
  if (!c.active) { setMessage("No mask selected: create or generate a mask first", true); return Promise.resolve(null); }
  const payload = { action: "op", mask: c.active, op: maskOpPayload(), preview: true };
  const target = (c.opTarget || "").trim();
  if (target) payload.target = target;
  if (c.op === "combine") {
    if (!c.opBLayer) { setMessage("Combine needs a second mask: pick one in Mask B", true); return Promise.resolve(null); }
    payload.b = c.opBLayer;
  }
  return auxCall("mask", payload, "Applying mask operation");
}

function doMaskPaint() {
  const c = state.maskCfg;
  const mask = (c.paintLayer || c.active || "painted").trim();
  return auxCall("mask", { action: "paint", mask, x: c.paintX, y: c.paintY, radius: c.paintRadius, strength: c.paintStrength, value: c.paintValue, preview: true }, "Painting mask");
}

function doMaskDelete() {
  const c = state.maskCfg;
  if (!c.active) { setMessage("No mask selected: pick a mask to delete", true); return Promise.resolve(null); }
  return auxCall("mask", { action: "delete", name: c.active }, "Deleting mask").then((res) => {
    if (res) { state.aux.lastMessage = `Mask '${c.active}' deleted`; }
    return res;
  });
}

function doMaskPreview() {
  const c = state.maskCfg;
  if (!c.active) { setMessage("No mask selected: create or generate a mask first", true); return Promise.resolve(null); }
  return auxCall("mask", { action: "preview", name: c.active }, "Rendering mask preview");
}

function doSplatInit() {
  return auxCall("splat", { action: "init", materials: ["grass", "rock", "sand", "snow"], preview: true }, "Initializing splat map");
}

function doSplatAssign() {
  const sc = state.splatCfg;
  const payload = { action: "assign", material: sc.material, weight: sc.weight, replace: Boolean(sc.replace), preview: true };
  if (sc.fromMask) payload.mask = sc.fromMask;
  return auxCall("splat", payload, "Assigning splat weight");
}

function doSplatAdd() {
  const sc = state.splatCfg;
  const material = (sc.newMaterial || "").trim();
  if (!material) { setMessage("New material name must not be empty", true); return Promise.resolve(null); }
  return auxCall("splat", { action: "add-material", material, preview: true }, "Adding splat material");
}

function doSplatPreview() {
  const sc = state.splatCfg;
  const payload = { action: "preview" };
  if (sc.previewPlane) payload.plane = sc.material;
  return auxCall("splat", payload, "Rendering splat preview");
}

async function exportSplat(kind) {
  if (!state.ready) { setMessage("Generate terrain first", true); return; }
  const sc = state.splatCfg;
  const spec = kind === "plane" ? { kind: "plane", material: sc.material } : { kind: "preview" };
  try {
    setBusy("Writing splat 8-bit PNG…");
    await new Promise((r) => setTimeout(r, 20));
    const t0 = performance.now();
    const bytes = await state.engine.exportSplat(spec);
    const ms = performance.now() - t0;
    recordExportResident(bytes.length);
    state.aux.exportBytes = bytes.length;
    state.aux.lastRefused = "";
    const name = kind === "plane" ? `terrane-splat-${sc.material}.png` : "terrane-splat.png";
    download(name, new Blob([bytes], { type: "image/png" }));
    state.aux.exportMessage = `Splat ${kind === "plane" ? "plane " + sc.material : "preview"} exported as 8-bit PNG: ${bytes.length.toLocaleString("en-US")} bytes in ${ms.toFixed(0)} ms`;
    setMessage(state.aux.exportMessage);
  } catch (err) {
    state.aux.lastRefused = String((err && err.message) || err);
    setMessage(state.aux.lastRefused, true);
  } finally {
    setBusy(null);
    if (state.panel === "masks") renderMasksPanel();
  }
}

async function refreshGraph() {
  if (!state.ready || !state.engine) return;
  try {
    const res = await state.engine.graph({ action: "status" });
    if (res && res.graphView) {
      state.graphView = res.graphView;
      if (Array.isArray(res.plugins)) {
        state.graphPlugins = res.plugins;
        if (!state.graphCfg.pluginName || !res.plugins.some((p) => p.name === state.graphCfg.pluginName)) {
          state.graphCfg.pluginName = res.plugins[0] ? res.plugins[0].name : "";
        }
      }
      const { graphCfg } = state;
      const names = res.graphView.nodes.map((n) => n.id);
      if (!graphCfg.selected || !names.includes(graphCfg.selected)) graphCfg.selected = res.graphView.output || names[0] || "";
      const eps = graphEndpoints(res.graphView);
      if (!graphCfg.from || !eps.outputs.includes(graphCfg.from)) graphCfg.from = eps.outputs[0] || "";
      if (!graphCfg.to || !eps.inputs.includes(graphCfg.to)) graphCfg.to = eps.inputs[0] || "";
      drawGraph();
      if (state.panel === "graph") renderGraphPanel();
    }
  } catch (err) {
    // A refused graph status leaves the stored view in place.
  }
}

function graphEndpoints(gv) {
  const outputs = [], inputs = [];
  for (const n of gv.nodes || []) {
    for (const p of n.outputs || []) outputs.push(`${n.id}:${p.name}`);
    for (const p of n.inputs || []) inputs.push(`${n.id}:${p.name}`);
  }
  return { outputs, inputs };
}

function graphEndpointValue(v) {
  const i = (v || "").indexOf(":");
  if (i < 0) return null;
  return { node: v.slice(0, i), port: v.slice(i + 1) };
}

async function graphCall(payload, label) {
  if (!state.ready) { setMessage("Generate terrain first", true); return null; }
  setBusy(label + "…");
  await new Promise((r) => setTimeout(r, 20));
  try {
    const t0 = performance.now();
    const res = await state.engine.graph(payload);
    state.lastMs = performance.now() - t0;
    state.graphRefused = "";
    if (res.graphView) state.graphView = res.graphView;
    if (Array.isArray(res.plugins)) {
      state.graphPlugins = res.plugins;
      if (!state.graphCfg.pluginName || !res.plugins.some((p) => p.name === state.graphCfg.pluginName)) {
        state.graphCfg.pluginName = res.plugins[0] ? res.plugins[0].name : "";
      }
    }
    if (res.added) state.graphCfg.selected = res.added;
    if (res.message) setMessage(res.message);
    if (payload.action === "evaluate") {
      state.lastGraphEval = { ms: res.evalMs || state.lastMs, nodes: res.evaluatedNodes, order: res.order || [] };
    }
    const stats = await state.engine.stats();
    await applyStats(stats);
    updateStatus();
    drawGraph();
    if (payload.action !== "evaluate" && !state.persist.suppress) schedulePersist();
    return res;
  } catch (err) {
    state.graphRefused = String((err && err.message) || err);
    setMessage(state.graphRefused, true);
    return null;
  } finally {
    setBusy(null);
    if (state.panel === "graph") renderGraphPanel();
  }
}

async function graphPluginLoad(file) {
  if (!state.ready) { setMessage("Generate terrain first", true); return; }
  if (!file) return;
  setBusy("Loading plugin file");
  try {
    const bytes = new Uint8Array(await file.arrayBuffer());
    const res = await state.engine.graphPlugin(bytes, { name: file.name });
    if (Array.isArray(res.plugins)) state.graphPlugins = res.plugins;
    if (res.loaded) state.graphCfg.pluginName = res.loaded;
    state.graphRefused = "";
    if (res.message) setMessage(res.message);
  } catch (err) {
    state.graphRefused = String((err && err.message) || err);
    setMessage(state.graphRefused, true);
  } finally {
    setBusy(null);
    if (state.panel === "graph") renderGraphPanel();
  }
}

function renderGraphPanel(body = $("panel-body")) {
  const gv = state.graphView;
  const c = state.graphCfg;
  const nodes = gv ? gv.nodes : [];
  const conns = gv ? gv.connections : [];
  const eps = gv ? graphEndpoints(gv) : { outputs: [], inputs: [] };
  const nodeRows = nodes.map((n) => `<div class="s2-ListItem tw-graph-row" data-graph-node="${esc(n.id)}">
      <div class="tw-graph-info"><strong>${esc(n.id)}</strong> · ${esc(n.kind)} (${esc(n.type)})${n.plugin ? " · plugin " + esc(n.plugin) : ""}${gv && gv.output === n.id ? " · output" : ""}
      <div class="tw-graph-detail">inputs: ${(n.inputs || []).map((p) => esc(p.name + ":" + p.type)).join(", ") || "none"} · outputs: ${(n.outputs || []).map((p) => esc(p.name + ":" + p.type)).join(", ") || "none"}</div></div>
      <div class="tw-btn-row">
        <button class="s2-Button s2-Button--secondary s2-Button--S" type="button" data-graph-select="${esc(n.id)}">${c.selected === n.id ? "Selected" : "Select"}</button>
        <button class="s2-Button s2-Button--negative s2-Button--S" type="button" data-graph-remove="${esc(n.id)}"${n.kind === "output" ? " disabled" : ""}>Remove</button>
      </div>
    </div>`).join("");
  const connRows = conns.map((x, i) => `<div class="s2-ListItem tw-graph-row" data-graph-conn="${i}">
      <div class="tw-graph-detail">${esc(x.from.node)}.${esc(x.from.port)} → ${esc(x.to.node)}.${esc(x.to.port)}</div>
      <div class="tw-btn-row"><button class="s2-Button s2-Button--negative s2-Button--S" type="button" data-graph-disconnect="${i}">Disconnect</button></div>
    </div>`).join("");
  const opts = (list) => list.map((v) => `<option value="${esc(v)}"${v === (list === eps.outputs ? c.from : c.to) ? " selected" : ""}>${esc(v)}</option>`).join("");
  body.innerHTML = `
    <div class="tw-section">
      <div class="s2-Section-header"><span data-icon="gear"></span> Shared-core node graph</div>
      <p class="s2-Section-note">This graph is a <code>terrane-core</code> <code>NodeGraph</code> stored in the project and in <code>.terrane</code> / <code>.tses</code> files. Evaluation calls <code>NodeGraph::run_with_context</code> with the project masks, rivers and roads and replaces the terrain heightfield in one undo step. The desktop Node graph panel edits the same graph structure.</p>
      ${gv ? `<div class="s2-InlineAlert tw-info-box" id="graph-digest">Digest ${esc(gv.digest)} · ${nodes.length} nodes · ${conns.length} connections · ${gv.valid ? "valid" : "invalid: " + esc(gv.error || "")}</div>` : `<div class="s2-InlineAlert tw-info-box" id="graph-digest">No graph loaded yet.</div>`}
      <div class="tw-btn-row">
        <button class="s2-Button s2-Button--primary s2-Button--S" id="btn-graph-evaluate" type="button"><span data-icon="play"></span>Evaluate graph</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-graph-reset" type="button"><span data-icon="sync"></span>Reset default</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-graph-refresh" type="button">Refresh</button>
      </div>
      ${state.graphRefused ? `<div class="s2-InlineAlert tw-info-box" id="graph-refused" role="alert">Refused: ${esc(state.graphRefused)}</div>` : ""}
      ${state.lastGraphEval ? `<div class="tw-graph-detail" id="graph-last-eval">Last evaluate: ${state.lastGraphEval.nodes} nodes in ${Number(state.lastGraphEval.ms).toFixed(1)} ms (${esc((state.lastGraphEval.order || []).join(" → "))})</div>` : ""}
    </div>
    <div class="tw-section">
      <div class="s2-Section-header"><span data-icon="plus"></span> Add a node</div>
      ${rowSelect("graph-add-kind", "Kind", c.addKind, [["generator", "Generator (fBm)"], ["tile", "Tile generator (2×2)"], ["operation", "Operation (blend 0.5)"], ["erosion", "Hydraulic erosion"], ["thermal", "Thermal erosion"], ["process", "Process (fluvial)"], ["plugin", "Plugin (sandboxed WASM)"], ["mask-generator", "Mask generator (noise)"], ["mask-operation", "Mask operation (invert)"], ["mask", "Mask (0.5)"], ["scalar", "Scalar (1.0)"], ["output", "Output"]], "shared core types")}
      <div class="s2-Field tw-row"><label class="s2-Field-label" for="graph-plugin-file">Plugin file</label><input class="s2-TextField" id="graph-plugin-file" type="file" accept=".wasm,.wat"></div>
      <p class="s2-Section-note" id="graph-plugin-status">${state.graphPlugins.length ? `Loaded session plugins: ${state.graphPlugins.map((p) => `${esc(p.name)} (${Number(p.sizeBytes).toLocaleString()} bytes, ABI v${esc(p.abiVersion)})`).join("; ")}. Plugin bytes stay in this browser session; a saved project keeps the node, and you pick the file again after reload.` : "No plugin loaded. Pick a .wasm or .wat file; it is validated with the shared core sandbox before use."}</p>
      ${state.graphPlugins.length ? rowSelect("graph-add-plugin", "Loaded plugin", c.pluginName, state.graphPlugins.map((p) => [p.name, `${p.name} · ABI v${p.abiVersion}`]), "runs via terrane-core") : ""}
      <div class="tw-btn-row"><button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-graph-add" type="button">Add node</button></div>
    </div>
    <div class="tw-section">
      <div class="s2-Section-header"><span data-icon="code"></span> Nodes</div>
      <div id="graph-node-list">${nodeRows || `<p class="s2-Section-note">No nodes.</p>`}</div>
    </div>
    <div class="tw-section">
      <div class="s2-Section-header"><span data-icon="code"></span> Connect</div>
      ${rowSelect("graph-from", "From (output)", c.from, eps.outputs.map((v) => [v, v]), "source node and output port")}
      ${rowSelect("graph-to", "To (input)", c.to, eps.inputs.map((v) => [v, v]), "target node and input port")}
      <div class="tw-btn-row">
        <button class="s2-Button s2-Button--primary s2-Button--S" id="btn-graph-connect" type="button">Connect</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-graph-disconnect" type="button">Disconnect selected</button>
      </div>
      <div id="graph-conn-list">${connRows || `<p class="s2-Section-note">No connections.</p>`}</div>
      <p class="s2-Section-note">Connections are validated by <code>NodeGraph::validate</code>: ports must exist, types must match, each input takes one wire, the graph must be acyclic, and exactly one Output node is required. Refusals leave the graph unchanged.</p>
    </div>`;
  $("graph-add-kind").addEventListener("change", (ev) => { c.addKind = ev.target.value; });
  $("graph-from").addEventListener("change", (ev) => { c.from = ev.target.value; });
  $("graph-to").addEventListener("change", (ev) => { c.to = ev.target.value; });
  $("graph-add-plugin")?.addEventListener("change", (ev) => { c.pluginName = ev.target.value; });
  $("graph-plugin-file").addEventListener("change", async (ev) => {
    const file = ev.target.files && ev.target.files[0];
    ev.target.value = "";
    await graphPluginLoad(file);
  });
  $("btn-graph-add").addEventListener("click", () => graphCall({ action: "add", kind: c.addKind, plugin: c.pluginName }, "Adding graph node"));
  $("btn-graph-connect").addEventListener("click", () => {
    const from = graphEndpointValue(c.from), to = graphEndpointValue(c.to);
    if (!from || !to) { setMessage("Select a source output and a target input first", true); return; }
    graphCall({ action: "connect", from, to }, "Connecting graph nodes");
  });
  $("btn-graph-disconnect").addEventListener("click", () => {
    const from = graphEndpointValue(c.from), to = graphEndpointValue(c.to);
    if (!from || !to) { setMessage("Select a source output and a target input first", true); return; }
    graphCall({ action: "disconnect", from, to }, "Disconnecting graph nodes");
  });
  $("btn-graph-evaluate").addEventListener("click", () => graphCall({ action: "evaluate" }, "Evaluating node graph"));
  $("btn-graph-reset").addEventListener("click", () => graphCall({ action: "reset" }, "Resetting node graph"));
  $("btn-graph-refresh").addEventListener("click", () => refreshGraph().then(() => { if (state.panel === "graph") renderGraphPanel(); }));
  for (const b of body.querySelectorAll("[data-graph-select]")) b.addEventListener("click", () => { c.selected = b.dataset.graphSelect; drawGraph(); renderGraphPanel(); });
  for (const b of body.querySelectorAll("[data-graph-remove]")) b.addEventListener("click", () => graphCall({ action: "remove", id: b.dataset.graphRemove }, "Removing graph node"));
  for (const b of body.querySelectorAll("[data-graph-disconnect]")) b.addEventListener("click", () => {
    const x = conns[Number(b.dataset.graphDisconnect)];
    if (x) graphCall({ action: "disconnect", from: x.from, to: x.to }, "Disconnecting graph nodes");
  });
}

function applyMaterialsResult(res) {
  const a = state.aux;
  a.masks = res.masks || a.masks;
  a.active = res.active || a.active;
  a.splat = res.splat || a.splat;
  a.maskBytes = res.maskBytes !== undefined ? res.maskBytes : a.maskBytes;
  a.splatBytes = res.splatBytes !== undefined ? res.splatBytes : a.splatBytes;
  if (res.materialsView) state.materialsView = res.materialsView;
  a.lastMessage = res.message || "";
  a.lastRefused = "";
  if (res.preview && res.raster) {
    state.auxPreview = { kind: res.previewKind || "splat", name: res.previewName || "splat", plane: res.previewName === "splat" ? "" : (res.previewName || "") };
    state.mapData = { width: res.previewWidth, height: res.previewHeight, raster: res.raster };
    uploadMapTexture();
    if (state.view !== "map") switchView("map");
    else { $("canvas-msg").hidden = true; draw(); }
  }
  if (res.message) setMessage(res.message);
  updateLayerCards();
  if (!state.persist.suppress) schedulePersist();
}

async function materialsCall(payload, label) {
  if (!state.ready) { setMessage("Generate terrain first", true); return null; }
  setBusy(label + "…");
  await new Promise((r) => setTimeout(r, 20));
  try {
    const t0 = performance.now();
    const res = await state.engine.materials(payload);
    state.lastMs = performance.now() - t0;
    applyMaterialsResult(res);
    return res;
  } catch (err) {
    state.aux.lastRefused = String((err && err.message) || err);
    setMessage(state.aux.lastRefused, true);
    return null;
  } finally {
    setBusy(null);
    if (state.panel === "materials") renderMaterialsPanel();
  }
}

async function refreshMaterials() {
  if (!state.ready) return;
  try {
    const res = await state.engine.materials({ action: "status" });
    if (res.materialsView) state.materialsView = res.materialsView;
    if (res.splat !== undefined) state.aux.splat = res.splat;
    if (res.splatBytes !== undefined) state.aux.splatBytes = res.splatBytes;
    if (state.panel === "materials") renderMaterialsPanel();
    updateLayerCards();
  } catch (err) {
    setMessage(String((err && err.message) || err), true);
  }
}

function renderMaterialsPanel(body = $("panel-body")) {
  const mv = state.materialsView;
  const layers = mv ? mv.layers : [];
  const means = mv ? mv.means : [];
  const c = state.materialsCfg;
  const rows = layers.map((l, i) => {
    const mean = means[i] !== undefined ? Number(means[i]).toFixed(4) : "—";
    const rule = `slope ${l.slopeMinDeg}..${l.slopeMaxDeg}° · height ${Number(l.heightMin).toFixed(2)}..${Number(l.heightMax).toFixed(2)}`;
    return `<div class="s2-ListItem tw-mat-row" data-material-row="${esc(l.name)}">
      <div class="tw-mat-info">
        <strong>${esc(l.name)}</strong>${l.muted ? " (muted)" : ""} · mean weight ${mean} · blend ${esc(l.blend || "normal")}${c.paintBrush === l.name ? " · weight brush active" : ""}
        <div class="tw-mat-detail">colour ${l.colour.join(",")} · roughness ${Number(l.roughness).toFixed(2)} · ${rule}</div>
        <div class="tw-btn-row">
          <label class="s2-Field-label" for="mat-blend-${esc(l.name)}">Blend</label>
          <select class="s2-Picker-input" id="mat-blend-${esc(l.name)}" data-mat-blend="${esc(l.name)}">${["normal", "multiply", "add", "screen", "overlay"].map((m) => `<option value="${m}"${(l.blend || "normal") === m ? " selected" : ""}>${m}</option>`).join("")}</select>
          <button class="s2-Button s2-Button--secondary s2-Button--S" type="button" data-mat-paint="${esc(l.name)}">${c.paintBrush === l.name ? "Stop weight brush" : "Paint weight"}</button>
        </div>
      </div>
      <div class="tw-btn-row">
        <button class="s2-Button s2-Button--secondary s2-Button--S" type="button" data-mat-action="up" data-mat-name="${esc(l.name)}"${i === 0 ? " disabled" : ""} aria-label="Move ${esc(l.name)} up">Move up</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" type="button" data-mat-action="down" data-mat-name="${esc(l.name)}"${i === layers.length - 1 ? " disabled" : ""} aria-label="Move ${esc(l.name)} down">Move down</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" type="button" data-mat-action="mute" data-mat-name="${esc(l.name)}">${l.muted ? "Unmute" : "Mute"}</button>
        <button class="s2-Button s2-Button--negative s2-Button--S" type="button" data-mat-action="remove" data-mat-name="${esc(l.name)}"${layers.length <= 1 ? " disabled" : ""}>Remove</button>
      </div>
    </div>`;
  }).join("");
  body.innerHTML = `
    <div class="tw-section">
      <div class="s2-Section-header"><span data-icon="image"></span> Material layer stack</div>
      <p class="s2-Section-note">Material layers use the shared <code>terrane-core</code> <code>MaterialLayer</code> definitions and <code>auto_weights</code> slope, height and curvature rules. Each layer owns one weight plane in the project splat map; weights are normalized per cell and saved in the <code>.terrane</code> project and <code>.tses</code> sessions. The desktop Material layers panel uses the same core functions and reads the same weights.</p>
      ${mv && layers.length ? `<div class="s2-InlineAlert tw-info-box" id="material-digest">Digest ${esc(mv.digest)} · ${layers.length} layers · ${Number(mv.bytes).toLocaleString("en-US")} bytes of weights on ${Number(mv.cells).toLocaleString("en-US")} cells</div>` : `<div class="s2-InlineAlert tw-info-box" id="material-digest">No material layers yet: compute auto weights to create the default grass, rock, sand and snow stack.</div>`}
      <div class="tw-btn-row">
        <button class="s2-Button s2-Button--primary s2-Button--S" id="btn-mat-auto" type="button"><span data-icon="play"></span>Compute auto weights</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-mat-preview" type="button"><span data-icon="image"></span>Preview weights on map</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-mat-refresh" type="button"><span data-icon="sync"></span>Refresh</button>
      </div>
      ${layers.length ? `<div class="tw-section" id="material-layers">${rows}</div>` : ""}
    </div>
    <div class="tw-section">
      <div class="s2-Section-header"><span data-icon="plus"></span> Add a layer</div>
      ${rowText("mat-new-name", "Layer name", c.newName, "letters, digits, _ or -", 'maxlength="32" autocomplete="off" spellcheck="false"')}
      <div class="tw-btn-row">
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-mat-add" type="button"><span data-icon="plus"></span>Add layer</button>
      </div>
      <p class="s2-Section-note">Adding, removing, moving or muting a layer recomputes the weights through <code>auto_weights</code>; every change is one undo step and is written to the project file. The last layer cannot be removed.</p>
    </div>`;
  const nameInput = $("mat-new-name");
  if (nameInput) nameInput.addEventListener("input", (ev) => { c.newName = ev.target.value; });
  $("btn-mat-auto").addEventListener("click", () => materialsCall({ action: "auto", preview: true }, "Computing material weights"));
  $("btn-mat-preview").addEventListener("click", () => materialsCall({ action: "preview", preview: true }, "Rendering material weights"));
  $("btn-mat-refresh").addEventListener("click", () => refreshMaterials());
  $("btn-mat-add").addEventListener("click", () => {
    const name = (c.newName || "").trim();
    if (!name) { setMessage("Layer name must not be empty", true); return; }
    materialsCall({ action: "add", name, preview: true }, "Adding material layer").then(() => { c.newName = ""; if (state.panel === "materials") renderMaterialsPanel(); });
  });
  for (const b of body.querySelectorAll("[data-mat-blend]")) {
    b.addEventListener("change", () => materialsCall({ action: "blend", name: b.dataset.matBlend, blend: b.value, preview: true }, "Setting material blend mode"));
  }
  for (const b of body.querySelectorAll("[data-mat-paint]")) {
    b.addEventListener("click", () => {
      c.paintBrush = c.paintBrush === b.dataset.matPaint ? "" : b.dataset.matPaint;
      if (c.paintBrush) setMessage(`Weight brush active for '${c.paintBrush}': drag on the terrain or map to paint its weight`);
      renderMaterialsPanel();
    });
  }
  for (const b of body.querySelectorAll("[data-mat-action]")) {
    b.addEventListener("click", () => {
      const name = b.dataset.matName;
      const act = b.dataset.matAction;
      const idx = layers.findIndex((l) => l.name === name);
      const layer = layers[idx];
      if (act === "up") materialsCall({ action: "move", name, to: Math.max(0, idx - 1), preview: true }, "Moving material layer");
      else if (act === "down") materialsCall({ action: "move", name, to: Math.min(layers.length - 1, idx + 1), preview: true }, "Moving material layer");
      else if (act === "mute") materialsCall({ action: "mute", name, muted: !(layer && layer.muted), preview: true }, "Updating material layer");
      else if (act === "remove") materialsCall({ action: "remove", name, preview: true }, "Removing material layer");
    });
  }
}

function renderMasksPanel() {
  const body = $("panel-body");
  if (!body) return;
  const c = state.maskCfg;
  const sc = state.splatCfg;
  const a = state.aux;
  const names = a.masks.map((m) => m.name);
  if (!names.includes(c.active)) c.active = (a.active && names.includes(a.active)) ? a.active : (names[0] || "");
  const mats = a.splat && a.splat.materials.length ? a.splat.materials.slice() : ["grass", "rock", "sand", "snow"];
  if (!mats.includes(sc.material)) sc.material = mats[0];
  if (c.opBLayer && !names.includes(c.opBLayer)) c.opBLayer = "";
  if (sc.fromMask && !names.includes(sc.fromMask)) sc.fromMask = "";
  const paintLayer = c.paintLayer && names.includes(c.paintLayer) ? c.paintLayer : (c.active || (names[0] || "painted"));
  const maskOptions = [["", "(none)"]].concat(names.map((n) => [n, n]));
  const opBOptions = names.length ? names.map((n) => [n, n]) : [["", "(no other masks yet)"]];
  const paintOptions = names.length ? names.map((n) => [n, n]) : [["painted", "painted"]];
  const gen = c.generator;
  const op = c.op;
  body.innerHTML = `
    <div class="tw-section">
      <div class="s2-Section-header"><span data-icon="table"></span> Mask layers</div>
      <p class="s2-Section-note">Mask layers come from <code>terrane-core</code>'s <code>MaskGenerator</code> (slope, height, curvature, flow, wetness, noise, painted, protect) and <code>apply_mask_op_sized</code> (invert, blur, erode, dilate, levels, combine). The protect generator marks the stored river and road corridors (plus margin and feather); pads and a painted layer named <code>protect</code> join the project protect mask used by Protect in the Erosion panel. Previews draw in the Map view. Every allocation is priced against the 1,024 MiB resident budget before it happens, including the last export buffer.</p>
      ${rowSelect("mask-active", "Active mask", c.active, maskOptions, `${names.length} layer${names.length === 1 ? "" : "s"}`)}
      <div class="tw-btn-row">
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-mask-preview" type="button"><span data-icon="image"></span> Preview mask</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-mask-back-map" type="button">Terrain map layer</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-mask-delete" type="button"${c.active ? "" : " disabled"}><span data-icon="trash"></span> Delete mask</button>
      </div>
      <div class="s2-InlineAlert tw-info-box" id="mask-report">${maskReportHtml()}</div>
    </div>
    <div class="tw-section">
      <div class="s2-Section-header"><span data-icon="image"></span> Generate a mask</div>
      ${rowSelect("mask-gen", "Generator", gen, [["slope", "Slope (degrees to 0..1)"], ["height", "Height range"], ["curvature", "Curvature"], ["flow", "Flow accumulation"], ["wetness", "Wetness (blurred flow)"], ["noise", "fBm noise"], ["painted", "Painted layer"], ["protect", "Protect rivers and roads"]])}
      ${rowText("mask-name", "Layer name", c.name, "saved over a layer with the same name", 'maxlength="32" autocomplete="off" spellcheck="false"')}
      ${gen === "slope" ? rowRange("mask-slope-min", "Min angle (deg)", c.slopeMin, 0, 89, 1, "mapped to 0", 0) : ""}
      ${gen === "slope" ? rowRange("mask-slope-max", "Max angle (deg)", c.slopeMax, 1, 90, 1, "mapped to 1", 0) : ""}
      ${gen === "height" ? rowRange("mask-h-low", "Low height", c.hLow, 0, 1, 0.01, "mapped to 0") : ""}
      ${gen === "height" ? rowRange("mask-h-high", "High height", c.hHigh, 0, 1, 0.01, "mapped to 1") : ""}
      ${gen === "curvature" ? rowRange("mask-curv-strength", "Strength", c.curvStrength, 0.5, 32, 0.5, "ridge and hollow contrast", 1) : ""}
      ${gen === "wetness" ? rowRange("mask-wet-radius", "Blur radius", c.wetRadius, 0, 16, 1, "cells", 0) : ""}
      ${gen === "noise" ? rowRange("mask-noise-seed", "Noise seed", c.noiseSeed, 1, 9999, 1, "", 0) : ""}
      ${gen === "noise" ? rowRange("mask-noise-freq", "Frequency", c.noiseFreq, 0.5, 16, 0.1, "cycles", 1) : ""}
      ${gen === "noise" ? rowRange("mask-noise-oct", "Octaves", c.noiseOct, 1, 12, 1, "", 0) : ""}
      ${gen === "noise" ? rowRange("mask-noise-lac", "Lacunarity", c.noiseLac, 1, 3, 0.05, "", 2) : ""}
      ${gen === "noise" ? rowRange("mask-noise-gain", "Gain", c.noiseGain, 0.05, 0.95, 0.05, "", 2) : ""}
      ${gen === "noise" ? rowRange("mask-noise-offset", "Offset", c.noiseOffset, -0.5, 0.5, 0.01, "added after normalization") : ""}
      ${gen === "painted" ? rowText("mask-painted-name", "Painted layer", c.paintedName, "existing painted mask layer name", 'maxlength="32" autocomplete="off" spellcheck="false"') : ""}
      ${gen === "painted" ? rowRange("mask-create-value", "Base value", c.createValue, 0, 1, 0.05, "filled before painting", 2) : ""}
      ${gen === "protect" ? rowRange("mask-protect-margin", "Corridor margin (m)", c.protectMargin, 0, 2000, 10, "extra width around rivers and roads", 0) : ""}
      ${gen === "protect" ? rowRange("mask-protect-feather", "Feather (m)", c.protectFeather, 0, 2000, 10, "protection fade distance", 0) : ""}
      <div class="tw-btn-row">
        <button class="s2-Button s2-Button--primary s2-Button--S" id="btn-mask-generate" type="button"><span data-icon="play"></span> Generate mask</button>
        ${gen === "painted" ? `<button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-mask-create" type="button">Create painted base</button>` : ""}
      </div>
    </div>
    <div class="tw-section">
      <div class="s2-Section-header"><span data-icon="gear"></span> Combine and edit</div>
      ${rowSelect("mask-op", "Operation", op, [["invert", "Invert (1 - a)"], ["blur", "Blur"], ["erode", "Erode (minimum)"], ["dilate", "Dilate (maximum)"], ["levels", "Levels"], ["combine", "Combine with second mask"]])}
      ${op === "blur" || op === "erode" || op === "dilate" ? rowRange("mask-op-radius", "Radius", c.opRadius, 0, 64, 1, "cells", 0) : ""}
      ${op === "levels" ? rowRange("mask-lv-in-low", "Input low", c.lvInLow, 0, 1, 0.01, "black point") : ""}
      ${op === "levels" ? rowRange("mask-lv-in-high", "Input high", c.lvInHigh, 0, 1, 0.01, "white point") : ""}
      ${op === "levels" ? rowRange("mask-lv-gamma", "Gamma", c.lvGamma, 0.1, 4, 0.05, "") : ""}
      ${op === "levels" ? rowRange("mask-lv-out-low", "Output low", c.lvOutLow, 0, 1, 0.01, "") : ""}
      ${op === "levels" ? rowRange("mask-lv-out-high", "Output high", c.lvOutHigh, 0, 1, 0.01, "") : ""}
      ${op === "combine" ? rowSelect("mask-comb-mode", "Combine mode", c.combMode, [["add", "Add"], ["multiply", "Multiply"], ["min", "Min"], ["max", "Max"], ["subtract", "Subtract"], ["screen", "Screen"]]) : ""}
      ${op === "combine" ? rowRange("mask-comb-amount", "Amount", c.combAmount, 0, 1, 0.05, "0 keeps a, 1 uses the combined value") : ""}
      ${op === "combine" ? rowSelect("mask-op-b", "Mask B", c.opBLayer || (names[0] || ""), opBOptions, "second input mask") : ""}
      ${rowText("mask-op-target", "Store as", c.opTarget, "empty overwrites the active mask", 'maxlength="32" autocomplete="off" spellcheck="false" placeholder="overwrite active mask"')}
      <div class="tw-btn-row">
        <button class="s2-Button s2-Button--primary s2-Button--S" id="btn-mask-op" type="button"><span data-icon="play"></span> Apply operation</button>
      </div>
      <div class="s2-Section-header"><span data-icon="gear"></span> Paint dab</div>
      ${rowRange("mask-paint-x", "X", c.paintX, 0, 1, 0.01, "0 left … 1 right")}
      ${rowRange("mask-paint-y", "Y", c.paintY, 0, 1, 0.01, "0 top … 1 bottom")}
      ${rowRange("mask-paint-radius", "Radius", c.paintRadius, 0.01, 0.5, 0.01, "fraction of the tile")}
      ${rowRange("mask-paint-strength", "Strength", c.paintStrength, 0, 1, 0.05, "")}
      ${rowRange("mask-paint-value", "Value", c.paintValue, 0, 1, 0.05, "target value", 2)}
      ${rowSelect("mask-paint-layer", "Paint into", paintLayer, paintOptions, "painted mask layer")}
      <div class="tw-btn-row">
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-mask-paint" type="button"><span data-icon="gear"></span> Paint dab</button>
      </div>
    </div>
    <div class="tw-section">
      <div class="s2-Section-header"><span data-icon="table"></span> Splat weights</div>
      <p class="s2-Section-note">Splat weights use <code>terrane-core</code>'s <code>SplatMap</code>: one normalized weight plane per material, assigned from a mask layer (or the whole field) and painted with soft dabs. Assigning creates the default grass, rock, sand and snow materials when no splat exists yet.</p>
      ${rowSelect("splat-material", "Material", sc.material, mats.map((m) => [m, m]), `${mats.length} material${mats.length === 1 ? "" : "s"}`)}
      ${rowSelect("splat-mask", "From mask", sc.fromMask, [["", "(whole field)"]].concat(names.map((n) => [n, n])), "or the whole field")}
      ${rowRange("splat-weight", "Weight", sc.weight, 0, 1, 0.05, "at mask value 1.0")}
      <div class="s2-Field-row tw-row-toggle"><label for="splat-replace">Replace other materials (otherwise add)</label><input class="s2-Switch" type="checkbox" id="splat-replace"${sc.replace ? " checked" : ""}></div>
      <div class="tw-btn-row">
        <button class="s2-Button s2-Button--primary s2-Button--S" id="btn-splat-assign" type="button"><span data-icon="play"></span> Assign to material</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-splat-preview" type="button"><span data-icon="image"></span> Preview splat</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-splat-init" type="button">Reset splat</button>
      </div>
      <div class="s2-Field-row tw-row-toggle"><label for="splat-preview-plane">Preview the selected material plane only</label><input class="s2-Switch" type="checkbox" id="splat-preview-plane"${sc.previewPlane ? " checked" : ""}></div>
      ${rowText("splat-new-material", "New material", sc.newMaterial, "adds an empty weight plane", 'maxlength="32" autocomplete="off" spellcheck="false" placeholder="e.g. mud"')}
      <div class="tw-btn-row">
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-splat-add" type="button">Add material</button>
      </div>
      <div class="s2-Section-header"><span data-icon="download"></span> 8-bit splat PNG export</div>
      <p class="s2-Section-note">Written by <code>terrane-core</code> as 8-bit PNG: the preview is RGB8 (combined material colours) and the material plane is grayscale8 (that material's weights). The export buffer counts toward the 1,024 MiB resident plan, like every other export.</p>
      <div class="tw-btn-row">
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-splat-export" type="button"><span data-icon="download"></span> Splat preview PNG (8-bit)</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-splat-export-plane" type="button"><span data-icon="download"></span> Material plane PNG (8-bit)</button>
      </div>
      <p class="s2-Section-note">Mask layers and the splat map are saved in <code>.terrane</code> (envelope 7, schema v2) and <code>.tses</code> (version 3) files with undo snapshots and are cleared when the terrain grid is replaced. A 4096² local slot save with masks held is refused before encoding to stay inside the 1,024 MiB resident memory budget; the desktop app keeps its own masks and material layers.</p>
    </div>`;

  $("mask-active").addEventListener("change", (ev) => { c.active = ev.target.value; renderMasksPanel(); });
  $("btn-mask-preview").addEventListener("click", () => doMaskPreview());
  $("btn-mask-back-map").addEventListener("click", () => { state.auxPreview = null; if (state.view !== "map") switchView("map"); else refreshMap(); renderMasksPanel(); });
  $("btn-mask-delete").addEventListener("click", () => doMaskDelete());
  $("mask-gen").addEventListener("change", (ev) => { const v = ev.target.value; if (!c.name || c.name === c.generator) c.name = v; c.generator = v; renderMasksPanel(); });
  $("mask-name").addEventListener("input", (ev) => { c.name = ev.target.value; });
  if ($("mask-slope-min")) bindRange("mask-slope-min", c, "slopeMin", 0);
  if ($("mask-slope-max")) bindRange("mask-slope-max", c, "slopeMax", 0);
  if ($("mask-h-low")) bindRange("mask-h-low", c, "hLow");
  if ($("mask-h-high")) bindRange("mask-h-high", c, "hHigh");
  if ($("mask-curv-strength")) bindRange("mask-curv-strength", c, "curvStrength", 1);
  if ($("mask-wet-radius")) bindRange("mask-wet-radius", c, "wetRadius", 0);
  if ($("mask-noise-seed")) bindRange("mask-noise-seed", c, "noiseSeed", 0);
  if ($("mask-noise-freq")) bindRange("mask-noise-freq", c, "noiseFreq", 1);
  if ($("mask-noise-oct")) bindRange("mask-noise-oct", c, "noiseOct", 0);
  if ($("mask-noise-lac")) bindRange("mask-noise-lac", c, "noiseLac", 2);
  if ($("mask-noise-gain")) bindRange("mask-noise-gain", c, "noiseGain", 2);
  if ($("mask-noise-offset")) bindRange("mask-noise-offset", c, "noiseOffset");
  if ($("mask-painted-name")) $("mask-painted-name").addEventListener("input", (ev) => { c.paintedName = ev.target.value; });
  if ($("mask-create-value")) bindRange("mask-create-value", c, "createValue");
  if ($("mask-protect-margin")) bindRange("mask-protect-margin", c, "protectMargin", 0);
  if ($("mask-protect-feather")) bindRange("mask-protect-feather", c, "protectFeather", 0);
  $("btn-mask-generate").addEventListener("click", () => doMaskGenerate());
  if ($("btn-mask-create")) $("btn-mask-create").addEventListener("click", () => doMaskCreate());
  $("mask-op").addEventListener("change", (ev) => { c.op = ev.target.value; renderMasksPanel(); });
  if ($("mask-op-radius")) bindRange("mask-op-radius", c, "opRadius", 0);
  if ($("mask-lv-in-low")) bindRange("mask-lv-in-low", c, "lvInLow");
  if ($("mask-lv-in-high")) bindRange("mask-lv-in-high", c, "lvInHigh");
  if ($("mask-lv-gamma")) bindRange("mask-lv-gamma", c, "lvGamma");
  if ($("mask-lv-out-low")) bindRange("mask-lv-out-low", c, "lvOutLow");
  if ($("mask-lv-out-high")) bindRange("mask-lv-out-high", c, "lvOutHigh");
  if ($("mask-comb-mode")) $("mask-comb-mode").addEventListener("change", (ev) => { c.combMode = ev.target.value; });
  if ($("mask-comb-amount")) bindRange("mask-comb-amount", c, "combAmount");
  if ($("mask-op-b")) $("mask-op-b").addEventListener("change", (ev) => { c.opBLayer = ev.target.value; });
  $("mask-op-target").addEventListener("input", (ev) => { c.opTarget = ev.target.value; });
  $("btn-mask-op").addEventListener("click", () => doMaskOp());
  bindRange("mask-paint-x", c, "paintX");
  bindRange("mask-paint-y", c, "paintY");
  bindRange("mask-paint-radius", c, "paintRadius");
  bindRange("mask-paint-strength", c, "paintStrength");
  bindRange("mask-paint-value", c, "paintValue");
  $("mask-paint-layer").addEventListener("change", (ev) => { c.paintLayer = ev.target.value; });
  $("btn-mask-paint").addEventListener("click", () => doMaskPaint());

  $("splat-material").addEventListener("change", (ev) => { sc.material = ev.target.value; renderMasksPanel(); });
  $("splat-mask").addEventListener("change", (ev) => { sc.fromMask = ev.target.value; });
  bindRange("splat-weight", sc, "weight");
  $("splat-replace").addEventListener("change", (ev) => { sc.replace = ev.target.checked; });
  $("splat-preview-plane").addEventListener("change", (ev) => { sc.previewPlane = ev.target.checked; });
  $("btn-splat-assign").addEventListener("click", () => doSplatAssign());
  $("btn-splat-preview").addEventListener("click", () => doSplatPreview());
  $("btn-splat-init").addEventListener("click", () => doSplatInit());
  $("splat-new-material").addEventListener("input", (ev) => { sc.newMaterial = ev.target.value; });
  $("btn-splat-add").addEventListener("click", () => doSplatAdd());
  $("btn-splat-export").addEventListener("click", () => exportSplat("preview"));
  $("btn-splat-export-plane").addEventListener("click", () => exportSplat("plane"));
}


// ---------------------------------------------------------------------------
// Colour and textures: shared-core albedo stack, PNG textures, baked channels.
// ---------------------------------------------------------------------------
function applyAlbedoResult(res) {
  if (res.albedoView) state.albedoView = res.albedoView;
  if (res.masks !== undefined) state.aux.masks = res.masks;
  if (res.active !== undefined) state.aux.active = res.active;
  if (res.splat !== undefined) state.aux.splat = res.splat;
  if (res.maskBytes !== undefined) state.aux.maskBytes = res.maskBytes;
  if (res.splatBytes !== undefined) state.aux.splatBytes = res.splatBytes;
  if (res.message) state.aux.lastMessage = res.message;
  state.aux.lastRefused = "";
  if (res.preview && res.raster) {
    state.auxPreview = { kind: "albedo", name: res.previewChannel || "albedo", plane: "" };
    state.mapData = { width: res.previewWidth, height: res.previewHeight, raster: res.raster };
    uploadMapTexture();
    if (state.view !== "map") switchView("map");
    else { $("canvas-msg").hidden = true; draw(); }
  }
  if (res.message) setMessage(res.message);
  if (state.stats) {
    state.stats.maskCount = state.aux.masks.length;
    state.stats.maskNames = state.aux.masks.map((m) => m.name);
    state.stats.maskBytes = state.aux.maskBytes;
    state.stats.hasSplat = Boolean(state.aux.splat);
  }
  updateLayerCards();
  if (!state.persist.suppress) schedulePersist();
}

async function albedoCall(payload, label) {
  if (!state.ready) { setMessage("Generate terrain first", true); return null; }
  setBusy(label + "…");
  await new Promise((r) => setTimeout(r, 20));
  try {
    const t0 = performance.now();
    const res = await state.engine.albedo(payload);
    state.lastMs = performance.now() - t0;
    applyAlbedoResult(res);
    return res;
  } catch (err) {
    state.aux.lastRefused = String((err && err.message) || err);
    setMessage(state.aux.lastRefused, true);
    return null;
  } finally {
    setBusy(null);
    if (state.panel === "colour") renderColourPanel();
  }
}

async function refreshAlbedo() {
  if (!state.ready) return;
  try {
    const res = await state.engine.albedo({ action: "status" });
    applyAlbedoResult(res);
    if (state.panel === "colour") renderColourPanel();
  } catch (err) {
    setMessage(String((err && err.message) || err), true);
  }
}

function albedoLayerSummary(l) {
  const k = l.kindData || {};
  if (l.kind === "colour") return `colour ${(k.color || []).map((v) => Number(v).toFixed(2)).join(", ")}`;
  if (l.kind === "slope") return `slope ${k.min_deg}..${k.max_deg}° · colour ${(k.color || []).map((v) => Number(v).toFixed(2)).join(", ")}`;
  if (l.kind === "height") return `height ${k.low}..${k.high} · colour ${(k.color || []).map((v) => Number(v).toFixed(2)).join(", ")}`;
  if (l.kind === "noise") return `noise seed ${k.seed} · ${k.frequency} cycles · ${k.octaves} oct`;
  if (l.kind === "splat_mask") return `splat material ${k.material}`;
  if (l.kind === "texture") return `texture ${k.texture} · tiling ${k.tiling} · scale ${k.scale} · rotation ${k.rotation_deg}° · triplanar ${k.triplanar ? "on" : "off"}`;
  return l.kind;
}

function renderColourPanel(body = $("panel-body")) {
  const av = state.albedoView;
  const layers = av ? av.layers : [];
  const textures = av ? av.textures : [];
  const c = state.albedoCfg;
  const texOpts = (kind, selected) => textures.filter((t) => t.kind === kind).map((t) => `<option value="${esc(t.name)}"${t.name === selected ? " selected" : ""}>${esc(t.name)} (${t.width}×${t.height})</option>`).join("");
  const rows = layers.map((l, i) => `<div class="s2-ListItem tw-mat-row" data-albedo-row="${esc(l.name)}">
      <div class="tw-mat-info">
        <strong>${esc(l.name)}</strong>${l.enabled ? "" : " (off)"} · ${esc(l.kind)} · blend ${esc(l.blend)}
        <div class="tw-mat-detail">${esc(albedoLayerSummary(l))}</div>
        <div class="tw-btn-row">
          <label class="s2-Field-label" for="alb-op-${i}">Opacity</label>
          <input class="s2-NumberField tw-num" id="alb-op-${i}" data-albedo-opacity="${esc(l.name)}" type="number" min="0" max="1" step="0.05" value="${Number(l.opacity).toFixed(2)}">
          <label class="s2-Field-label" for="alb-blend-${i}">Blend</label>
          <select class="s2-Picker-input" id="alb-blend-${i}" data-albedo-blend="${esc(l.name)}">${["normal", "multiply", "add", "screen", "overlay"].map((m) => `<option value="${m}"${l.blend === m ? " selected" : ""}>${m}</option>`).join("")}</select>
          <label class="s2-SwitchField"><input class="s2-Switch" type="checkbox" data-albedo-enabled="${esc(l.name)}"${l.enabled ? " checked" : ""}><span>On</span></label>
        </div>
      </div>
      <div class="tw-btn-row">
        <button class="s2-Button s2-Button--secondary s2-Button--S" type="button" data-albedo-action="up" data-albedo-name="${esc(l.name)}"${i === 0 ? " disabled" : ""} aria-label="Move ${esc(l.name)} up">Move up</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" type="button" data-albedo-action="down" data-albedo-name="${esc(l.name)}"${i === layers.length - 1 ? " disabled" : ""} aria-label="Move ${esc(l.name)} down">Move down</button>
        <button class="s2-Button s2-Button--negative s2-Button--S" type="button" data-albedo-action="remove" data-albedo-name="${esc(l.name)}">Remove</button>
      </div>
    </div>`).join("");
  const texRows = textures.map((t) => `<div class="s2-ListItem tw-mat-row" data-albedo-texture="${esc(t.name)}">
      <div class="tw-mat-info"><strong>${esc(t.name)}</strong> · ${esc(t.kind)} · ${t.width}×${t.height} · ${Number(t.bytes).toLocaleString("en-US")} bytes RGBA8</div>
      <button class="s2-Button s2-Button--negative s2-Button--S" type="button" data-albedo-texture-remove="${esc(t.name)}">Remove</button>
    </div>`).join("");
  const plan = av ? av.plan : null;
  body.innerHTML = `
    <div class="tw-section" id="colour-panel">
      <div class="s2-Section-header"><span data-icon="image"></span> Colour and texture stack</div>
      <p class="s2-Section-note">The stack uses the shared <code>terrane-core</code> <code>AlbedoLayer</code> kinds: colour, slope, height, noise, splat mask and PNG texture. <code>bake_color</code> produces albedo, roughness and normal channels; layers, mapping parameters and texture pixels are saved in <code>.terrane</code>.</p>
      ${av ? `<div class="s2-InlineAlert tw-info-box" id="albedo-digest">Digest ${esc(av.digest)} · ${layers.length} layer(s) · ${textures.length} texture(s) · ${Number(av.textureBytes).toLocaleString("en-US")} bytes of texture pixels · bake ${Number(av.bakeBytes).toLocaleString("en-US")} bytes${plan ? ` · plan ${(plan.peakBytes / 1048576).toFixed(1)} / ${(plan.budgetBytes / 1048576).toFixed(0)} MiB` : ""}</div>` : `<div class="s2-InlineAlert tw-info-box" id="albedo-digest">No colour stack loaded yet: open the panel after a terrain exists.</div>`}
      <div class="tw-btn-row">
        <label class="s2-Field-label" for="albedo-channel">Channel</label>
        <select class="s2-Picker-input" id="albedo-channel">${["albedo", "roughness", "normal"].map((m) => `<option value="${m}"${c.channel === m ? " selected" : ""}>${m}</option>`).join("")}</select>
        <button class="s2-Button s2-Button--primary s2-Button--S" id="btn-albedo-preview" type="button"><span data-icon="image"></span>Preview channel on map</button>
        <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-albedo-refresh" type="button"><span data-icon="sync"></span>Refresh</button>
      </div>
      ${layers.length ? `<div class="tw-section" id="albedo-layers">${rows}</div>` : `<div class="s2-Section-note" id="albedo-empty">No albedo layers yet. Add a colour layer below.</div>`}
    </div>
    <div class="tw-section" id="albedo-add-section">
      <div class="s2-Section-header"><span data-icon="plus"></span> Add an albedo layer</div>
      <div class="s2-Field tw-row"><label class="s2-Field-label" for="albedo-new-name">Layer name</label><input class="s2-TextField" id="albedo-new-name" type="text" maxlength="32" value="${esc(c.newName)}" placeholder="e.g. grass" autocomplete="off" spellcheck="false"></div>
      <div class="s2-Field tw-row"><label class="s2-Field-label" for="albedo-new-kind">Kind</label><select class="s2-Picker-input" id="albedo-new-kind">${[["colour", "Colour"], ["slope", "Slope"], ["height", "Height"], ["noise", "Noise"], ["splat-mask", "Splat mask"], ["texture", "PNG texture"]].map(([v, l]) => `<option value="${v}"${c.newKind === v ? " selected" : ""}>${l}</option>`).join("")}</select></div>
      <div class="s2-Field tw-row"><label class="s2-Field-label" for="albedo-new-texture">Albedo texture</label><select class="s2-Picker-input" id="albedo-new-texture">${texOpts("albedo", c.newTexture) || "<option value=\"\">Import an albedo PNG first</option>"}</select></div>
      <div class="tw-grid">
        <div class="s2-Field tw-row"><label class="s2-Field-label" for="albedo-new-tiling">Tiling</label><input class="s2-NumberField tw-num" id="albedo-new-tiling" type="number" min="0.01" max="64" step="0.25" value="${c.newTiling}"></div>
        <div class="s2-Field tw-row"><label class="s2-Field-label" for="albedo-new-scale">Scale</label><input class="s2-NumberField tw-num" id="albedo-new-scale" type="number" min="0.01" max="32" step="0.25" value="${c.newScale}"></div>
        <div class="s2-Field tw-row"><label class="s2-Field-label" for="albedo-new-rotation">Rotation°</label><input class="s2-NumberField tw-num" id="albedo-new-rotation" type="number" min="-360" max="360" step="5" value="${c.newRotation}"></div>
      </div>
      <div class="tw-row-toggle"><label class="s2-SwitchField"><input class="s2-Switch" id="albedo-new-triplanar" type="checkbox"${c.newTriplanar ? " checked" : ""}><span>Triplanar projection on steep faces</span></label></div>
      <div class="tw-btn-row"><button class="s2-Button s2-Button--primary s2-Button--S" id="btn-albedo-add" type="button"><span data-icon="plus"></span>Add albedo layer</button></div>
    </div>
    <div class="tw-section" id="albedo-texture-section">
      <div class="s2-Section-header"><span data-icon="download"></span> PNG textures</div>
      <p class="s2-Section-note">PNG bytes are decoded by the shared <code>terrane-core</code> decoder and stored in the project as RGBA8. Pick a PNG, a channel kind and an optional name; it is saved in <code>.terrane</code> and counted in the 1,024 MiB resident plan.</p>
      <div class="s2-Field tw-row"><label class="s2-Field-label" for="albedo-texture-file">PNG file</label><input class="s2-TextField" id="albedo-texture-file" type="file" accept="image/png,.png"></div>
      <div class="tw-grid">
        <div class="s2-Field tw-row"><label class="s2-Field-label" for="albedo-texture-kind">Kind</label><select class="s2-Picker-input" id="albedo-texture-kind">${["albedo", "roughness", "normal"].map((k) => `<option value="${k}"${c.textureKind === k ? " selected" : ""}>${k}</option>`).join("")}</select></div>
        <div class="s2-Field tw-row"><label class="s2-Field-label" for="albedo-texture-name">Name (optional)</label><input class="s2-TextField" id="albedo-texture-name" type="text" maxlength="32" value="${esc(c.textureName)}" placeholder="from file name" autocomplete="off" spellcheck="false"></div>
      </div>
      ${textures.length ? `<div class="tw-section" id="albedo-textures">${texRows}</div>` : `<div class="s2-Section-note" id="albedo-textures-empty">No textures imported yet.</div>`}
    </div>
    <div class="tw-section" id="albedo-channels">
      <div class="s2-Section-header"><span data-icon="gear"></span> Material channels</div>
      <p class="s2-Section-note">Roughness base and texture, plus optional normal texture, feed the core <code>MaterialMaps</code> bake. The preview buttons draw the baked channel in the Map view.</p>
      <div class="tw-grid">
        <div class="s2-Field tw-row"><label class="s2-Field-label" for="albedo-rough-base">Roughness base</label><input class="s2-NumberField tw-num" id="albedo-rough-base" type="number" min="0" max="1" step="0.05" value="${av ? Number(av.roughness.base).toFixed(2) : "0.55"}"></div>
        <div class="s2-Field tw-row"><label class="s2-Field-label" for="albedo-rough-strength">Roughness strength</label><input class="s2-NumberField tw-num" id="albedo-rough-strength" type="number" min="0" max="4" step="0.1" value="${av ? Number(av.roughness.strength).toFixed(2) : "0.50"}"></div>
        <div class="s2-Field tw-row"><label class="s2-Field-label" for="albedo-normal-strength">Normal strength</label><input class="s2-NumberField tw-num" id="albedo-normal-strength" type="number" min="0" max="4" step="0.1" value="${av ? Number(av.normal.strength).toFixed(2) : "1.00"}"></div>
      </div>
      <div class="tw-grid">
        <div class="s2-Field tw-row"><label class="s2-Field-label" for="albedo-rough-texture">Roughness texture</label><select class="s2-Picker-input" id="albedo-rough-texture"><option value="">None</option>${texOpts("roughness", av && av.roughness.texture ? av.roughness.texture : "")}</select></div>
        <div class="s2-Field tw-row"><label class="s2-Field-label" for="albedo-normal-texture">Normal texture</label><select class="s2-Picker-input" id="albedo-normal-texture"><option value="">None</option>${texOpts("normal", av && av.normal.texture ? av.normal.texture : "")}</select></div>
      </div>
      <div class="tw-btn-row"><button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-albedo-channels" type="button"><span data-icon="check"></span>Apply channel settings</button></div>
    </div>`;

  const nameInput = $("albedo-new-name");
  if (nameInput) nameInput.addEventListener("input", (ev) => { c.newName = ev.target.value; });
  $("albedo-new-kind").addEventListener("change", (ev) => { c.newKind = ev.target.value; });
  $("albedo-new-texture").addEventListener("change", (ev) => { c.newTexture = ev.target.value; });
  $("albedo-new-tiling").addEventListener("input", (ev) => { c.newTiling = Number(ev.target.value); });
  $("albedo-new-scale").addEventListener("input", (ev) => { c.newScale = Number(ev.target.value); });
  $("albedo-new-rotation").addEventListener("input", (ev) => { c.newRotation = Number(ev.target.value); });
  $("albedo-new-triplanar").addEventListener("change", (ev) => { c.newTriplanar = ev.target.checked; });
  $("albedo-channel").addEventListener("change", (ev) => { c.channel = ev.target.value; });
  $("albedo-texture-kind").addEventListener("change", (ev) => { c.textureKind = ev.target.value; });
  $("albedo-texture-name").addEventListener("input", (ev) => { c.textureName = ev.target.value; });
  $("btn-albedo-preview").addEventListener("click", () => albedoCall({ action: "preview", channel: c.channel }, "Baking material channel"));
  $("btn-albedo-refresh").addEventListener("click", () => refreshAlbedo());
  $("btn-albedo-add").addEventListener("click", () => {
    const payload = { action: "add-layer", kind: c.newKind };
    if ((c.newName || "").trim()) payload.name = c.newName.trim();
    if (c.newKind === "texture") {
      payload.texture = c.newTexture || (textures.find((t) => t.kind === "albedo") || {}).name || "";
      payload.tiling = c.newTiling;
      payload.scale = c.newScale;
      payload.rotationDeg = c.newRotation;
      payload.triplanar = Boolean(c.newTriplanar);
    }
    if (c.newKind === "splat-mask" && state.aux.splat && state.aux.splat.materials.length) payload.material = state.aux.splat.materials[0];
    albedoCall(payload, "Adding albedo layer").then((res) => { if (res) { c.newName = ""; renderColourPanel(); } });
  });
  $("btn-albedo-channels").addEventListener("click", () => {
    albedoCall({
      action: "channels",
      roughnessBase: Number($("albedo-rough-base").value),
      roughnessStrength: Number($("albedo-rough-strength").value),
      normalStrength: Number($("albedo-normal-strength").value),
      roughnessTexture: $("albedo-rough-texture").value,
      normalTexture: $("albedo-normal-texture").value,
    }, "Updating material channels");
  });
  $("albedo-texture-file").addEventListener("change", async (ev) => {
    const file = ev.target.files && ev.target.files[0];
    if (!file) return;
    const stem = (c.textureName || file.name.replace(/\.png$/i, "") || "texture").replace(/[^a-zA-Z0-9_-]/g, "_").slice(0, 32);
    try {
      const bytes = new Uint8Array(await file.arrayBuffer());
      setBusy("Importing PNG texture…");
      await new Promise((r) => setTimeout(r, 20));
      const t0 = performance.now();
      const res = await state.engine.albedoImport(bytes, { name: stem, kind: c.textureKind });
      state.lastMs = performance.now() - t0;
      applyAlbedoResult(res);
      c.textureName = "";
      if (state.panel === "colour") renderColourPanel();
    } catch (err) {
      state.aux.lastRefused = String((err && err.message) || err);
      setMessage(state.aux.lastRefused, true);
      if (state.panel === "colour") renderColourPanel();
    } finally {
      setBusy(null);
    }
  });
  for (const b of body.querySelectorAll("[data-albedo-texture-remove]")) {
    b.addEventListener("click", () => albedoCall({ action: "remove-texture", name: b.dataset.albedoTextureRemove }, "Removing texture"));
  }
  for (const sel of body.querySelectorAll("[data-albedo-blend]")) {
    sel.addEventListener("change", () => albedoCall({ action: "update-layer", name: sel.dataset.albedoBlend, blend: sel.value }, "Setting albedo blend mode"));
  }
  for (const inp of body.querySelectorAll("[data-albedo-opacity]")) {
    inp.addEventListener("change", () => albedoCall({ action: "update-layer", name: inp.dataset.albedoOpacity, opacity: Number(inp.value) }, "Setting layer opacity"));
  }
  for (const chk of body.querySelectorAll("[data-albedo-enabled]")) {
    chk.addEventListener("change", () => albedoCall({ action: "update-layer", name: chk.dataset.albedoEnabled, enabled: chk.checked }, "Updating albedo layer"));
  }
  for (const b of body.querySelectorAll("[data-albedo-action]")) {
    b.addEventListener("click", () => {
      const name = b.dataset.albedoName;
      const act = b.dataset.albedoAction;
      const idx = layers.findIndex((l) => l.name === name);
      if (act === "up") albedoCall({ action: "move-layer", name, to: Math.max(0, idx - 1) }, "Moving albedo layer");
      else if (act === "down") albedoCall({ action: "move-layer", name, to: Math.min(layers.length - 1, idx + 1) }, "Moving albedo layer");
      else if (act === "remove") albedoCall({ action: "remove-layer", name }, "Removing albedo layer");
    });
  }
}

// ---------------------------------------------------------------------------
// Panels
// ---------------------------------------------------------------------------
const PANEL_META = {
  generate: { title: "Generate", icon: "image", chip: "terrane-core" },
  erosion: { title: "Erosion", icon: "zap", chip: "hydraulic + thermal" },
  brush: { title: "Brush", icon: "gear", chip: "paint height" },
  paths: { title: "Rivers, roads and pads", icon: "code", chip: "paths · pads · masks" },
  objects: { title: "Objects and CSG", icon: "file-binary", chip: "core CSG" },
  views: { title: "Views and maps", icon: "table", chip: "WebGL" },
  masks: { title: "Masks and splat", icon: "table", chip: "masks · splat PNG8" },
  materials: { title: "Material layers", icon: "image", chip: "core weights · shared" },
  colour: { title: "Colour and textures", icon: "image", chip: "core albedo · bake" },
  export: { title: "Export", icon: "download", chip: "PNG · TIFF · OBJ · project" },
  library: { title: "Project library", icon: "book", chip: "folders · tags · slots" },
  graph: { title: "Node graph", icon: "gear", chip: "shared core · terrane-core graph" },
};

function rowRange(id, label, value, min, max, step, hint = "", digits = 2) {
  return `<div class="s2-Field tw-row">
    <div class="s2-Field-head"><label class="s2-Field-label" for="${id}">${label}</label><span class="s2-Field-hint">${hint}</span></div>
    <div class="s2-Field-controls">
      <input class="s2-Slider tw-range" type="range" id="${id}" data-bind="num" min="${min}" max="${max}" step="${step}" value="${value}" aria-label="${label}">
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
function rowText(id, label, value, hint = "", extra = "") {
  return `<div class="s2-Field tw-row">
    <div class="s2-Field-head"><label class="s2-Field-label" for="${id}">${label}</label><span class="s2-Field-hint">${hint}</span></div>
    <div class="s2-Field-controls s2-Field-controls--single"><input class="s2-TextField" type="text" id="${id}" ${extra} value="${esc(value)}"></div>
  </div>`;
}
function paintSliderFill(range) {
  const min = Number(range.min || 0);
  const max = Number(range.max || 100);
  const v = Number(range.value);
  const pct = max > min ? Math.min(100, Math.max(0, ((v - min) / (max - min)) * 100)) : 0;
  range.style.setProperty("--s2-slider-fill", pct.toFixed(2) + "%");
}

function bindRange(id, obj, key, digits = 2) {
  const range = $(id);
  const num = $(id + "-n");
  if (!range || !num) return;
  const set = (v) => {
    const n = Number(v);
    if (!Number.isFinite(n)) return;
    obj[key] = n;
    range.value = String(n);
    num.value = String(n);
    paintSliderFill(range);
  };
  paintSliderFill(range);
  range.addEventListener("input", () => set(range.value));
  num.addEventListener("change", () => set(num.value));
}

// ---------------------------------------------------------------------------
// Project library panel: folders and tags over the named local save slots.
// Built on the shared S2 primitives (Card, TextField, SearchField, Picker,
// Button, ActionButton, Badge, InlineAlert). All changes go through persist.js
// so they land in IndexedDB atomically next to the slot names.
// ---------------------------------------------------------------------------
function showLibraryError(text) {
  state.library.error = text || "";
  const el = $("lib-error");
  if (!el) return;
  el.hidden = !text;
  el.textContent = text ? `Library: ${text}` : "";
}

function libraryFolderOptions(folders) {
  return [["all", "All folders"], ["unfiled", "Unfiled"], ...folders.map((f) => [f.id, f.name])];
}

function renderLibrarySlotCard(s) {
  const p = state.persist;
  const folders = state.library.folders;
  const active = s.slot === p.slot;
  const opts = [`<option value=""${s.folderId ? "" : " selected"}>Unfiled</option>`, ...folders.map((f) => `<option value="${esc(f.id)}"${s.folderId === f.id ? " selected" : ""}>${esc(f.name)}</option>`)].join("");
  const tags = s.tags.length
    ? s.tags.map((t) => `<span class="s2-Badge s2-Badge--info tw-lib-tag">${esc(t)}<button class="s2-ActionButton s2-ActionButton--S" type="button" data-lib-action="tag-remove" data-slot="${s.slot}" data-tag="${esc(t)}" aria-label="Remove tag ${esc(t)}">${icon("x", 12)}</button></span>`).join("")
    : `<span class="tw-lib-no-tags">No tags</span>`;
  return `<div class="s2-Card tw-lib-slot${active ? " is-active" : ""}" data-slot-card="${s.slot}" data-folder="${s.folderId || "unfiled"}">
    <div class="tw-lib-slot-head">
      <input class="s2-TextField tw-lib-slot-name" type="text" id="lib-slot-name-${s.slot}" maxlength="64" value="${esc(s.name)}" aria-label="Slot name for slot ${s.slot}" autocomplete="off" spellcheck="false">
      <button class="s2-Button s2-Button--secondary s2-Button--S" type="button" data-lib-action="slot-rename" data-slot="${s.slot}">Rename</button>
    </div>
    <div class="tw-lib-slot-meta">${esc(slotSummaryText(s))}${active ? ` · <span class="s2-Badge s2-Badge--accent">active</span>` : ""}</div>
    ${slotLayersHtml(s)}
    <div class="tw-lib-slot-row">
      <label class="s2-Field-label" for="lib-slot-folder-${s.slot}">Folder</label>
      <div class="s2-Picker"><select class="s2-Picker-input lib-slot-folder" id="lib-slot-folder-${s.slot}" data-slot="${s.slot}" aria-label="Folder for ${esc(s.name)}">${opts}</select></div>
    </div>
    <div class="tw-lib-tags">${tags}</div>
    <div class="tw-lib-tag-row">
      <input class="s2-TextField" type="text" id="lib-tag-input-${s.slot}" maxlength="32" placeholder="Add tag" aria-label="Add a tag to ${esc(s.name)}" autocomplete="off" spellcheck="false">
      <button class="s2-Button s2-Button--secondary s2-Button--S" type="button" data-lib-action="tag-add" data-slot="${s.slot}">Add tag</button>
    </div>
    <div class="tw-btn-row">
      <button class="s2-Button s2-Button--secondary s2-Button--S" type="button" data-lib-action="slot-open" data-slot="${s.slot}"${active ? " disabled" : ""}${s.empty ? " disabled" : ""}>Open slot</button>
      <button class="s2-Button s2-Button--secondary s2-Button--S" type="button" data-lib-action="slot-delete" data-slot="${s.slot}">${icon("trash", 16)} Delete slot</button>
    </div>
  </div>`;
}

// Update only the dynamic lists and filters, so typing in the search field
// keeps focus and the caret.
function renderLibraryLists() {
  const lib = state.library;
  const p = state.persist;
  const folders = lib.folders;
  const slots = p.slots || [];
  const f = lib.filter;
  const tags = allTags(slots);
  if (f.tag && !tags.some((t) => t.toLowerCase() === f.tag.toLowerCase())) f.tag = "";
  const folderSel = $("lib-folder-filter");
  if (folderSel) {
    const opts = libraryFolderOptions(folders).map(([v, l]) => `<option value="${esc(v)}"${v === f.folder ? " selected" : ""}>${esc(l)}</option>`).join("");
    if (folderSel.innerHTML !== opts) folderSel.innerHTML = opts;
    folderSel.value = f.folder;
  }
  const tagSel = $("lib-tag-filter");
  if (tagSel) {
    const opts = [["", "Any tag"], ...tags.map((t) => [t, t])].map(([v, l]) => `<option value="${esc(v)}"${v === f.tag ? " selected" : ""}>${esc(l)}</option>`).join("");
    if (tagSel.innerHTML !== opts) tagSel.innerHTML = opts;
    tagSel.value = f.tag;
  }
  const counts = folderCounts(slots);
  const fl = $("lib-folder-list");
  if (fl) {
    if (!p.supported) fl.innerHTML = `<div class="s2-InlineAlert">Local save is unavailable in this browser (no IndexedDB).</div>`;
    else if (!folders.length) fl.innerHTML = `<div class="s2-InlineAlert">No folders yet. Type a folder name above and choose <strong>Add folder</strong>.</div>`;
    else {
      fl.innerHTML = folders.map((x) => {
        const n = counts.get(x.id) || 0;
        const editing = lib.editingFolder === x.id;
        return `<div class="tw-lib-folder" data-folder-row="${esc(x.id)}">
          <div class="tw-lib-folder-line">
            <span class="tw-lib-folder-name">${esc(x.name)}</span>
            <span class="tw-lib-folder-count">${n} slot${n === 1 ? "" : "s"}</span>
          </div>
          <div class="tw-lib-folder-actions">
            <button class="s2-Button s2-Button--secondary s2-Button--S" type="button" data-lib-action="folder-edit" data-id="${esc(x.id)}"${editing ? " disabled" : ""}>Rename</button>
            <button class="s2-Button s2-Button--secondary s2-Button--S" type="button" data-lib-action="folder-delete" data-id="${esc(x.id)}">${icon("trash", 16)} Delete</button>
          </div>
        </div>`;
      }).join("");
    }
  }
  const sl = $("lib-slot-list");
  if (sl) {
    const shown = filterSlots(slots, f);
    sl.innerHTML = shown.map(renderLibrarySlotCard).join("");
    const empty = $("lib-slot-empty");
    if (empty) {
      empty.hidden = shown.length > 0 || !p.supported;
      if (!shown.length && p.supported && slots.length) {
        const bits = [];
        if (f.query) bits.push(`name or tag “${f.query}”`);
        if (f.folder === "unfiled") bits.push("Unfiled");
        else if (f.folder !== "all") { const fo = folders.find((x) => x.id === f.folder); bits.push(`folder “${fo ? fo.name : f.folder}”`); }
        if (f.tag) bits.push(`tag “${f.tag}”`);
        empty.textContent = `No saved slot matches ${bits.length ? bits.join(" + ") : "this filter"}.`;
      } else if (!shown.length && p.supported && !slots.length) {
        empty.textContent = "No saved slots yet.";
      }
    }
    const countEl = $("lib-count");
    if (countEl) countEl.textContent = `${shown.length} of ${slots.length} slot${slots.length === 1 ? "" : "s"} shown`;
  }
  const refusal = $("lib-persist-refusal");
  if (refusal) {
    const text = p.supported && p.state === "error" && p.error ? `Local save refused: ${p.error}` : "";
    refusal.hidden = !text;
    refusal.textContent = text;
  }
  updateLayerCards();
}

function renderLibraryPanel() {
  const body = $("panel-body");
  const lib = state.library;
  const folders = lib.folders;
  const f = lib.filter;
  const editing = lib.editingFolder ? folders.find((x) => x.id === lib.editingFolder) : null;
  body.innerHTML = `
    <div class="tw-section">
      <div class="s2-Section-header"><span data-icon="book"></span> Project library</div>
      <p class="s2-Section-note">Folders and tags group the named local save slots stored in this browser profile. Search matches slot names and tags; the tag filter is an exact tag match. Folders and tags add no session bytes: each slot keeps its ${SLOT_BUDGET_BYTES >> 20} MiB budget and old slots load as unfiled with no tags.</p>
      <div class="s2-Field tw-row">
        <div class="s2-Field-head"><label class="s2-Field-label" for="lib-search">Search slots</label><span class="s2-Field-hint">name or tag</span></div>
        <div class="s2-Field-controls s2-Field-controls--single"><input class="s2-SearchField" type="search" id="lib-search" placeholder="Search slots and tags" autocomplete="off" spellcheck="false" value="${esc(f.query)}"></div>
      </div>
      ${rowSelect("lib-folder-filter", "Folder filter", f.folder, libraryFolderOptions(folders))}
      ${rowSelect("lib-tag-filter", "Tag filter", f.tag, [["", "Any tag"]])}
      <div class="s2-InlineAlert tw-info-box" id="lib-count">—</div>
    </div>
    <div class="tw-section">
      <div class="s2-Section-header"><span data-icon="rows"></span> Folders</div>
      <div class="s2-Field tw-row">
        <div class="s2-Field-head"><label class="s2-Field-label" for="lib-folder-name">Folder name</label><span class="s2-Field-hint">1–48 characters, unique</span></div>
        <div class="s2-Field-controls"><input class="s2-TextField" type="text" id="lib-folder-name" maxlength="48" placeholder="e.g. Alpine studies" value="${editing ? esc(editing.name) : ""}" autocomplete="off" spellcheck="false"><button class="s2-Button s2-Button--primary s2-Button--S" type="button" id="btn-lib-folder-save">${editing ? "Save folder name" : "Add folder"}</button></div>
      </div>
      ${editing ? `<div class="tw-btn-row"><button class="s2-Button s2-Button--secondary s2-Button--S" type="button" id="btn-lib-folder-cancel">Cancel rename</button></div>` : ""}
      <div class="tw-lib-list" id="lib-folder-list"></div>
      <p class="s2-Section-note">Deleting a folder keeps its slots: they move to Unfiled with their names, data and tags.</p>
    </div>
    <div class="tw-section">
      <div class="s2-Section-header"><span data-icon="table"></span> Saved slots</div>
      <p class="s2-Section-note">Rename a slot, move it to a folder, add or remove tags (at most 8 tags, 1–32 characters each), open a saved slot, or delete a slot inside its folder. Deleting a slot removes its saved snapshots, tags and folder link; an extra named slot is removed completely and a default slot 1–3 is cleared back to empty.</p>
      <div class="s2-InlineAlert tw-info-box" id="lib-slot-empty" hidden></div>
      <div class="s2-InlineAlert tw-info-box tw-refusal" id="lib-persist-refusal" hidden></div>
      <div class="s2-InlineAlert tw-info-box tw-lib-error" id="lib-error" hidden></div>
      <div class="tw-lib-slots" id="lib-slot-list"></div>
    </div>`;

  const rerender = async () => {
    await refreshSlots();
    if (state.panel === "library") renderLibraryPanel();
  };
  const fail = (err) => {
    const msg = String((err && err.message) || err);
    showLibraryError(msg);
    setMessage(`Library: ${msg}`, true);
    if (state.panel === "library") renderLibraryLists();
  };
  const act = async (fn, okText) => {
    try {
      const res = await fn();
      showLibraryError("");
      await rerender();
      if (typeof okText === "function") setMessage(okText(res)); else if (okText) setMessage(okText);
      return res;
    } catch (err) { fail(err); return null; }
  };

  $("lib-search").addEventListener("input", (ev) => { lib.filter.query = ev.target.value; renderLibraryLists(); });
  $("lib-folder-filter").addEventListener("change", (ev) => { lib.filter.folder = ev.target.value; renderLibraryLists(); });
  $("lib-tag-filter").addEventListener("change", (ev) => { lib.filter.tag = ev.target.value; renderLibraryLists(); });
  const folderInput = $("lib-folder-name");
  const saveFolder = async () => {
    const name = folderInput ? folderInput.value : "";
    if (lib.editingFolder) {
      const id = lib.editingFolder;
      await act(async () => { const res = await renameFolder(id, name); lib.editingFolder = null; return res; }, (res) => `Folder renamed to '${res.name}'`);
    } else {
      await act(async () => {
        if (state.persist.timer) { clearTimeout(state.persist.timer); state.persist.timer = null; }
        try { await state.persist.chain; if (state.ready && !state.busy) await persistNow(); } catch (e) {}
        return createFolder(name);
      }, (res) => `Folder '${res.name}' created`);
    }
  };
  $("btn-lib-folder-save").addEventListener("click", () => saveFolder());
  folderInput.addEventListener("keydown", (ev) => { if (ev.key === "Enter") { ev.preventDefault(); saveFolder(); } });
  if ($("btn-lib-folder-cancel")) $("btn-lib-folder-cancel").addEventListener("click", () => { lib.editingFolder = null; renderLibraryPanel(); });

  $("lib-folder-list").addEventListener("click", (ev) => {
    const b = ev.target.closest("[data-lib-action]");
    if (!b) return;
    const id = b.getAttribute("data-id");
    if (b.getAttribute("data-lib-action") === "folder-edit") {
      lib.editingFolder = id;
      renderLibraryPanel();
      const inp = $("lib-folder-name");
      if (inp) { inp.focus(); inp.select(); }
    } else if (b.getAttribute("data-lib-action") === "folder-delete") {
      act(async () => { const res = await deleteFolder(id); if (lib.editingFolder === id) lib.editingFolder = null; return res; },
        (res) => `Folder deleted${res.movedToUnfiled ? `; ${res.movedToUnfiled} slot${res.movedToUnfiled === 1 ? "" : "s"} moved to Unfiled` : ""}`);
    }
  });

  $("lib-slot-list").addEventListener("click", (ev) => {
    const b = ev.target.closest("[data-lib-action]");
    if (!b) return;
    const slot = Number(b.getAttribute("data-slot"));
    const action = b.getAttribute("data-lib-action");
    if (action === "slot-rename") {
      const inp = $(`lib-slot-name-${slot}`);
      act(async () => {
        const res = await renameSlot(slot, inp ? inp.value : "");
        if (slot === state.persist.slot) { state.persist.slotName = res.name; if ($("slot-name")) $("slot-name").value = res.name; }
        return res;
      }, (res) => `Slot ${slot} renamed to '${res.name}'`);
    } else if (action === "slot-open") {
      act(async () => { await switchSlot(slot); return { slot }; }, (res) => `Opened slot ${res.slot}${state.persist.slotName ? ` '${state.persist.slotName}'` : ""}`);
    } else if (action === "slot-delete") {
      act(async () => deleteSlotById(slot), (res) => res.removed ? `Slot '${res.name}' deleted inside its folder` : `Slot '${res.name}' cleared; the terrain stays open until reload`);
    } else if (action === "tag-remove") {
      act(async () => removeSlotTag(slot, b.getAttribute("data-tag") || ""), "Tag removed");
    } else if (action === "tag-add") {
      const inp = $(`lib-tag-input-${slot}`);
      act(async () => addSlotTag(slot, inp ? inp.value : ""), (res) => `Tag added to slot ${slot}`);
    }
  });
  $("lib-slot-list").addEventListener("keydown", (ev) => {
    if (ev.key !== "Enter") return;
    const inp = ev.target;
    if (!inp || !inp.id || !inp.id.startsWith("lib-tag-input-")) return;
    ev.preventDefault();
    const slot = Number(inp.id.slice("lib-tag-input-".length));
    const b = $("lib-slot-list").querySelector(`[data-lib-action="tag-add"][data-slot="${slot}"]`);
    if (b) b.click();
  });
  $("lib-slot-list").addEventListener("change", (ev) => {
    const sel = ev.target;
    if (!sel || !sel.classList || !sel.classList.contains("lib-slot-folder")) return;
    const slot = Number(sel.getAttribute("data-slot"));
    act(async () => moveSlotToFolder(slot, sel.value || null), (res) => {
      if (!res.folderId) return `Slot ${slot} moved to Unfiled`;
      const fo = state.library.folders.find((x) => x.id === res.folderId);
      return `Slot ${slot} moved to folder '${fo ? fo.name : res.folderId}'`;
    });
  });
  renderLibraryLists();
  showLibraryError(lib.error);
}

// Open or delete any slot (active or not) from the library panel.
async function deleteSlotById(slot) {
  const p = state.persist;
  if (!p.supported) return null;
  const rec = (p.slots || []).find((x) => x.slot === slot);
  const name = rec ? rec.name : `Slot ${slot}`;
  const wasActive = slot === p.slot;
  if (p.timer) { clearTimeout(p.timer); p.timer = null; }
  await p.chain;
  const res = await deleteSlot(slot);
  if (!wasActive) {
    await refreshSlots();
    return { slot, name, removed: res.removed, cleared: true };
  }
  p.state = "cleared";
  p.bytes = 0;
  p.undo = 0;
  p.redo = 0;
  p.droppedUndo = 0;
  p.droppedRedo = 0;
  p.savedAt = "";
  p.error = "";
  p.encoding = null;
  p.grid = null;
  await refreshSlots();
  if (res.removed) {
    const nextSlot = (p.slots.find((s) => !s.empty) || p.slots.find((s) => s.slot === 1) || { slot: 1 }).slot;
    await applySlot(nextSlot, { saveIfEmpty: false });
    if (state.panel === "library") renderLibraryPanel();
  } else {
    updatePersistUi();
  }
  return { slot, name, removed: res.removed, cleared: true, active: p.slot };
}

function renderPanel() {
  const panel = state.panel;
  const meta = PANEL_META[panel];
  $("panel-title").textContent = meta.title;
  $("panel-icon").innerHTML = icon(meta.icon, 16);
  $("panel-chip").textContent = meta.chip;
  if ($("project-name")) $("project-name").textContent = state.gen.name || "Terrane";
  const body = $("panel-body");
  const g = state.gen;
  const e = state.ero;

  if (panel === "paths") {
    renderPathsPanel(body, pathsCtx);
    return;
  }
  if (panel === "objects") {
    renderObjectsPanel(body, pathsCtx);
    return;
  }
  if (panel === "graph") {
    renderGraphPanel(body);
    return;
  }
  if (panel === "materials") {
    renderMaterialsPanel(body);
    return;
  }
  if (panel === "colour") {
    renderColourPanel(body);
    return;
  }

  if (panel === "generate") {
    const presetOptions = [
      ["alpine", "Alpine (preset + operations)"],
      ["island", "Island (preset + operations)"],
      ["canyon", "Canyon (preset + operations)"],
      ["badlands", "Badlands (preset + operations)"],
      ["dunes", "Dunes (preset + operations)"],
      ["custom", "Custom generator"],
    ];
    body.innerHTML = `
      <div class="tw-section">
        <div class="s2-Section-header"><span data-icon="image"></span> Terrain source</div>
        <p class="s2-Section-note">Presets run Terrane's built-in preset pipelines (a generator plus operations). Custom runs one <code>terrane-core</code> generator. Erosion is a separate step in the Erosion panel.</p>
        ${rowSelect("gen-preset", "Source", g.preset, presetOptions)}
        ${g.preset === "custom" ? `
          ${rowSelect("gen-kind", "Generator", g.kind, [
            ["fbm", "Fractal Brownian motion (fbm)"],
            ["ridged", "Ridged multifractal"],
            ["billow", "Billow"],
            ["domain_warp", "Domain-warped fBm"],
          ])}
          ${rowRange("gen-frequency", "Frequency", g.frequency, 0.5, 12, 0.1, "cycles across the tile", 1)}
          ${rowRange("gen-octaves", "Octaves", g.octaves, 1, 12, 1, "detail layers", 0)}
          ${rowRange("gen-lacunarity", "Lacunarity", g.lacunarity, 1.2, 3.5, 0.05, "frequency step", 2)}
          ${rowRange("gen-gain", "Gain", g.gain, 0.1, 0.9, 0.01, "amplitude step", 2)}
          ${g.kind === "domain_warp" ? `
            ${rowRange("gen-warp", "Warp strength", g.warpStrength, 0.01, 0.4, 0.01, "normalized units", 2)}
            ${rowRange("gen-warp-freq", "Warp frequency", g.warpFrequency, 0.5, 8, 0.1, "cycles", 1)}
            ${rowRange("gen-warp-oct", "Warp octaves", g.warpOctaves, 1, 8, 1, "layers", 0)}
          ` : ""}
          ${rowRange("gen-world", "World size (m)", g.worldSizeM, 512, 16384, 128, "square", 0)}
          ${rowRange("gen-height", "Height scale (m)", g.heightScaleM, 100, 4000, 50, "for height 1.0", 0)}
          ${rowRange("gen-sea", "Sea level (m)", g.seaLevelM, 0, Math.round(g.heightScaleM * 0.5), 10, "water below", 0)}
        ` : ""}
      </div>
      <div class="tw-section">
        <div class="s2-Section-header"><span data-icon="cpu"></span> Grid and seed</div>
        ${rowSelect("gen-size", "Grid size", String(g.size), [["64", "64 × 64"], ["128", "128 × 128"], ["256", "256 × 256"], ["384", "384 × 384"], ["512", "512 × 512"], ["768", "768 × 768"], ["1024", "1024 × 1024"], ["2048", "2048 × 2048 (more memory)"], ["4096", "4096 × 4096 (1 undo step, 896 MiB plan)"]], "browser limit 64–4096 · runs in a Web Worker")}
        ${rowRange("gen-seed", "Seed", g.seed, 1, 9999, 1, "deterministic", 0)}
        ${rowText("gen-name", "Project name", g.name, "", 'maxlength="64"')}
        <div class="tw-btn-row">
          <button class="s2-Button s2-Button--primary s2-Button--S" id="btn-generate" type="button"><span data-icon="play"></span> Generate terrain</button>
        </div>
        <p class="s2-Section-note">Generation measures the wall time of the <code>terrane-core</code> call and fits the WebGL mesh to the new grid.</p>
      </div>
      <div class="tw-section">
        <div class="s2-Section-header"><span data-icon="upload"></span> Import heightmap</div>
        <p class="s2-Section-note">Loads a heightfield through the same <code>terrane-core</code> interchange readers as the desktop: 16-bit or 8-bit grayscale PNG (0 to 65535 maps to 0 to 1), uncompressed single-channel OpenEXR (half or float), uncompressed single-channel TIFF (16-bit unsigned or 32-bit float) and GeoTIFF (detected by GeoKeys), and RAW (16-bit unsigned LE or 32-bit float LE, which needs width and height below). Compressed, tiled or colour TIFF/GeoTIFF files and compressed EXR are refused with a clear message and the current terrain stays. The grid must be 64–4096 per side; the import is priced against the 1,024 MiB resident plan, including the last export buffer, before the terrain is replaced, and undo history is cleared.</p>
        ${rowSelect("import-format", "Import format", state.importFormat, [["auto", "Auto (PNG / EXR / TIFF / GeoTIFF)"], ["raw16", "RAW 16-bit unsigned LE"], ["raw32", "RAW 32-bit float LE"]], "RAW has no header, so pick its format")}
        ${rowText("import-width", "RAW width", String(state.importWidth), "pixels", 'inputmode="numeric"')}
        ${rowText("import-height", "RAW height", String(state.importHeight), "pixels", 'inputmode="numeric"')}
        <div class="tw-btn-row">
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-import-heightmap" type="button"><span data-icon="upload"></span> Import heightmap</button>
        </div>
      </div>`;
    $("gen-preset").addEventListener("change", (ev) => { g.preset = ev.target.value; renderPanel(); });
    if (g.preset === "custom") {
      $("gen-kind").addEventListener("change", (ev) => { g.kind = ev.target.value; renderPanel(); });
      bindRange("gen-frequency", g, "frequency");
      bindRange("gen-octaves", g, "octaves");
      bindRange("gen-lacunarity", g, "lacunarity");
      bindRange("gen-gain", g, "gain");
      if ($("gen-warp")) {
        bindRange("gen-warp", g, "warpStrength");
        bindRange("gen-warp-freq", g, "warpFrequency");
        bindRange("gen-warp-oct", g, "warpOctaves");
      }
      bindRange("gen-world", g, "worldSizeM");
      bindRange("gen-height", g, "heightScaleM");
      bindRange("gen-sea", g, "seaLevelM");
    }
    $("gen-size").addEventListener("change", (ev) => { g.size = Number(ev.target.value); });
    bindRange("gen-seed", g, "seed");
    $("gen-name").addEventListener("input", (ev) => { g.name = ev.target.value; if ($("project-name")) $("project-name").textContent = g.name || "Terrane"; });
    $("btn-generate").addEventListener("click", () => doGenerate());
    $("import-format").addEventListener("change", (ev) => { state.importFormat = ev.target.value; });
    $("import-width").addEventListener("input", (ev) => { state.importWidth = Math.max(1, parseInt(ev.target.value, 10) || 0); });
    $("import-height").addEventListener("input", (ev) => { state.importHeight = Math.max(1, parseInt(ev.target.value, 10) || 0); });
    $("btn-import-heightmap").addEventListener("click", () => $("file-heightmap").click());
    return;
  }

  if (panel === "erosion") {
    const statMaskNames = state.stats && Array.isArray(state.stats.maskNames) ? state.stats.maskNames : [];
    const auxMaskNames = (state.aux.masks || []).map((m) => m.name);
    const eroMaskNames = [...new Set([...statMaskNames, ...auxMaskNames])];
    if (e.mask && !eroMaskNames.includes(e.mask)) e.mask = "";
    body.innerHTML = `
      <div class="tw-section">
        <div class="s2-Section-header"><span data-icon="zap"></span> Hydraulic erosion</div>
        <p class="s2-Section-note">Runs <code>erode_hydraulic</code> from <code>terrane-core</code> (droplet simulation) and stores erosion, deposition, flow, wetness and sediment maps.</p>
        ${rowRange("ero-droplets", "Droplets", e.droplets, 1000, 150000, 1000, "more is slower", 0)}
        ${rowRange("ero-capacity", "Sediment capacity", e.capacity, 0.5, 10, 0.1)}
        ${rowRange("ero-erosion", "Erosion rate", e.erosionRate, 0.01, 1, 0.01)}
        ${rowRange("ero-deposition", "Deposition rate", e.depositionRate, 0.01, 1, 0.01)}
        ${rowRange("ero-inertia", "Inertia", e.inertia, 0, 0.5, 0.01)}
        ${rowRange("ero-gravity", "Gravity", e.gravity, 0.5, 10, 0.1)}
        ${rowRange("ero-evaporation", "Evaporation", e.evaporation, 0, 0.2, 0.005, "", 3)}
        ${rowRange("ero-minslope", "Min slope", e.minSlope, 0.001, 0.2, 0.001, "", 3)}
        ${rowRange("ero-brush", "Brush radius", e.brushRadius, 1, 8, 0.5, "cells")}
        ${rowRange("ero-maxsteps", "Max steps", e.maxSteps, 8, 128, 4, "per droplet", 0)}
        ${rowRange("ero-wave", "Wave size", e.waveSize, 64, 2048, 64, "droplets per wave", 0)}
        ${rowRange("ero-seed", "Erosion seed", e.seed, 1, 9999, 1, "", 0)}
      </div>
      <div class="tw-section">
        <div class="s2-Section-header"><span data-icon="table"></span> Mask layers and protect masks</div>
        <p class="s2-Section-note">These run the same <code>terrane-core</code> evaluation as the desktop graph: the chosen mask layer scales erosion, and Protect combines the core project protection mask (stored rivers, roads, pads and any painted mask layer named <code>protect</code>) as <code>base * (1 - protect)</code> before hydraulic and thermal erosion run.</p>
        ${rowSelect("ero-mask", "Erosion mask layer", e.mask || "", [["", "None (erode everywhere)"], ...eroMaskNames.map((n) => [n, n])], `${eroMaskNames.length} mask layer${eroMaskNames.length === 1 ? "" : "s"}`)}
        <div class="s2-Field-row tw-row-toggle"><label for="ero-protect">Protect rivers, roads, pads and painted 'protect' mask</label><input class="s2-Switch" type="checkbox" id="ero-protect"${e.protect ? " checked" : ""}></div>
        ${rowRange("ero-protect-margin", "Protect margin (m)", e.protectMargin, 0, 2000, 10, "extra corridor width", 0)}
        ${rowRange("ero-protect-feather", "Protect feather (m)", e.protectFeather, 0, 2000, 10, "fade distance", 0)}
      </div>
      <div class="tw-section">
        <div class="s2-Section-header"><span data-icon="zap"></span> Extended processes</div>
        <p class="s2-Section-note">Desktop parity from the node graph: runs <code>terrane_core::erosion_extra::ProcessParams::apply_masked</code> for fluvial, coastal, wind, glacial, snow or debris, using the mask layer and Protect settings above. One undo step per run; the report is in <code>stats.erosion.process</code>.</p>
        ${rowSelect("proc-kind", "Process", e.proc, [["fluvial", "Fluvial (stream power)"], ["coastal", "Coastal (waves)"], ["wind", "Wind"], ["glacial", "Glacial"], ["snow", "Snow accumulation"], ["debris", "Debris flow"]])}
        ${rowRange("proc-iter", "Iterations", e.procIterations, 1, 64, 1, "core parameter", 0)}
        ${rowRange("proc-seed", "Seed", e.procSeed, 1, 9999, 1, "deterministic", 0)}
        <div class="tw-btn-row">
          <button class="s2-Button s2-Button--primary s2-Button--S" id="btn-process" type="button"><span data-icon="play"></span> Run extended process</button>
        </div>
      </div>
      <div class="tw-section">
        <div class="s2-Section-header"><span data-icon="gear"></span> Thermal erosion</div>
        <div class="s2-Field-row tw-row-toggle"><label for="ero-thermal">Run thermal erosion after hydraulic</label><input class="s2-Switch" type="checkbox" id="ero-thermal"${e.useThermal ? " checked" : ""}></div>
        ${rowRange("ero-talus", "Talus angle (deg)", e.talusAngleDeg, 20, 60, 1, "slope limit", 0)}
        ${rowRange("ero-titer", "Iterations", e.thermalIterations, 1, 100, 1, "", 0)}
        ${rowRange("ero-trate", "Rate", e.thermalRate, 0.05, 0.9, 0.05)}
        <div class="s2-Field-row tw-row-toggle"><label for="ero-strata">Strata hardness for thermal erosion</label><input class="s2-Switch" type="checkbox" id="ero-strata"${e.strata ? " checked" : ""}></div>
        ${rowRange("ero-strata-layers", "Strata layers", e.strataLayers, 1, 64, 1, "core strata_hardness", 0)}
        ${rowRange("ero-strata-seed", "Strata seed", e.strataSeed, 1, 9999, 1, "deterministic", 0)}
        <div class="tw-btn-row">
          <button class="s2-Button s2-Button--primary s2-Button--S" id="btn-erode" type="button"><span data-icon="zap"></span> Apply erosion</button>
        </div>
        <div class="s2-InlineAlert tw-info-box" id="erosion-report" hidden></div>
        <p class="s2-Section-note">Strata hardness builds the core <code>strata_hardness</code> map and passes it to <code>erode_thermal_masked</code>; it needs thermal erosion. GPU erosion is desktop only.</p>
      </div>`;
    bindRange("ero-droplets", e, "droplets");
    bindRange("ero-capacity", e, "capacity");
    bindRange("ero-erosion", e, "erosionRate");
    bindRange("ero-deposition", e, "depositionRate");
    bindRange("ero-inertia", e, "inertia");
    bindRange("ero-gravity", e, "gravity");
    bindRange("ero-evaporation", e, "evaporation", 3);
    bindRange("ero-minslope", e, "minSlope", 3);
    bindRange("ero-brush", e, "brushRadius");
    bindRange("ero-maxsteps", e, "maxSteps");
    bindRange("ero-wave", e, "waveSize");
    bindRange("ero-seed", e, "seed");
    bindRange("ero-talus", e, "talusAngleDeg");
    bindRange("ero-titer", e, "thermalIterations");
    bindRange("ero-trate", e, "thermalRate");
    bindRange("ero-strata-layers", e, "strataLayers", 0);
    bindRange("ero-strata-seed", e, "strataSeed", 0);
    $("ero-strata").addEventListener("change", (ev) => { e.strata = ev.target.checked; });
    $("ero-thermal").addEventListener("change", (ev) => { e.useThermal = ev.target.checked; });
    $("ero-mask").addEventListener("change", (ev) => { e.mask = ev.target.value; });
    $("ero-protect").addEventListener("change", (ev) => { e.protect = ev.target.checked; });
    bindRange("ero-protect-margin", e, "protectMargin", 0);
    bindRange("ero-protect-feather", e, "protectFeather", 0);
    $("proc-kind").addEventListener("change", (ev) => { e.proc = ev.target.value; });
    bindRange("proc-iter", e, "procIterations", 0);
    bindRange("proc-seed", e, "procSeed", 0);
    $("btn-process").addEventListener("click", () => doProcess());
    $("btn-erode").addEventListener("click", () => doErode());
    updateErosionReport();
    return;
  }

  if (panel === "brush") {
    body.innerHTML = `
      <div class="tw-section">
        <div class="s2-Section-header"><span data-icon="gear"></span> Height brush</div>
        <p class="s2-Section-note">Drag on the terrain or map to paint with <code>terrane-core</code>'s <code>apply_brush</code>. In the Terrain view, right-drag orbits while the brush is active; in the Map view, drag paints directly. <strong>Erode (simulation)</strong> runs a deterministic local erosion pass under the brush: it moves material down slopes inside the brush footprint, updates the terrain height layer and adds the removed and deposited amounts to the erosion and deposition map layers.</p>
        ${rowSelect("brush-tool", "Tool", state.brush.tool, [
          ["raise", "Raise"],
          ["lower", "Lower"],
          ["smooth", "Smooth"],
          ["flatten", "Flatten"],
          ["erode", "Erode (simulation)"],
        ])}
        ${rowRange("brush-radius", "Radius", state.brush.radius, 0.02, 0.6, 0.01, "fraction of the tile")}
        ${rowRange("brush-strength", "Strength", state.brush.strength, 0.05, 1, 0.05)}
        <div class="tw-btn-row">
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-brush-undo" type="button"><span data-icon="undo"></span> Undo</button>
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-brush-redo" type="button"><span data-icon="redo"></span> Redo</button>
        </div>
        <div class="s2-InlineAlert tw-info-box" id="brush-report" hidden></div>
        <p class="s2-Section-note">Each drag is one undoable edit, including erosion brush strokes, in the same history stack as river and road path edits. The undo history keeps up to 8 edits (4 above 256×256) and is saved with the terrain in <code>.terrane</code> projects and local slots.</p>
      </div>`;
    $("brush-tool").addEventListener("change", (ev) => { state.brush.tool = ev.target.value; });
    bindRange("brush-radius", state.brush, "radius");
    bindRange("brush-strength", state.brush, "strength");
    $("btn-brush-undo").addEventListener("click", () => doUndo());
    $("btn-brush-redo").addEventListener("click", () => doRedo());
    updateBrushReport();
    return;
  }

  if (panel === "views") {
    const s = state.stats;
    body.innerHTML = `
      <div class="tw-section">
        <div class="s2-Section-header"><span data-icon="table"></span> Views</div>
        <p class="s2-Section-note">The viewport top bar switches between <strong>Terrain</strong> (lit WebGL mesh), <strong>Map</strong> (top-down 2D map layer) and <strong>Mesh</strong> (wireframe). A map layer runs the repository's <code>maps::render_map</code>. Flow, sediment, erosion, deposition and wetness need erosion first.</p>
        <div class="tw-btn-row">
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-view-terrain" type="button">Terrain</button>
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-view-map" type="button">Map</button>
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-view-mesh" type="button">Mesh</button>
        </div>
        <div class="tw-btn-row">
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-reset-cam2" type="button"><span data-icon="sync"></span> Reset camera</button>
        </div>
      </div>
      <div class="tw-section">
        <div class="s2-Section-header"><span data-icon="image"></span> Map export (16-bit PNG or EXR)</div>
        <p class="s2-Section-note">Exports the map layer picked in the viewport toolbar as 16-bit grayscale PNG or uncompressed half-float OpenEXR, written by <code>terrane-core</code>. The height, erosion, flow, deposition, wetness and sediment maps have a 16-bit form.</p>
        <div class="tw-btn-row">
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-export-map-png16" type="button"><span data-icon="download"></span> Map 16-bit PNG</button>
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-export-map-exr" type="button"><span data-icon="download"></span> Map EXR</button>
        </div>
      </div>
      <div class="tw-section">
        <div class="s2-Section-header"><span data-icon="info"></span> Current terrain</div>
        <dl class="tw-kv">
          <dt>Grid</dt><dd>${s ? `${s.width} × ${s.height}` : "—"}</dd>
          <dt>Cells</dt><dd>${s ? Number(s.cells).toLocaleString("en-US") : "—"}</dd>
          <dt>Height range</dt><dd>${s ? `${Number(s.min).toFixed(3)} … ${Number(s.max).toFixed(3)}` : "—"}</dd>
          <dt>Mean height</dt><dd>${s ? Number(s.mean).toFixed(4) : "—"}</dd>
          <dt>World size</dt><dd>${s ? `${Number(s.worldSizeM).toFixed(0)} m` : "—"}</dd>
          <dt>Height scale</dt><dd>${s ? `${Number(s.heightScaleM).toFixed(0)} m` : "—"}</dd>
          <dt>Erosion maps</dt><dd>${s && s.hasMaps ? "present" : "none yet"}</dd>
          <dt>Max erosion</dt><dd>${s ? Number(s.maxErosion).toFixed(4) : "—"}</dd>
          <dt>Max flow</dt><dd>${s ? Number(s.maxFlow).toFixed(3) : "—"}</dd>
          <dt>Max sediment</dt><dd>${s ? Number(s.maxSediment).toFixed(4) : "—"}</dd>
        </dl>
      </div>
      <div class="tw-section">
        <div class="s2-Section-header"><span data-icon="image"></span> Map layers</div>
        <p class="s2-Section-note">Shaded relief, height, tangent-space normal (strength 1.0), colour, flow, sediment, erosion, deposition and wetness. Pick the layer in the viewport top bar while the Map view is active.</p>
      </div>`;
    $("btn-view-terrain").addEventListener("click", () => switchView("terrain"));
    $("btn-view-map").addEventListener("click", () => switchView("map"));
    $("btn-view-mesh").addEventListener("click", () => switchView("mesh"));
    $("btn-reset-cam2").addEventListener("click", () => resetCamera());
    $("btn-export-map-png16").addEventListener("click", () => exportRasterMap("png16", state.mapKind));
    $("btn-export-map-exr").addEventListener("click", () => exportRasterMap("exr16", state.mapKind));
    return;
  }

  if (panel === "masks") {
    renderMasksPanel();
    return;
  }

  if (panel === "library") {
    renderLibraryPanel();
    return;
  }

  if (panel === "export") {
    body.innerHTML = `
      <div class="tw-section">
        <div class="s2-Section-header"><span data-icon="image"></span> PNG</div>
        <p class="s2-Section-note">Map PNGs are encoded by <code>terrane-core</code> from the current grid. The viewport snapshot is the WebGL view at the canvas size.</p>
        ${rowSelect("export-map-kind", "Map layer", state.exportMapKind, [
          ["shaded", "Shaded relief"], ["height", "Height"], ["normal", "Normal"], ["colour", "Colour"],
          ["flow", "Flow"], ["sediment", "Sediment"], ["erosion", "Erosion"], ["deposition", "Deposition"], ["wetness", "Wetness"],
        ])}
        <div class="tw-btn-row">
          <button class="s2-Button s2-Button--primary s2-Button--S" id="btn-export-png" type="button"><span data-icon="download"></span> Download PNG map</button>
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-export-view" type="button"><span data-icon="image"></span> Download PNG view</button>
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-export-raw32-map" type="button"><span data-icon="download"></span> Download RAW32 map</button>
        </div>
      </div>
      <div class="tw-section">
        <div class="s2-Section-header"><span data-icon="download"></span> Game engine texture set</div>
        <p class="s2-Section-note">One action exports a ZIP with <code>height.png</code> (16-bit normalized height), <code>normal.png</code> (tangent-space RGB8), <code>ao.png</code> (horizon ambient occlusion, 8-bit) and <code>splat.png</code> when a splat map exists (or the first mask layer as <code>mask-&lt;name&gt;.png</code>), plus <code>manifest.json</code> naming every file, its byte size and its units. The existing single-file exports below are unchanged.</p>
        <div class="tw-btn-row">
          <button class="s2-Button s2-Button--primary s2-Button--S" id="btn-export-set" type="button"><span data-icon="download"></span> Download texture set ZIP</button>
        </div>
      </div>
      <div class="tw-section">
        <div class="s2-Section-header"><span data-icon="file-binary"></span> Heightfield and erosion: 16-bit PNG or EXR</div>
        <p class="s2-Section-note">Height and erosion maps written by <code>terrane-core</code> as 16-bit grayscale PNG (big-endian samples, 0 to 65535) or uncompressed half-float OpenEXR. Height is in height units; erosion is normalised to its 99.5th percentile. Erosion export needs erosion first (run Erosion, then export). A heightmap exported here imports back through <strong>Import heightmap</strong> in the Generate panel (PNG16 or single-channel EXR, grid 64–4096, resident plan checked before the terrain is replaced).</p>
        <div class="s2-Field-row tw-row-toggle"><label for="export-bake-layers">Bake mask and splat layers into the height export</label><input class="s2-Switch" type="checkbox" id="export-bake-layers"${state.exportBakeLayers ? " checked" : ""}></div>
        <p class="s2-Section-note">With this on, <strong>Height EXR</strong> writes one channel per mask (<code>mask_&lt;name&gt;</code>) and splat material (<code>splat_&lt;material&gt;</code>) next to <code>height</code>; <strong>Height 16-bit PNG</strong> cannot store extra channels and drops masks and splats with a message. The combined export is priced against the 1,024 MiB resident ceiling before allocation and refused with a message if it would cross it.</p>
        <p class="s2-Section-note">TIFF and GeoTIFF come from the shared <code>terrane-core</code> path <code>raster_bytes_with_georef</code> with <code>GeoRef::from_heightfield</code>: classic little-endian TIFF, one strip per row, uint16 or float32 samples. GeoTIFF adds GeoKeys (user-defined projected metres, pixel-is-area, top-left origin at 0,0) and reads back in this app or external GIS tools. 16-bit TIFF and GeoTIFF carry height, shaded, colour and normal maps; 32-bit TIFF and GeoTIFF carry every map the core supports; flow, erosion, deposition, wetness and sediment are refused for 16-bit formats with a clear message. RAW32 writes the height map as little-endian float32 samples with no header (width and height are needed to import it back).</p>
        <div class="tw-btn-row">
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-export-height-png16" type="button"><span data-icon="download"></span> Height 16-bit PNG</button>
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-export-height-exr" type="button"><span data-icon="download"></span> Height EXR</button>
        </div>
        <div class="tw-btn-row">
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-export-height-tiff16" type="button"><span data-icon="download"></span> Height TIFF16</button>
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-export-height-tiff32" type="button"><span data-icon="download"></span> Height TIFF32</button>
        </div>
        <div class="tw-btn-row">
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-export-height-geotiff16" type="button"><span data-icon="download"></span> Height GeoTIFF16</button>
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-export-height-geotiff32" type="button"><span data-icon="download"></span> Height GeoTIFF32</button>
        </div>
        <div class="tw-btn-row">
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-export-height-raw32" type="button"><span data-icon="download"></span> Height RAW32</button>
        </div>
        <div class="tw-btn-row">
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-export-erosion-png16" type="button"><span data-icon="download"></span> Erosion 16-bit PNG</button>
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-export-erosion-exr" type="button"><span data-icon="download"></span> Erosion EXR</button>
        </div>
      </div>
      <div class="tw-section">
        <div class="s2-Section-header"><span data-icon="file-binary"></span> Mesh</div>
        <p class="s2-Section-note">OBJ and binary STL are written by <code>terrane-core</code>'s mesh exporters with a stride that fits the vertex budget.</p>
        ${rowSelect("export-mesh-max", "Vertex budget", String(state.meshMax), [["16384", "16,384 vertices"], ["65536", "65,536 vertices"], ["262144", "262,144 vertices"]])}
        <div class="tw-btn-row">
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-export-obj" type="button"><span data-icon="download"></span> Download OBJ</button>
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-export-stl" type="button"><span data-icon="download"></span> Download STL</button>
        </div>
        <p class="s2-Section-note">glTF and GLB scene export uses the shared <code>terrane-core</code> scene exporter: terrain mesh with material maps, splat layers when present, and the same stride and vertex budget as OBJ/STL. glTF is a self-contained JSON file with a data-URI buffer; GLB is the binary container.</p>
        <div class="tw-btn-row">
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-export-gltf" type="button"><span data-icon="download"></span> Download glTF</button>
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-export-glb" type="button"><span data-icon="download"></span> Download GLB</button>
        </div>
      </div>
      <div class="tw-section">
        <div class="s2-Section-header"><span data-icon="upload"></span> Import mesh (OBJ, STL, glTF and GLB)</div>
        <p class="s2-Section-note">Loads a Wavefront OBJ, binary or ASCII STL, glTF 2.0 (self-contained or multi-file with external buffers and images) or binary glTF (<code>.glb</code>) through the shared <code>terrane-core</code> parsers (<code>parse_obj</code>, <code>parse_stl</code>, <code>parse_gltf_with_loader</code>, <code>parse_glb_with_loader</code>), validates it with <code>validate_objects</code> (limits: 64 MiB total, 200,000 vertices, 400,000 triangles) and stores it as a placed mesh object at the tile centre in <code>project.objects</code>. One undo step. For a multi-file glTF pick the <code>.gltf</code> file plus its folder, or pick a ZIP that holds the <code>.gltf</code>, its buffers and images. Empty files, malformed meshes, missing external files, path traversal, encrypted or unsupported-compression ZIP entries, oversized folders and unsupported formats are refused with a clear message and the scene stays as it is. Imported images are validated, materials stay ignored.</p>
        <div class="tw-btn-row">
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-import-mesh" type="button"><span data-icon="upload"></span> Import mesh file</button>
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-import-mesh-folder" type="button"><span data-icon="upload"></span> Import glTF folder</button>
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-import-mesh-zip" type="button"><span data-icon="upload"></span> Import glTF ZIP</button>
        </div>
        <div class="s2-InlineAlert tw-info-box" id="mesh-import-info" hidden></div>
      </div>
      <div class="tw-section">
        <div class="s2-Section-header"><span data-icon="file-binary"></span> Project</div>
        <p class="s2-Section-note">The <code>.terrane</code> file is encoded by the repository's project writer (schema v2, envelope 7) and opens in the desktop app. It holds the heightfield, erosion maps, river and road paths, pads, carved-river and road masks, mesh objects, browser mask layers and splat weights; node graph, material layers, colour stacks and PNG textures open here and on the desktop; GPU erosion stays desktop only.</p>
        <div class="tw-btn-row">
          <button class="s2-Button s2-Button--primary s2-Button--S" id="btn-save-project" type="button"><span data-icon="download"></span> Save .terrane</button>
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-open-project" type="button"><span data-icon="upload"></span> Open .terrane</button>
        </div>
        <div class="tw-btn-row">
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-copy-stats" type="button"><span data-icon="code"></span> Copy status JSON</button>
        </div>
        <p class="s2-Section-note">Mesh objects and CSG (union, subtract, intersect with the heightfield and between objects) run through the shared core in the Objects and CSG panel. Not in the browser build: still images and general multi-channel EXR (baking masks and splats into Height EXR is supported). WASM plugins and the node graph run in the browser through the shared core.</p>
      </div>
      <div class="tw-section">
        <div class="s2-Section-header"><span data-icon="file-binary"></span> Local save</div>
        <p class="s2-Section-note">The current terrain and its undo/redo history are saved in this browser's IndexedDB after each edit and restored on reload. Slots have names: pick one by name, rename it, save the current terrain as a new slot, or delete it. Snapshots are stored separately, within a 512 MiB budget per slot (a session above the budget is refused before encoding, keeping the last save). Folders, tags, search and filter over the slots live in the <strong>Project library</strong> panel; folders and tags are kept in this browser profile only.</p>
        <div class="s2-Field tw-row">
          <div class="s2-Field-head"><label class="s2-Field-label" for="persist-slot">Save slot</label><span class="s2-Field-hint">pick by name</span></div>
          <div class="s2-Field-controls s2-Field-controls--single"><div class="s2-Picker"><select class="s2-Picker-input" id="persist-slot"></select></div></div>
        </div>
        ${rowText("slot-name", "Slot name", "", "rename or name a new slot", 'maxlength="64" placeholder="e.g. Alpine ridge" autocomplete="off" spellcheck="false" class="s2-TextField tw-slot-name"').replace('class="s2-TextField" type="text" id="slot-name"','type="text" id="slot-name"')}
        <div class="tw-btn-row">
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-rename-slot" type="button">Rename slot</button>
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-save-as-slot" type="button">Save as new slot</button>
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-delete-slot" type="button"><span data-icon="trash"></span> Delete slot</button>
        </div>
        <div class="s2-InlineAlert tw-info-box tw-refusal" id="persist-refusal" hidden></div>
        <div class="s2-InlineAlert tw-info-box" id="persist-info">Local save: —</div>
        <div class="s2-InlineAlert tw-info-box" id="persist-slots">Slots: —</div>
        <div class="s2-InlineAlert tw-info-box" id="persist-memory">Wasm memory: —</div>
        <div class="tw-btn-row">
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-export-session" type="button"><span data-icon="download"></span> Export session</button>
          <button class="s2-Button s2-Button--secondary s2-Button--S" id="btn-import-session" type="button"><span data-icon="upload"></span> Import session</button>
        </div>
        <p class="s2-Section-note">Export session downloads the active slot's terrain and undo history as a part-based <code>.tses</code> file (format version 3: a JSON header plus the current, undo and redo snapshots encoded and written one at a time; same 512 MiB budget as the local slots, priced before encoding, so an over-budget session is refused with a message and nothing is downloaded). A 2048² session with four map-bearing undo snapshots (about 400 MiB) exports and imports. Import session reads both version 3 and version 2 part-based files (each snapshot staged through the worker validator) and old version 1 single-blob <code>.tses</code> files (128 MiB cap), and restores the result into the active slot; bad or truncated files are refused with the current terrain intact. After a large export or import finishes and the engine is idle, the page recycles the Web Worker: it drops it, starts a new one and re-imports the current terrain and undo/redo stacks through the same part-based path, so idle wasm memory drops back to the live session footprint (the import peak itself is not lowered). Export session also writes the active slot's name, folder name and tags into the .tses header, and Import session restores them onto the target slot (creating a missing folder). Slot cards, folders, tags and .tses files stay in this browser profile unless you export the .tses yourself; local saves are not synced between browsers or devices and nothing is uploaded.</p>
      </div>`;
    $("btn-rename-slot").addEventListener("click", () => renameActiveSlot());
    $("btn-save-as-slot").addEventListener("click", () => saveAsNewSlot());
    $("btn-delete-slot").addEventListener("click", () => deleteActiveSlot());
    $("persist-slot").addEventListener("change", (ev) => switchSlot(Number(ev.target.value)));
    $("btn-export-session").addEventListener("click", () => exportSession());
    $("btn-import-session").addEventListener("click", () => $("file-session").click());
    renderSlotOptions();
    updatePersistUi();
    $("export-map-kind").addEventListener("change", (ev) => { state.exportMapKind = ev.target.value; });
    $("export-mesh-max").addEventListener("change", (ev) => { state.meshMax = Number(ev.target.value); });
    $("btn-export-set").addEventListener("click", () => exportTextureSet());
    $("btn-export-png").addEventListener("click", () => exportPngMap(state.exportMapKind));
    $("btn-export-raw32-map").addEventListener("click", () => exportRasterMap("raw32", state.exportMapKind));
    $("btn-export-view").addEventListener("click", () => exportPngView());
    $("export-bake-layers").addEventListener("change", (ev) => { state.exportBakeLayers = ev.target.checked; });
    $("btn-export-height-png16").addEventListener("click", () => exportRasterMap("png16", "height"));
    $("btn-export-height-exr").addEventListener("click", () => exportRasterMap("exr16", "height"));
    $("btn-export-height-tiff16").addEventListener("click", () => exportRasterMap("tiff16", "height"));
    $("btn-export-height-tiff32").addEventListener("click", () => exportRasterMap("tiff32", "height"));
    $("btn-export-height-geotiff16").addEventListener("click", () => exportRasterMap("geotiff16", "height"));
    $("btn-export-height-geotiff32").addEventListener("click", () => exportRasterMap("geotiff32", "height"));
    $("btn-export-height-raw32").addEventListener("click", () => exportRasterMap("raw32", "height"));
    $("btn-import-mesh").addEventListener("click", () => $("file-mesh").click());
    $("btn-import-mesh-folder").addEventListener("click", () => $("file-mesh-folder").click());
    $("btn-import-mesh-zip").addEventListener("click", () => $("file-mesh-zip").click());
    $("btn-export-erosion-png16").addEventListener("click", () => exportRasterMap("png16", "erosion"));
    $("btn-export-erosion-exr").addEventListener("click", () => exportRasterMap("exr16", "erosion"));
    $("btn-export-obj").addEventListener("click", () => exportMesh("obj"));
    $("btn-export-stl").addEventListener("click", () => exportMesh("stl"));
    $("btn-export-gltf").addEventListener("click", () => exportScene("gltf"));
    $("btn-export-glb").addEventListener("click", () => exportScene("glb"));
    $("btn-save-project").addEventListener("click", () => saveProject());
    $("btn-open-project").addEventListener("click", () => $("file-open").click());
    $("btn-copy-stats").addEventListener("click", () => {
      navigator.clipboard?.writeText(JSON.stringify(window.__terrane.status(), null, 2)).catch(() => {});
      setMessage("Status JSON copied");
    });
    return;
  }
}

function selectPanel(name) {
  if (!PANEL_META[name]) return;
  state.panel = name;
  if (name === "materials" && state.ready) refreshMaterials();
  if (name === "colour" && state.ready) refreshAlbedo();
  for (const b of document.querySelectorAll(".tw-rail-btn")) {
    const active = b.dataset.panel === name;
    b.classList.toggle("is-active", active);
    b.setAttribute("aria-selected", active ? "true" : "false");
  }
  canvas.classList.toggle("is-brush", name === "brush");
  canvas.classList.toggle("is-paths", name === "paths");
  $("canvas-hint").textContent = name === "brush"
    ? "Drag to paint · right-drag to orbit · wheel to zoom"
    : name === "masks"
      ? "Mask and splat previews show in Map view · Preview mask redraws"
    : name === "paths"
      ? "Click to add a point or pad · drag to move · select then Delete · right-drag to orbit"
      : "Drag to orbit · wheel to zoom · double-click to reset camera";
  if (name === "paths") pathsScheduleOverlay();
  else if (state.mapMask) { state.mapMask = null; if (state.view === "map") refreshMap(); }
  renderPanel();
  updateLayerCards();
  drawGraph();
  if (name === "graph" && state.ready) refreshGraph();
}

// ---------------------------------------------------------------------------
// Left column layer cards (thumbnail + title + two detail lines) and the
// filter field above them. Cards replace the old 58px icon rail.
// ---------------------------------------------------------------------------
const LAYER_META = {
  generate: { title: "Generate", icon: "image", line1: "Presets and custom generators", line2: "fBm, ridged, billow, warp" },
  erosion: { title: "Erosion", icon: "zap", line1: "Hydraulic + thermal droplets", line2: "erosion, flow, sediment maps" },
  brush: { title: "Brush", icon: "gear", line1: "Paint height: raise, smooth", line2: "lower, flatten · undoable" },
  paths: { title: "Rivers, roads and pads", icon: "code", line1: "Click, drag and delete paths", line2: "carve · flatten pads · protect" },
  objects: { title: "Objects and CSG", icon: "file-binary", line1: "Box, cylinder, cone objects", line2: "terrain CSG · mesh CSG" },
  views: { title: "Views and maps", icon: "table", line1: "Terrain, Map and Mesh views", line2: "nine map layers · WebGL 2" },
  masks: { title: "Masks and splat", icon: "table", line1: "Mask generators, ops, splat", line2: "8-bit PNG splat export" },
  materials: { title: "Material layers", icon: "image", line1: "Layer stack with auto weights", line2: "shared core · splat planes" },
  colour: { title: "Colour and textures", icon: "image", line1: "Albedo stack and PNG textures", line2: "material channel bake" },
  export: { title: "Export", icon: "download", line1: "PNG, OBJ, STL, .terrane", line2: "local save slots and .tses" },
  library: { title: "Project library", icon: "book", line1: "Folders, tags, search", line2: "named local slots" },
};
function layerDetail(panel) {
  const s = state.stats;
  const g = state.gen;
  if (panel === "generate") return s ? `${g.preset === "custom" ? g.kind : g.preset} · ${s.width}×${s.height} · seed ${s.seed}` : LAYER_META.generate.line2;
  if (panel === "erosion") return s && s.hasMaps ? `maps ready · max ${Number(s.maxErosion).toFixed(3)}` : LAYER_META.erosion.line2;
  if (panel === "brush") return state.lastBrush ? `${state.lastBrush.tool} · ${state.lastBrush.changed_cells} cells changed` : LAYER_META.brush.line2;
  if (panel === "paths") { const p = pathsStatus(); return `${p.rivers.length} river(s) · ${p.roads.length} road(s) · ${p.pads.length} pad(s)`; }
  if (panel === "objects") { const p = objectsStatus(); return `${p.count} object(s)${p.report ? " · CSG done" : ""}`; }
  if (panel === "views") return `view: ${state.view}${state.view === "map" ? " · " + state.mapKind : ""}`;
  if (panel === "masks") return state.aux.masks.length ? `${state.aux.masks.length} masks · splat ${state.aux.splat ? state.aux.splat.materials.length + " materials" : "not initialized"}` : LAYER_META.masks.line2;
  if (panel === "materials") return state.materialsView && state.materialsView.layers.length ? `${state.materialsView.layers.length} layers · ${state.materialsView.digest.slice(0, 8)}` : LAYER_META.materials.line2;
  if (panel === "colour") return state.albedoView ? `${state.albedoView.layers.length} layers · ${state.albedoView.textures.length} textures` : LAYER_META.colour.line2;
  if (panel === "export") return LAYER_META.export.line2;
  if (panel === "library") {
    const nf = state.library.folders.length;
    const ns = state.persist.slots.length;
    return nf || ns ? `${nf} folder${nf === 1 ? "" : "s"} · ${ns} slot${ns === 1 ? "" : "s"}` : LAYER_META.library.line2;
  }
  return "";
}
function renderLayerCards() {
  const list = $("layer-list");
  if (!list) return;
  list.innerHTML = Object.entries(LAYER_META).map(([key, meta]) => `
    <button class="s2-Card tw-rail-btn" type="button" role="option" data-panel="${key}" aria-selected="${state.panel === key ? "true" : "false"}">
      <span class="s2-Card-thumbnail" aria-hidden="true"><span data-icon="${meta.icon}"></span></span>
      <span class="s2-Card-body">
        <span class="s2-Card-title">${esc(meta.title)}</span>
        <span class="s2-Card-detail">${esc(meta.line1)}</span>
        <span class="s2-Card-detail tw-layer-detail">${esc(layerDetail(key))}</span>
      </span>
    </button>`).join("");
  for (const b of list.querySelectorAll(".tw-rail-btn")) {
    b.addEventListener("click", () => selectPanel(b.dataset.panel));
  }
  for (const el of list.querySelectorAll("[data-icon]")) {
    el.innerHTML = icon(el.getAttribute("data-icon"), 16);
  }
  updateLayerCards();
}
function updateLayerCards() {
  const list = $("layer-list");
  if (!list) return;
  const q = ($("layer-filter") && $("layer-filter").value || "").trim().toLowerCase();
  let shown = 0;
  for (const card of list.querySelectorAll(".tw-rail-btn")) {
    const key = card.dataset.panel;
    const meta = LAYER_META[key];
    const detail = layerDetail(key);
    const d = card.querySelector(".tw-layer-detail");
    if (d) d.textContent = detail;
    const active = state.panel === key;
    card.classList.toggle("is-active", active);
    card.setAttribute("aria-selected", active ? "true" : "false");
    const hay = `${meta.title} ${meta.line1} ${detail}`.toLowerCase();
    const match = !q || hay.includes(q);
    card.hidden = !match;
    if (match) shown++;
  }
  let empty = list.querySelector(".tw-layer-empty");
  if (!shown) {
    if (!empty) {
      empty = document.createElement("div");
      empty.className = "tw-layer-empty";
      empty.textContent = "No layer matches this filter.";
      list.appendChild(empty);
    }
  } else if (empty) {
    empty.remove();
  }
}

// ---------------------------------------------------------------------------
// Right column node graph: a read-only SVG of the browser pipeline.
// Nodes reflect real state (generator preset, erosion maps, active view) and
// wires show the data flow. The desktop app edits the full graph.
// ---------------------------------------------------------------------------
const graph = { scale: 1, tx: 0, ty: 0, filter: "" };
function graphNodes() {
  const s = state.stats;
  const g = state.gen;
  const ero = state.lastErosion;
  const genLabel = g.preset === "custom" ? g.kind : g.preset;
  return [
    { id: "generator", cardId: "gen1", title: "Generator", sub: `${genLabel} · ${s ? s.width + "×" + s.height : "—"}`, x: 8, y: 16, panel: "generate" },
    { id: "erosion", cardId: "ero1", title: "Erosion", sub: ero && ero.hydraulic ? `${ero.hydraulic.droplets.toLocaleString("en-US")} droplets` : (s && s.hasMaps ? "maps present" : "not run yet"), x: 8, y: 104, panel: "erosion" },
    { id: "brush", cardId: "bsh1", title: "Brush", sub: state.lastBrush ? `last: ${state.lastBrush.tool}` : "paint height", x: 8, y: 192, panel: "brush" },
    { id: "maps", cardId: "map1", title: "Maps", sub: state.view === "map" ? `showing ${state.mapKind}` : (s && s.hasMaps ? "maps ready" : "needs erosion"), x: 176, y: 60, panel: "views" },
    { id: "output", cardId: "out1", title: "Export", sub: "PNG · OBJ · STL", x: 176, y: 148, panel: "export" },
  ];
}
const GRAPH_EDGES = [
  ["generator", "maps"], ["erosion", "maps"], ["erosion", "output"], ["brush", "maps"], ["maps", "output"],
];
let graphMeasure = null;
// Density-aware type metrics for the graph cards. They are the same Tier 3
// tokens the desktop node_card primitive uses: title --t3-node-title-font
// (font-label), sub/id --t3-node-sub-font (font-small), pad --t2-gap-l and
// gap --t2-gap-s. The card is 156 wide, the same as desktop node_rect, and
// the title budget is w - 2*pad - measured(id) - gap, the same as
// primitives::node_card, so a title truncates at the same character count on
// both surfaces at the same density (compact shrinks the fonts through the
// density tokens).
let graphMetricEl = null;
function tokenPx(name, fallback) {
  if (!graphMetricEl) {
    graphMetricEl = document.createElement("span");
    graphMetricEl.setAttribute("aria-hidden", "true");
    graphMetricEl.style.cssText = "position:absolute;visibility:hidden;pointer-events:none;height:0;overflow:hidden;";
    document.body.appendChild(graphMetricEl);
  }
  graphMetricEl.style.fontSize = `var(--${name})`;
  const v = parseFloat(getComputedStyle(graphMetricEl).fontSize);
  return Number.isFinite(v) ? v : fallback;
}
function graphMetrics() {
  return {
    titlePx: tokenPx("t3-node-title-font", 14),
    subPx: tokenPx("t3-node-sub-font", 12),
    pad: tokenPx("t2-gap-l", 8),
    gap: tokenPx("t2-gap-s", 2),
  };
}
function svgFont(weight, px) {
  return `${weight} ${px}px "Source Sans 3", sans-serif`;
}
// Measured single-line fit for SVG node labels: keeps the label inside its
// own row with an ellipsis; the full text stays in the SVG <title> tooltip.
function measureSvgText(text, weight, px) {
  if (!graphMeasure) graphMeasure = document.createElement("canvas").getContext("2d");
  graphMeasure.font = svgFont(weight, px);
  return graphMeasure.measureText(text).width;
}
function fitSvgText(text, maxW, weight, px) {
  graphMeasure = graphMeasure || document.createElement("canvas").getContext("2d");
  graphMeasure.font = svgFont(weight, px);
  if (graphMeasure.measureText(text).width <= maxW) return text;
  let lo = 0, hi = text.length;
  while (lo < hi) {
    const mid = Math.ceil((lo + hi) / 2);
    if (graphMeasure.measureText(text.slice(0, mid) + "…").width <= maxW) lo = mid;
    else hi = mid - 1;
  }
  return text.slice(0, lo).trimEnd() + "…";
}
// Node card 156 wide and 52 tall (same as desktop node_rect w=156 and the
// desktop title/sub baselines 19 and 38 in a 52 card).
const NODE_W = 156;
const NODE_H = 52;
const PORT_Y = NODE_H / 2;
const GRAPH_W = 340, GRAPH_H = 320;
function drawGraph() {
  const svg = $("graph-svg");
  if (!svg) return;
  const gv = state.graphView && Array.isArray(state.graphView.nodes) && state.graphView.nodes.length ? state.graphView : null;
  let nodes, edges, selectedId = "";
  if (gv) {
    const pos = {};
    nodes = gv.nodes.map((n, i) => {
      const x = 8 + (i % 2) * 168, y = 14 + Math.floor(i / 2) * 68;
      pos[n.id] = { x, y };
      return { id: n.id, cardId: n.id, title: n.kind, sub: n.type, x, y, panel: "graph" };
    });
    edges = (gv.connections || []).map((c) => [c.from.node, c.to.node]);
    selectedId = state.graphCfg.selected || "";
  } else {
    nodes = graphNodes();
    edges = GRAPH_EDGES;
  }
  const byId = Object.fromEntries(nodes.map((n) => [n.id, n]));
  const q = graph.filter.trim().toLowerCase();
  const gm = graphMetrics();
  const W = GRAPH_W, H = GRAPH_H;
  const wires = edges.map(([a, b]) => {
    const na = byId[a], nb = byId[b];
    if (!na || !nb) return "";
    const x1 = na.x + NODE_W, y1 = na.y + PORT_Y;
    const x2 = nb.x, y2 = nb.y + PORT_Y;
    const mid = (x1 + x2) / 2;
    const active = state.panel === na.panel || state.panel === nb.panel;
    return `<path class="tw-wire${active ? " is-active" : ""}" d="M ${x1} ${y1} C ${mid} ${y1}, ${mid} ${y2}, ${x2} ${y2}"></path>`;
  }).join("");
  const boxes = nodes.map((n) => {
    const match = q && (`${n.title} ${n.sub}`.toLowerCase().includes(q));
    const active = state.panel === n.panel && (!gv || !selectedId || selectedId === n.id);
    // Desktop node_card geometry: the id slot is reserved at up to 35% of the
    // card; the title gets w - 2*pad - measured(id) - gap; the sub line gets
    // w - 2*pad. Both are measured with the density-aware token font size.
    const idFull = n.cardId || "";
    const id = fitSvgText(idFull, NODE_W * 0.35, 400, gm.subPx);
    const idW = measureSvgText(id, 400, gm.subPx);
    const titleMax = Math.max(0, NODE_W - 2 * gm.pad - idW - gm.gap);
    const title = fitSvgText(n.title, titleMax, 600, gm.titlePx);
    const sub = fitSvgText(n.sub, NODE_W - 2 * gm.pad, 400, gm.subPx);
    return `<g class="tw-node s2-NodeCard${active ? " is-selected is-active" : ""}${match ? " is-match" : ""}" data-panel="${n.panel}" data-id="${esc(n.id)}" data-title-px="${gm.titlePx}" data-sub-px="${gm.subPx}" transform="translate(${n.x} ${n.y})">
      <title>${esc(n.title)} — ${esc(n.sub)}</title>
      <rect width="${NODE_W}" height="${NODE_H}" rx="8"></rect>
      <circle class="tw-node-port" cx="0" cy="${PORT_Y}" r="3"></circle>
      <text class="tw-node-title" x="${gm.pad}" y="19">${esc(title)}</text>
      <text class="tw-node-sub" x="${gm.pad}" y="38">${esc(sub)}</text>
      <text class="tw-node-id" x="${NODE_W - gm.pad}" y="19" text-anchor="end">${esc(id)}</text>
    </g>`;
  }).join("");
  svg.setAttribute("viewBox", `${-graph.tx / graph.scale} ${-graph.ty / graph.scale} ${W / graph.scale} ${H / graph.scale}`);
  svg.innerHTML = `<g>${wires}${boxes}</g>`;
  // The token font size is applied inline so it follows the density tokens
  // (the stylesheet's .tw-node text rule is a fixed base size).
  for (const t of svg.querySelectorAll(".tw-node-title")) t.style.fontSize = `${gm.titlePx}px`;
  for (const t of svg.querySelectorAll(".tw-node-sub, .tw-node-id")) t.style.fontSize = `${gm.subPx}px`;
  for (const node of svg.querySelectorAll(".tw-node")) {
    node.addEventListener("click", () => {
      if (gv) state.graphCfg.selected = node.dataset.id || "";
      selectPanel(node.dataset.panel);
    });
    node.style.cursor = "pointer";
  }
}
function graphZoom(factor) {
  graph.scale = Math.min(2.4, Math.max(0.6, graph.scale * factor));
  drawGraph();
}
function graphFit() {
  graph.scale = 1; graph.tx = 0; graph.ty = 0;
  drawGraph();
}

function switchView(view) {
  if (!["terrain", "map", "mesh"].includes(view)) return;
  state.view = view;
  for (const t of document.querySelectorAll(".tw-view-tab")) {
    const active = t.dataset.view === view;
    t.classList.toggle("is-active", active);
    t.setAttribute("aria-selected", active ? "true" : "false");
  }
  $("map-pick-wrap").hidden = view !== "map";
  if (view === "map") refreshMap();
  else { state.mapMask = null; $("canvas-msg").hidden = true; }
  draw();
}

// ---------------------------------------------------------------------------
// Exports and file open
// ---------------------------------------------------------------------------
function recordExportResident(bytes) {
  state.lastExportBytes = Number(bytes) || 0;
  state.memory.lastExportBytes = state.lastExportBytes;
  updatePersistUi();
}

function download(name, blob) {
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 4000);
}

async function exportTextureSet() {
  if (!state.ready) { setMessage("Generate terrain first", true); return; }
  setBusy("Building texture set…");
  await new Promise((r) => setTimeout(r, 20));
  try {
    const t0 = performance.now();
    const bytes = await state.engine.exportSet({});
    state.lastMs = performance.now() - t0;
    state.lastExportBytes = bytes.length;
    const name = `terrane-texture-set-${state.gridW}x${state.gridH}.zip`;
    download(name, new Blob([bytes], { type: "application/zip" }));
    setMessage(`Texture set exported: ${name} (${bytes.length.toLocaleString("en-US")} bytes, ${state.lastMs.toFixed(0)} ms)`);
  } catch (err) {
    setMessage(String((err && err.message) || err), true);
  } finally {
    setBusy(null);
  }
}

async function exportPngMap(kind) {
  if (!state.ready) { setMessage("Generate terrain first", true); return; }
  try {
    const t0 = performance.now();
    await new Promise((r) => setTimeout(r, 20));
    const bytes = await state.engine.exportPng(kind);
    const ms = performance.now() - t0;
    recordExportResident(bytes.length);
    download(`terrane-${kind}.png`, new Blob([bytes], { type: "image/png" }));
    setMessage(`PNG ${kind} exported: ${bytes.length.toLocaleString("en-US")} bytes in ${ms.toFixed(0)} ms`);
  } catch (err) {
    setMessage(String(err.message || err), true);
  }
}

// 16-bit grayscale PNG (big-endian samples) or uncompressed half-float
// OpenEXR of a scalar map, written by terrane-core inside the worker. Height
// is in height units; erosion and the other scalar maps are normalised to
// their 99.5th percentile (flow is log-scaled). Erosion needs erosion first.
async function exportRasterMap(format, kind) {
  if (!state.ready) { setMessage("Generate terrain first", true); return; }
  const bake = Boolean(state.exportBakeLayers) && kind === "height";
  const formats = {
    png16: { label: "PNG16", busy: "16-bit PNG", name: `terrane-${kind}-16bit.png`, mime: "image/png" },
    exr16: { label: "EXR16", busy: "EXR", name: `terrane-${kind}${bake ? "-layers" : ""}.exr`, mime: "image/x-exr" },
    exr32: { label: "EXR32", busy: "EXR", name: `terrane-${kind}${bake ? "-layers" : ""}.exr`, mime: "image/x-exr" },
    tiff16: { label: "TIFF16", busy: "16-bit TIFF", name: `terrane-${kind}-16bit.tiff`, mime: "image/tiff" },
    tiff32: { label: "TIFF32", busy: "32-bit TIFF", name: `terrane-${kind}-32bit.tiff`, mime: "image/tiff" },
    geotiff16: { label: "GEOTIFF16", busy: "16-bit GeoTIFF", name: `terrane-${kind}-geotiff16.tif`, mime: "image/tiff" },
    geotiff32: { label: "GEOTIFF32", busy: "32-bit GeoTIFF", name: `terrane-${kind}-geotiff32.tif`, mime: "image/tiff" },
    raw32: { label: "RAW32", busy: `RAW32 ${kind}`, name: `terrane-${kind}-raw32.raw`, mime: "application/octet-stream" },
  };
  const info = formats[format] || { label: format.toUpperCase(), busy: format.toUpperCase(), name: `terrane-${kind}.${format}`, mime: "application/octet-stream" };
  try {
    setBusy(`Writing ${kind} ${info.busy}…`);
    await new Promise((r) => setTimeout(r, 20));
    const t0 = performance.now();
    const bytes = await state.engine.exportRaster({ format, map: kind, bake });
    const ms = performance.now() - t0;
    recordExportResident(bytes.length);
    download(info.name, new Blob([bytes], { type: info.mime }));
    const a = state.aux;
    const layerNames = [...(a.masks || []).map((m) => `mask:${m.name}`), ...((a.splat && a.splat.materials) || []).map((m) => `splat:${m}`)];
    let note = "";
    if (bake) {
      if (format === "exr16" || format === "exr32") {
        note = ` with ${1 + layerNames.length} channels (height${layerNames.length ? " + " + layerNames.join(", ") : ""})`;
      } else if (layerNames.length) {
        note = `; ${info.label} drops ${layerNames.length} mask/splat layer(s): ${layerNames.join(", ")} (use Height EXR to bake them)`;
      }
    } else if (format === "raw32") {
      const ch = ["normal", "shaded", "colour"].includes(kind) ? 3 : 1;
      note = ` (${ch} interleaved float32 channel${ch > 1 ? "s" : ""})`;
    }
    setMessage(`${info.label} ${kind} exported${note}: ${bytes.length.toLocaleString("en-US")} bytes in ${ms.toFixed(0)} ms`);
  } catch (err) {
    setMessage(String((err && err.message) || err), true);
  } finally {
    setBusy(null);
  }
}

function exportPngView() {
  draw();
  canvas.toBlob((blob) => {
    if (!blob) { setMessage("Could not capture the viewport", true); return; }
    recordExportResident(blob.size);
    download(`terrane-${state.view}${state.view === "map" ? "-" + state.mapKind : ""}.png`, blob);
    setMessage(`Viewport PNG exported: ${blob.size.toLocaleString("en-US")} bytes`);
  }, "image/png");
}

async function exportMesh(format) {
  if (!state.ready) { setMessage("Generate terrain first", true); return; }
  try {
    setBusy(`Writing ${format.toUpperCase()}…`);
    await new Promise((r) => setTimeout(r, 20));
    const t0 = performance.now();
    const bytes = await state.engine.exportMesh({ format, maxVertices: state.meshMax });
    const ms = performance.now() - t0;
    const mime = format === "obj" ? "text/plain" : "application/octet-stream";
    recordExportResident(bytes.length);
    download(`terrane.${format}`, new Blob([bytes], { type: mime }));
    setMessage(`${format.toUpperCase()} exported: ${bytes.length.toLocaleString("en-US")} bytes in ${ms.toFixed(0)} ms`);
  } catch (err) {
    setMessage(String(err.message || err), true);
  } finally {
    setBusy(null);
  }
}

async function exportScene(format) {
  if (!state.ready) { setMessage("Generate terrain first", true); return; }
  try {
    setBusy(`Writing ${format.toUpperCase()} scene…`);
    await new Promise((r) => setTimeout(r, 20));
    const t0 = performance.now();
    const bytes = await state.engine.exportScene({ format, maxVertices: state.meshMax });
    const ms = performance.now() - t0;
    recordExportResident(bytes.length);
    download(`terrane.${format}`, new Blob([bytes], { type: format === "gltf" ? "model/gltf+json" : "model/gltf-binary" }));
    setMessage(`${format.toUpperCase()} exported: ${bytes.length.toLocaleString("en-US")} bytes in ${ms.toFixed(0)} ms`);
  } catch (err) {
    setMessage(String(err.message || err), true);
  } finally {
    setBusy(null);
  }
}

async function saveProject() {
  if (!state.ready) { setMessage("Generate terrain first", true); return; }
  try {
    setBusy("Encoding .terrane project…");
    await new Promise((r) => setTimeout(r, 20));
    const t0 = performance.now();
    const bytes = await state.engine.saveProject();
    const ms = performance.now() - t0;
    recordExportResident(bytes.length);
    download(`${(state.stats?.name || "terrane").replace(/[^a-zA-Z0-9_-]+/g, "_")}.terrane`, new Blob([bytes], { type: "application/octet-stream" }));
    setMessage(`Project saved: ${bytes.length.toLocaleString("en-US")} bytes in ${ms.toFixed(0)} ms (project schema v2)`);
  } catch (err) {
    setMessage(String(err.message || err), true);
  } finally {
    setBusy(null);
  }
}

$("file-open").addEventListener("change", async (ev) => {
  const file = ev.target.files && ev.target.files[0];
  ev.target.value = "";
  if (!file) return;
  setBusy("Opening .terrane project…");
  await new Promise((r) => setTimeout(r, 20));
  try {
    const buf = new Uint8Array(await file.arrayBuffer());
    // Resident guard from the project header (TERRANE\0, version, header
    // length, JSON header with width/height): a project open holds the
    // current snapshot plus the 128 MiB session copy and the last export
    // buffer; refuse before the worker decodes it when that is over ceiling.
    if (buf.length >= 16) {
      const dv = new DataView(buf.buffer, buf.byteOffset, 16);
      const hlen = dv.getUint32(12, true);
      if (hlen > 0 && 16 + hlen <= buf.length && hlen <= 65536) {
        try {
          const h = JSON.parse(new TextDecoder().decode(buf.subarray(16, 16 + hlen)));
          const g = Number(h.width) || 0;
          if (g > 0) {
            const guard = residentImportGuard(g, 1);
            if (guard) throw new Error(guard);
          }
        } catch (e) {
          if (/^Import refused/.test(String(e.message || e))) throw e;
        }
      }
    }
    const stats = await state.engine.loadProject(buf);
    await applyStats(stats);
    state.lastErosion = null;
    if (state.panel === "erosion") renderPanel();
    setMessage(`Opened ${file.name}: ${stats.width}×${stats.height}, ${Number(stats.cells).toLocaleString("en-US")} cells, project schema v2`);
  } catch (err) {
    setMessage(`Could not open ${file.name}: ${err.message || err}`, true);
  } finally {
    setBusy(null);
  }
});

// Heightmap import: 16-bit or 8-bit grayscale PNG or uncompressed single-channel
// OpenEXR, read and validated inside the worker (grid 64..=4096 and the
// resident plan including the last export buffer). On success the returned
// stats replace the current terrain and clear undo/redo.
$("file-heightmap").addEventListener("change", async (ev) => {
  const file = ev.target.files && ev.target.files[0];
  ev.target.value = "";
  if (!file) return;
  setBusy("Importing heightmap…");
  await new Promise((r) => setTimeout(r, 20));
  try {
    const buf = new Uint8Array(await file.arrayBuffer());
    const ext = (file.name.toLowerCase().split(".").pop() || "");
    let format = state.importFormat;
    if (format === "auto" && (ext === "raw" || ext === "bin")) format = "raw16";
    const stats = await state.engine.importHeightmapEx(buf, { format, width: state.importWidth, height: state.importHeight });
    state.lastExportBytes = 0;
    if (state.memory) state.memory.lastExportBytes = 0;
    state.lastErosion = null;
    await applyStats(stats);
    if (state.panel === "erosion" || state.panel === "generate") renderPanel();
    setMessage(`Heightfield imported from ${file.name}: ${stats.width}×${stats.height}, ${Number(stats.cells).toLocaleString("en-US")} cells`);
  } catch (err) {
    setMessage(`Could not import ${file.name}: ${err.message || err}`, true);
  } finally {
    setBusy(null);
  }
});

// Import mesh bytes as a placed object through the worker. `extra` holds
// picked-folder or ZIP files as [{ name, bytes }] relative to the main file.
async function runMeshImport(fileName, buf, extra) {
  const ext = (fileName.toLowerCase().split(".").pop() || "");
  if (ext !== "obj" && ext !== "stl" && ext !== "gltf" && ext !== "glb") {
    setMessage(`Mesh import failed: unsupported file type '.${ext || "?"}' (supported: .obj, .stl, .gltf and .glb)`, true);
    return;
  }
  setBusy("Importing mesh…");
  await new Promise((r) => setTimeout(r, 20));
  try {
    const stem = fileName.replace(/\.[^.]+$/, "");
    const spec = { format: ext, name: stem };
    if (extra && extra.length) spec.extra = extra;
    const res = await state.engine.importMesh(buf, spec);
    setMessage(res.message || "Mesh imported");
    const info = $("mesh-import-info");
    if (info) { info.hidden = false; info.textContent = res.message || ""; }
    await applyStats(res);
  } catch (err) {
    setMessage(String((err && err.message) || err), true);
  } finally {
    setBusy(null);
  }
}

function safePickedPath(name) {
  if (!name || name.includes("\\") || name.startsWith("/") || name.includes(":")) return null;
  const parts = [];
  for (const part of name.split("/")) {
    if (!part || part === ".") continue;
    if (part === "..") return null;
    parts.push(part);
  }
  return parts.length ? parts.join("/") : null;
}

function splitMainGltf(paths) {
  const gltfs = paths.filter((p) => /\.gltf$/i.test(p) && safePickedPath(p));
  if (!gltfs.length) throw new Error("no .gltf file was found in the picked folder or ZIP");
  gltfs.sort((a, b) => a.split("/").length - b.split("/").length || a.localeCompare(b));
  const main = gltfs[0];
  const dir = main.includes("/") ? main.slice(0, main.lastIndexOf("/") + 1) : "";
  return { main, dir };
}

// Import an OBJ, STL or glTF mesh as a placed object through the worker.
$("file-mesh").addEventListener("change", async (ev) => {
  const file = ev.target.files && ev.target.files[0];
  ev.target.value = "";
  if (!file) return;
  const buf = new Uint8Array(await file.arrayBuffer());
  await runMeshImport(file.name, buf, []);
});

// Picked-folder multi-file glTF: the main .gltf plus buffers/images under
// the same folder travel together; names are relative to that folder.
$("file-mesh-folder").addEventListener("change", async (ev) => {
  const files = Array.from(ev.target.files || []);
  ev.target.value = "";
  if (!files.length) return;
  try {
    const paths = files.map((f) => ({ file: f, path: safePickedPath(f.webkitRelativePath || f.name) }));
    const { main, dir } = splitMainGltf(paths.map((p) => p.path).filter(Boolean));
    let total = 0;
    const extra = [];
    let mainBytes = null;
    for (const { file, path } of paths) {
      if (!path) throw new Error(`picked file '${file.name}' has an unsafe path`);
      if (path === main) {
        mainBytes = new Uint8Array(await file.arrayBuffer());
        total += mainBytes.length;
      } else if (path.startsWith(dir)) {
        const rel = path.slice(dir.length);
        if (!safePickedPath(rel)) throw new Error(`picked file '${rel}' has an unsafe path`);
        const bytes = new Uint8Array(await file.arrayBuffer());
        total += bytes.length;
        if (total > 64 * 1024 * 1024) throw new Error("picked folder is too large (maximum 64 MiB total)");
        extra.push({ name: rel, bytes });
      }
    }
    if (total > 64 * 1024 * 1024) throw new Error("picked folder is too large (maximum 64 MiB total)");
    if (!mainBytes) throw new Error("the main .gltf file could not be read from the picked folder");
    await runMeshImport(main.split("/").pop(), mainBytes, extra);
  } catch (err) {
    setMessage(`Mesh import failed: ${String((err && err.message) || err)}`, true);
  }
});

function zipCrc32(u8) {
  let crc = 0xFFFFFFFF;
  for (let i = 0; i < u8.length; i++) {
    crc ^= u8[i];
    for (let k = 0; k < 8; k++) crc = (crc >>> 1) ^ (0xEDB88320 & -(crc & 1));
  }
  return (crc ^ 0xFFFFFFFF) >>> 0;
}

async function readZipEntries(buf) {
  const dv = new DataView(buf.buffer, buf.byteOffset, buf.byteLength);
  const min = Math.max(0, buf.length - 65557);
  let eocd = -1;
  for (let i = buf.length - 22; i >= min; i--) {
    if (dv.getUint32(i, true) === 0x06054b50) { eocd = i; break; }
  }
  if (eocd < 0) throw new Error("ZIP is truncated or has no end-of-central-directory record");
  const count = dv.getUint16(eocd + 10, true);
  const cdSize = dv.getUint32(eocd + 12, true);
  const cdOff = dv.getUint32(eocd + 16, true);
  if (count === 0xffff || cdOff === 0xffffffff || cdSize === 0xffffffff) {
    throw new Error("ZIP64 archives are not supported; use a standard ZIP under 64 MiB");
  }
  if (cdOff + cdSize > buf.length) throw new Error("ZIP central directory is truncated");
  const dec = new TextDecoder("utf-8");
  const entries = [];
  let pos = cdOff;
  let declaredTotal = 0;
  for (let i = 0; i < count; i++) {
    if (pos + 46 > buf.length || dv.getUint32(pos, true) !== 0x02014b50) throw new Error("ZIP central directory is damaged");
    const flags = dv.getUint16(pos + 8, true);
    const method = dv.getUint16(pos + 10, true);
    const crc = dv.getUint32(pos + 16, true);
    const comp = dv.getUint32(pos + 20, true);
    const uncomp = dv.getUint32(pos + 24, true);
    const nlen = dv.getUint16(pos + 28, true);
    const elen = dv.getUint16(pos + 30, true);
    const clen = dv.getUint16(pos + 32, true);
    const local = dv.getUint32(pos + 42, true);
    if (pos + 46 + nlen > buf.length) throw new Error("ZIP entry name is truncated");
    const rawName = dec.decode(buf.subarray(pos + 46, pos + 46 + nlen));
    const name = safePickedPath(rawName);
    if (!name) throw new Error(`ZIP entry '${rawName}' has an unsafe path and is refused`);
    if (flags & 1) throw new Error(`ZIP entry '${name}' is encrypted and cannot be read`);
    if (comp === 0xffffffff || uncomp === 0xffffffff || local === 0xffffffff) throw new Error("ZIP64 entries are not supported");
    if (method !== 0 && method !== 8) throw new Error(`ZIP entry '${name}' uses unsupported compression method ${method} (only stored and deflate are supported)`);
    if (uncomp > 64 * 1024 * 1024) throw new Error(`ZIP entry '${name}' is too large (maximum 64 MiB)`);
    declaredTotal += uncomp;
    if (declaredTotal > 64 * 1024 * 1024) throw new Error("ZIP expands to more than 64 MiB and is refused");
    if (local + 30 > buf.length || dv.getUint32(local, true) !== 0x04034b50) throw new Error(`ZIP local header for '${name}' is damaged`);
    const lnlen = dv.getUint16(local + 26, true);
    const lelen = dv.getUint16(local + 28, true);
    const start = local + 30 + lnlen + lelen;
    if (start + comp > buf.length) throw new Error(`ZIP entry '${name}' is truncated`);
    entries.push({ name, method, crc, comp, uncomp, data: buf.subarray(start, start + comp) });
    pos += 46 + nlen + elen + clen;
  }
  return entries;
}

async function extractZipEntry(entry) {
  let out;
  if (entry.method === 0) {
    out = entry.data.slice();
  } else {
    if (typeof DecompressionStream === "undefined") {
      throw new Error(`ZIP entry '${entry.name}' is deflate-compressed and this browser has no DecompressionStream; use a stored ZIP`);
    }
    const stream = new Blob([entry.data]).stream().pipeThrough(new DecompressionStream("deflate-raw"));
    out = new Uint8Array(await new Response(stream).arrayBuffer());
  }
  if (out.length !== entry.uncomp) throw new Error(`ZIP entry '${entry.name}' has an inconsistent size`);
  if (zipCrc32(out) !== entry.crc) throw new Error(`ZIP entry '${entry.name}' failed its CRC32 check`);
  return out;
}

// Picked ZIP multi-file glTF: stored and deflate entries are read in the
// browser; encrypted, ZIP64, unsupported-compression, traversal and oversized
// archives are refused with a clear message.
$("file-mesh-zip").addEventListener("change", async (ev) => {
  const file = ev.target.files && ev.target.files[0];
  ev.target.value = "";
  if (!file) return;
  try {
    const raw = new Uint8Array(await file.arrayBuffer());
    if (raw.length > 64 * 1024 * 1024) throw new Error("ZIP is too large (maximum 64 MiB)");
    const entries = await readZipEntries(raw);
    const { main, dir } = splitMainGltf(entries.map((e) => e.name));
    let mainBytes = null;
    const extra = [];
    for (const entry of entries) {
      if (entry.name === main) {
        mainBytes = await extractZipEntry(entry);
      } else if (entry.name.startsWith(dir)) {
        const rel = entry.name.slice(dir.length);
        extra.push({ name: rel, bytes: await extractZipEntry(entry) });
      }
    }
    if (!mainBytes) throw new Error("the main .gltf file is missing from the ZIP");
    await runMeshImport(main.split("/").pop(), mainBytes, extra);
  } catch (err) {
    setMessage(`Mesh import failed: ${String((err && err.message) || err)}`, true);
  }
});

// ---------------------------------------------------------------------------
// Status dialog and theme
// ---------------------------------------------------------------------------
function buildStatusBody() {
  const s = state.stats;
  const ver = state.engine ? state.engine.version : "?";
  $("status-body").innerHTML = `
    <p><strong>Terrane Web</strong> runs the repository's own <code>terrane-core</code> ${esc(ver)} compiled to WebAssembly (${state.engine ? (state.engine.wasmBytes / 1024).toFixed(0) + " KB" : "?"}) and draws with ${esc(state.backend)}. Current grid: ${s ? `${s.width}×${s.height} (${Number(s.cells).toLocaleString("en-US")} cells)` : "none yet"}.</p>
    <p><a class="s2-Link" href="workbench.html">Component workbench</a>: every Spectrum 2 primitive in every state, dark and light, comfortable and compact.</p>
    <h3>What works</h3>
    <ul>
      <li><strong>Generators:</strong> the five core presets (alpine, island, canyon, badlands, dunes) and custom fBm, ridged, billow and domain-warped fBm, with seed, grid 64–4096, world size, height scale and sea level.</li>
      <li><strong>Off the main thread:</strong> every <code>terrane-core</code> call runs in a Web Worker, so the page keeps responding during long erosion runs. Hydraulic erosion runs wave by wave through the core's <code>HydraulicErosion</code> API, and the busy label shows the droplets and waves the core has really finished plus the elapsed time.</li>
      <li><strong>Erosion:</strong> hydraulic erosion (droplets, capacity, erosion and deposition rates, inertia, gravity, evaporation, min slope, brush radius, max steps, wave size, seed) and thermal erosion (talus angle, iterations, rate). Erosion maps are stored and shown in the Map view.</li>
      <li><strong>Brush:</strong> raise, lower, smooth, flatten and erode with radius and strength, painted by dragging on the Terrain or Map view; undo and redo. The erode brush runs a deterministic local erosion simulation and writes the terrain height layer plus the erosion and deposition maps; each drag is one undo step in the same history stack as path edits.</li>
      <li><strong>Rivers, roads and pads:</strong> polyline paths edited on the viewport (click to add a point, drag a point to move it, select and delete a point, delete the path). Rivers take width, depth, bed slope, meander noise, meander frequency and bank falloff; roads take width, shoulder, cut/fill mode, max cut slope, max fill slope and crown. Carving runs <code>terrane-core</code> <code>carve_rivers</code> / <code>carve_roads</code> as one undoable edit and stores the carved-river and road masks, shown in the Map view. Pads (switch Edit paths to Pads) are placed with a viewport click, dragged to move, edited for radius, falloff and target height, or removed; <code>flatten_pads</code> levels each pad into the terrain as one undo step and pads are stored in <code>project.pads</code> for the project protect mask. Paths, pads and parameters are saved in the <code>.terrane</code> project and <code>.tses</code> sessions and restored on open.</li>
      <li><strong>Views:</strong> lit 3D terrain mesh, 3D wireframe mesh, and 2D map layers (shaded, height, normal, colour, flow, sediment, erosion, deposition, wetness) in WebGL 2, with a WebGL 1 fallback (<code>?gl=1</code>).</li>
      <li><strong>Export:</strong> PNG map from <code>terrane-core</code>, 16-bit grayscale PNG and uncompressed half-float OpenEXR of the height and erosion maps (also flow, deposition, wetness, sediment and shaded), 16-bit and 32-bit TIFF and GeoTIFF (<code>raster_bytes_with_georef</code> with <code>GeoRef::from_heightfield</code>; 16-bit for height, shaded, colour and normal maps, 32-bit for every supported map), RAW32 height, PNG viewport snapshot, OBJ, binary STL, glTF and GLB meshes, <code>.terrane</code> project save (schema v2) and open.</li>
      <li><strong>Import:</strong> heightfield import from a 16-bit or 8-bit grayscale PNG, uncompressed single-channel OpenEXR (half or float), uncompressed single-channel TIFF or GeoTIFF (16-bit unsigned or 32-bit float) and RAW (raw16/raw32 with width and height) through the Generate panel; the grid must be 64–4096 per side and the import is priced against the resident memory plan (including the last export buffer) before the terrain is replaced. OBJ, binary or ASCII STL and glTF/GLB meshes import through the Export panel (<code>parse_obj</code>/<code>parse_stl</code>/<code>parse_gltf</code>/<code>parse_glb</code> and <code>validate_objects</code>) as placed objects in <code>project.objects</code>, one undo step, with clear refusals for empty, malformed, too-large or unsupported files.</li>
      <li><strong>Masks and splat:</strong> mask layers from <code>terrane-core</code>'s generators (slope, height, curvature, flow, wetness, noise, painted) with invert, blur, erode, dilate, levels and combine operations and a painted dab, plus a splat map with one normalized weight plane per material (assign from a mask, paint dabs) and an 8-bit PNG splat export (RGB8 preview or grayscale8 material plane). Masks and splat are priced against the 1,024 MiB resident budget before allocation, show in the Map view, are saved in <code>.terrane</code> envelope 7 and <code>.tses</code> version 3, and are cleared when the grid changes.</li>
      <li><strong>Project library:</strong> folders and tags over the named local save slots. Create, rename and delete folders; put tags on a slot; search slots by name or tag; filter by folder and by exact tag; rename a slot, move it between folders and delete it inside its folder. Folders and tags are additive meta records in this browser's IndexedDB, so old slot records load with no folder and no tags and the 512 MiB per-slot session budget is unchanged.</li>
      <li><strong>Local save:</strong> the current terrain and its undo/redo stacks are encoded snapshot by snapshot by the worker (<code>tw_session_part</code>) and stored as separate IndexedDB records in a named slot (slots 1–3 exist by default; extra named slots can be created, renamed or deleted). Each slot has a 512 MiB budget, priced by <code>tw_session_plan</code> before encoding; a session over budget is refused with a message and the last saved session is kept. A session can be exported to a part-based <code>.tses</code> file (format version 3: a header plus separate snapshot parts, same 512 MiB budget, part-by-part encode and restore) and imported back; old part-based version 2 files and single-blob version 1 <code>.tses</code> files (128 MiB cap) still import and migrate to version 3 on the next export. Quota or read errors are shown, not hidden.</li>
      <li><strong>Memory plan and refusal:</strong> grids are planned from the written memory plan (24 bytes/cell with all maps, current terrain plus undo snapshots, plus a 128 MiB session copy and the last export buffer still resident); a request above the 1,024 MiB resident ceiling is refused before any wasm allocation. 4096×4096 fits with 1 undo step (896 MiB plan, leaving 128 MiB for the last export buffer); 8192×8192 needs about 3,200 MiB and is refused. A session or project import is refused before staging anything when its resident worst case plus the last export buffer is above the ceiling. The Local save panel shows the measured peak wasm memory.</li>
    </ul>
    <h3>Missing against the desktop app</h3>
    <ul>
      <li>wgpu offscreen renderer (colour render with materials and objects) and the tile render farm.</li>
      <li>Node graph editor, material layers, colour/albedo stack, textures and painted protect mask layers.</li>
      <li>8192 grid: the browser ceiling is 4096×4096 with 1 undo step (memory plan in <code>web/README.md</code>; 8192×8192 needs about 3,200 MiB and is refused by the plan with a clear message under the 1,024 MiB resident ceiling). One Web Worker runs the core, with no shared-memory threads.</li>
      <li>Local saves synced between browsers or devices: folders, tags, search and filter work over the named slots in this browser profile, with <code>.tses</code> export/import for moving a session; slots, folders and tags stay in one browser profile. Importing a bad file shows an error and keeps the current terrain.</li>
    </ul>
    <h3>Not tested</h3>
    <ul>
      <li>A hardware GPU, Safari on macOS, iOS and a physical phone are not tested. The main browser check runs in headless Chromium with SwiftShader (software GL). CI also runs a separate Firefox check (headed under Xvfb with software GL), recorded separately in <code>web/checks/firefox.json</code>, and a Linux Playwright WebKit check, recorded separately in <code>web/checks/webkit.json</code>. WebKit on Linux is not Safari on macOS or iOS; when WebKit or its WebGL cannot start on the runner, that run is reported as a named untested case instead of a pass.</li>
      <li>Local persistence was tested in headless Chromium with a normal profile; the 8192 refusal is a pre-flight plan check (8192² was not allocated). 4096×4096 is priced and guarded at 896 MiB plus the last export buffer; its measured peak is recorded in <code>web/README.md</code> after the 1.4.0 measurement run. Browsers in private mode or with a full quota show a "Local save failed" message instead of saving.</li>
      <li>Exports, maps and heights are copied once out of the worker (transferred buffers). Thermal erosion runs as one core call after the hydraulic waves, so progress counts hydraulic droplets and then shows the thermal phase, not per-iteration thermal progress.</li>
    </ul>`;
}

function openModal(id) { $(id).hidden = false; }
function closeModal(id) { $(id).hidden = true; }

function currentTheme() {
  return document.documentElement.getAttribute("data-color-mode") || "dark";
}
function applyTheme(mode) {
  document.documentElement.setAttribute("data-color-mode", mode);
  try { localStorage.setItem("terrane-web-theme", mode); } catch (e) {}
  const eff = mode === "auto" ? (window.matchMedia && window.matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark") : mode;
  $("theme-icon").innerHTML = icon(eff === "light" ? "sun" : "moon", 16);
  $("theme-toggle").title = `Colour mode: ${mode}`;
}
function cycleTheme() {
  const cur = currentTheme();
  const next = cur === "dark" ? "light" : cur === "light" ? "auto" : "dark";
  applyTheme(next);
}
function currentDensity() {
  return document.documentElement.getAttribute("data-density") === "compact" ? "compact" : "comfortable";
}
function applyDensity(mode) {
  const d = mode === "compact" ? "compact" : "comfortable";
  document.documentElement.setAttribute("data-density", d);
  try { localStorage.setItem("terrane-web-density", d); } catch (e) {}
  const el = $("density-icon");
  if (el) el.innerHTML = icon("rows", 16);
  const btn = $("density-toggle");
  if (btn) btn.title = `Density: ${d}`;
  // Node labels truncate with density-aware token metrics, so redraw.
  if ($("graph-svg")) drawGraph();
}
function toggleDensity() {
  applyDensity(currentDensity() === "compact" ? "comfortable" : "compact");
}

// ---------------------------------------------------------------------------
// Boot
// ---------------------------------------------------------------------------
function clearViewState() {
  resetCamera();
  switchView("terrain");
  $("canvas-msg").hidden = true;
  state.lastBrush = null;
  updateBrushReport();
  state.lastErosion = null;
  updateErosionReport();
  setMessage("View reset: camera back to default, Terrain view, brush and erosion reports cleared");
  renderPanel();
}

// Context handed to the river/road path editor (paths.js).
const pathsCtx = {
  state,
  canvas,
  pointerToTerrain,
  projectTerrain: projectTerrainPoint,
  switchView,
  applyStats,
  setMessage,
  setBusy,
  updateReadoutNow: () => updateReadout(),
};

function wireStaticUi() {
  document.querySelectorAll("[data-icon]").forEach((el) => {
    el.innerHTML = icon(el.getAttribute("data-icon"), 16);
  });
  $("brand-icon").innerHTML = `<svg viewBox="0 0 24 24" width="20" height="20" aria-hidden="true"><path fill="currentColor" d="M2 19 L8.5 7.5 L12 12 L15.5 5 L22 19 Z"/></svg>`;
  applyTheme(currentTheme());
  applyDensity(currentDensity());
  initPaths(pathsCtx);
  renderLayerCards();
  for (const t of document.querySelectorAll(".tw-view-tab")) {
    t.addEventListener("click", () => switchView(t.dataset.view));
  }
  $("layer-filter").addEventListener("input", updateLayerCards);
  $("graph-filter").addEventListener("input", (ev) => { graph.filter = ev.target.value; drawGraph(); });
  $("btn-graph-edit").addEventListener("click", () => selectPanel("graph"));
  $("btn-graph-fit").addEventListener("click", graphFit);
  $("btn-graph-centre").addEventListener("click", graphFit);
  $("btn-graph-in").addEventListener("click", () => graphZoom(1.2));
  $("btn-graph-out").addEventListener("click", () => graphZoom(1 / 1.2));
  $("tb-new").addEventListener("click", async () => {
    Object.assign(state.gen, { preset: "alpine", kind: "fbm", frequency: 3, octaves: 7, lacunarity: 2, gain: 0.5, warpStrength: 0.09, warpFrequency: 2, warpOctaves: 4, seed: 7, size: 256, name: "Terrane", worldSizeM: 4096, heightScaleM: 900, seaLevelM: 0 });
    switchView("terrain");
    selectPanel("generate");
    await doGenerate();
    renderPanel();
  });
  $("tb-save").addEventListener("click", () => saveProject());
  $("tb-clear").addEventListener("click", () => clearViewState());
  $("tb-undo").addEventListener("click", () => doUndo());
  $("tb-redo").addEventListener("click", () => doRedo());
  $("tb-map").addEventListener("click", () => { selectPanel("views"); switchView("map"); });
  $("tb-materials").addEventListener("click", () => selectPanel("materials"));
  $("act-generate").addEventListener("click", () => doGenerate());
  $("act-erode").addEventListener("click", () => { selectPanel("erosion"); doErode(); });
  $("act-undo").addEventListener("click", () => doUndo());
  $("act-redo").addEventListener("click", () => doRedo());
  $("act-reset").addEventListener("click", () => resetCamera());
  $("act-save").addEventListener("click", () => saveProject());
  $("act-open").addEventListener("click", () => $("file-open").click());
  $("act-png").addEventListener("click", () => exportPngMap(state.exportMapKind));
  $("act-obj").addEventListener("click", () => exportMesh("obj"));
  $("act-stl").addEventListener("click", () => exportMesh("stl"));
  $("act-copy").addEventListener("click", () => {
    navigator.clipboard?.writeText(JSON.stringify(window.__terrane.status(), null, 2)).catch(() => {});
    setMessage("Status JSON copied");
  });
  $("act-clear").addEventListener("click", () => clearViewState());
  drawGraph();
  $("map-kind").addEventListener("change", (ev) => {
    state.mapKind = ev.target.value;
    state.auxPreview = null;
    if ($("map-kind")) $("map-kind").disabled = false;
    state.mapMask = null;
    refreshMap();
    draw();
  });
  $("btn-open").addEventListener("click", () => $("file-open").click());
  $("btn-export").addEventListener("click", () => selectPanel("export"));
  $("btn-status").addEventListener("click", () => { buildStatusBody(); openModal("modal-status"); });
  $("banner-status-link").addEventListener("click", () => { buildStatusBody(); openModal("modal-status"); });
  $("theme-toggle").addEventListener("click", cycleTheme);
  $("density-toggle")?.addEventListener("click", toggleDensity);
  $("btn-zoom-in").addEventListener("click", () => { state.camera.dist = Math.max(1.05, state.camera.dist * 0.86); });
  $("btn-zoom-out").addEventListener("click", () => { state.camera.dist = Math.min(6, state.camera.dist * 1.16); });
  $("btn-reset-cam").addEventListener("click", () => resetCamera());
  $("btn-undo").addEventListener("click", () => doUndo());
  $("btn-redo").addEventListener("click", () => doRedo());
  $("btn-generate-quick").addEventListener("click", () => doGenerate());
  for (const el of document.querySelectorAll("[data-close]")) {
    el.addEventListener("click", () => closeModal("modal-" + el.getAttribute("data-close")));
  }
  window.addEventListener("keydown", (ev) => {
    const tag = (ev.target && ev.target.tagName) || "";
    if (tag === "INPUT" || tag === "SELECT" || tag === "TEXTAREA") return;
    if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === "z") {
      ev.preventDefault();
      if (ev.shiftKey) doRedo(); else doUndo();
    } else if (ev.key.toLowerCase() === "r") {
      resetCamera();
    } else if (ev.key === "Escape") {
      closeModal("modal-status");
    }
  });
}

$("file-session").addEventListener("change", async (ev) => {
  const file = ev.target.files && ev.target.files[0];
  ev.target.value = "";
  if (!file) return;
  await importSession(file);
});

async function boot() {
  wireStaticUi();
  try {
    initGL();
  } catch (err) {
    setMessage("WebGL could not start: " + (err.message || err), true);
    $("canvas-msg").textContent = "WebGL is not available in this browser.";
    $("canvas-msg").hidden = false;
  }
  updateStatus();
  try {
    state.engine = await enginePromise;
    const build = await fetch("build.json").then((r) => (r.ok ? r.json() : null)).catch(() => null);
    if (build) $("build-id").textContent = `${build.version} · ${build.commit}`;
    // Read the active save slot and slot summaries, then restore the locally
    // saved session; otherwise build the opening terrain (alpine preset at 256²).
    await initPersist();
    const restored = await restoreLocalSession();
    if (restored && !restored.error && state.ready) {
      const s = state.stats;
      setMessage(`Restored locally saved terrain: ${s.width}×${s.height} (${Number(s.cells).toLocaleString("en-US")} cells), ${state.persist.undo} undo and ${state.persist.redo} redo snapshots (${state.persist.bytes.toLocaleString("en-US")} bytes) · Terrane core ${state.engine.version} · ${state.backend}`);
    } else {
      setMessage("Generating the opening alpine terrain with terrane-core…");
      const stats = await state.engine.generate(currentGenParams());
      state.lastMs = 0;
      await applyStats(stats);
      if (restored && restored.error) {
        setMessage(`Local save could not be restored (${restored.error}); generated the opening terrain instead.`, true);
      } else {
        setMessage(`Ready: Terrane core ${state.engine.version} in WebAssembly (${(state.engine.wasmBytes / 1024).toFixed(0)} KB) in a Web Worker · ${state.backend}`);
      }
    }
    selectPanel("generate");
    draw();
    // Optional ?grid=N request: goes through the same memory-plan budget as
    // the Generate button, so ?grid=4096 reports a clean refusal.
    const qGrid = new URLSearchParams(location.search).get("grid");
    if (qGrid !== null && qGrid !== "") {
      await requestGenerate(qGrid);
      renderPanel();
    }
  } catch (err) {
    setMessage("Could not start Terrane Web: " + (err.message || err), true);
  }
}

// Test hook for web/scripts/check-web.mjs (reads state only; actions go through the UI).
window.__terrane = {
  status: () => ({
    ready: state.ready,
    backend: state.backend,
    coreVersion: state.engine ? state.engine.version : "",
    wasmBytes: state.engine ? state.engine.wasmBytes : 0,
    worker: Boolean(state.engine && state.engine.worker),
    view: state.view,
    mapKind: state.mapKind,
    panel: state.panel,
    gridW: state.gridW,
    gridH: state.gridH,
    cells: state.gridW * state.gridH,
    stats: state.stats,
    lastMs: state.lastMs,
    draws: state.draws,
    canvas: {
      width: canvas.width,
      height: canvas.height,
      cssWidth: canvas.clientWidth,
      cssHeight: canvas.clientHeight,
      dpr: Math.min(window.devicePixelRatio || 1, 2),
    },
    busy: state.busy,
    lastError: state.lastError,
    message: state.message,
    camera: { ...state.camera },
    brush: { ...state.brush },
    seaLevelM: state.stats?.seaLevelM,
    heightScaleM: state.stats?.heightScaleM,
    mapBytes: state.mapData ? state.mapData.raster.length : 0,
    mapW: state.mapData ? state.mapData.width : 0,
    mapMean: state.mapData ? state.mapData.raster.reduce((a, b) => a + b, 0) / (state.mapData.raster.length || 1) : -1,
    progressLog: state.progressLog ? state.progressLog.slice() : [],
    lastErosion: state.lastErosion || null,
    paths: pathsStatus(),
    objects: objectsStatus(),
    graphView: state.graphView ? JSON.parse(JSON.stringify(state.graphView)) : null,
    graphPlugins: (state.graphPlugins || []).map((p) => ({ ...p })),
    graphRefused: state.graphRefused || "",
    graphCfg: { ...state.graphCfg },
    lastGraphEval: state.lastGraphEval ? JSON.parse(JSON.stringify(state.lastGraphEval)) : null,
    materialsView: state.materialsView ? JSON.parse(JSON.stringify(state.materialsView)) : null,
    albedoView: state.albedoView ? JSON.parse(JSON.stringify(state.albedoView)) : null,
    lastExportBytes: state.lastExportBytes || 0,
    memory: {
      peakWasmBytes: state.memory.peakWasmBytes || 0,
      workerPeakWasmBytes: state.memory.workerPeakWasmBytes || 0,
      lastExportBytes: state.lastExportBytes || 0,
      workerIndex: state.memory.workerIndex || 1,
      memoryBytes: state.memory.memoryBytes || 0,
      wasmBytes: state.memory.wasmBytes || 0,
      jsHeapBytes: (typeof performance !== "undefined" && performance.memory) ? performance.memory.usedJSHeapSize : null,
      jsHeapLimitBytes: (typeof performance !== "undefined" && performance.memory) ? performance.memory.jsHeapSizeLimit : null,
    },
    lastRefusal: state.lastRefusal ? { size: state.lastRefusal.size, message: state.lastRefusal.message, plan: state.lastRefusal.plan } : null,
    recycle: {
      count: state.recycle.count,
      lastError: state.recycle.lastError,
      last: state.recycle.last ? JSON.parse(JSON.stringify(state.recycle.last)) : null,
    },
    aux: {
      active: state.aux.active,
      masks: (state.aux.masks || []).map((m) => ({ ...m })),
      splat: state.aux.splat ? { materials: state.aux.splat.materials.slice(), means: state.aux.splat.means.slice(), cells: state.aux.splat.cells } : null,
      maskBytes: state.aux.maskBytes,
      splatBytes: state.aux.splatBytes,
      lastMessage: state.aux.lastMessage,
      lastRefused: state.aux.lastRefused,
      lastPaint: state.aux.lastPaint ? { ...state.aux.lastPaint } : null,
      exportBytes: state.aux.exportBytes,
      exportMessage: state.aux.exportMessage,
      preview: state.auxPreview ? { ...state.auxPreview } : null,
    },
    persist: {
      supported: state.persist.supported,
      state: state.persist.state,
      slot: state.persist.slot,
      slotName: state.persist.slotName,
      encoding: state.persist.encoding ? { current: state.persist.encoding.current, undo: state.persist.encoding.undo.slice(), redo: state.persist.encoding.redo.slice() } : null,
      slots: (state.persist.slots || []).map((x) => ({ ...x })),
      bytes: state.persist.bytes,
      savedAt: state.persist.savedAt,
      undo: state.persist.undo,
      redo: state.persist.redo,
      droppedUndo: state.persist.droppedUndo,
      droppedRedo: state.persist.droppedRedo,
      grid: state.persist.grid,
      masks: (state.persist.masks || []).map((m) => ({ ...m })),
      splat: state.persist.splat ? JSON.parse(JSON.stringify(state.persist.splat)) : null,
      error: state.persist.error,
      saves: state.persist.saves,
      saveMs: state.persist.saveMs,
      idbMs: state.persist.idbMs,
      restoreMs: state.persist.restoreMs,
    },
  }),
  memory: async () => {
    await sampleMemory();
    updatePersistUi();
    return {
      ...state.memory,
      jsHeapBytes: (typeof performance !== "undefined" && performance.memory) ? performance.memory.usedJSHeapSize : null,
      jsHeapLimitBytes: (typeof performance !== "undefined" && performance.memory) ? performance.memory.jsHeapSizeLimit : null,
    };
  },
  requestGrid: (size, seed) => requestGenerate(size, seed),
  gridPlan: (size) => gridPlan(Number(size)),
  residentGuard: (size, undo, lastExport) => residentImportGuard(Number(size), undo, lastExport),
  graphMetrics: () => graphMetrics(),
  recycle: (reason) => recycleEngine(reason || "manual"),
  sessionHeader: (sizes) => state.engine.sessionHeader(sizes),
  benchErode: async (params) => {
    const t0 = performance.now();
    const stats = await state.engine.erode(params);
    return { ms: performance.now() - t0, maxErosion: stats.maxErosion, mean: stats.mean };
  },
  renderNow: () => readPixelStats(),
  // Read the current drawing buffer without calling draw(), so a check can
  // prove that a resize (or any other trigger) drew a frame by itself.
  frameNow: () => readFrameStats(),
  heightSum: () => {
    if (!state.height) return 0;
    let s = 0;
    for (let i = 0; i < state.height.length; i++) s += state.height[i];
    return s;
  },
  heightSqSum: () => {
    if (!state.height) return 0;
    let s = 0;
    for (let i = 0; i < state.height.length; i++) s += state.height[i] * state.height[i];
    return s;
  },
  heightSample: (u, v) => sampleHeight(u, v),
  viewportPoint: (u, v) => {
    // Return a client point inside the canvas for a normalized map position
    // (used only by the check to aim a real pointer drag).
    const rect = canvas.getBoundingClientRect();
    if (state.view === "map") {
      const w = rect.width;
      const h = rect.height;
      if (w >= h) {
        const side = h;
        const x0 = (w - side) / 2;
        return { x: rect.left + x0 + u * side, y: rect.top + v * side };
      }
      const side = w;
      const y0 = (h - side) / 2;
      return { x: rect.left + u * side, y: rect.top + y0 + v * side };
    }
    const pt = projectTerrainPoint(u, v);
    return { x: rect.left + pt.x, y: rect.top + pt.y };
  },
};

boot();
