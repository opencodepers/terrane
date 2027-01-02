// Main-thread client for the terrane-core worker (src/engine-worker.js).
//
// Returns the same method surface as wasm.js, but every method returns a
// Promise. Results are plain values or typed arrays moved back from the worker
// by transfer, so there is no extra copy in the page for maps, heights,
// exports and project files.

export async function createEngine(workerUrl = new URL("./engine-worker.js", import.meta.url)) {
  if (typeof Worker === "undefined") throw new Error("this browser has no Web Worker support");
  const url = new URL(workerUrl);
  if (typeof location !== "undefined" && location.search) url.search = location.search;
  const worker = new Worker(url, { type: "module" });
  let nextId = 1;
  const pending = new Map();
  worker.onmessage = (ev) => {
    const msg = ev.data || {};
    const entry = pending.get(msg.id);
    if (!entry) return;
    if (msg.progress && !("ok" in msg)) {
      if (entry.onProgress) entry.onProgress(msg.progress);
      return;
    }
    pending.delete(msg.id);
    if (msg.ok) entry.resolve(msg.result);
    else entry.reject(new Error(msg.error || "terrane-core rejected the call"));
  };
  worker.onerror = (ev) => {
    const err = new Error(ev.message || "terrane-core worker failed to start");
    for (const [, entry] of pending) entry.reject(err);
    pending.clear();
  };
  const call = (method, ...args) => new Promise((resolve, reject) => {
    const id = nextId++;
    pending.set(id, { resolve, reject });
    worker.postMessage({ id, method, args });
  });
  const callTransfer = (method, args, transfer) => new Promise((resolve, reject) => {
    const id = nextId++;
    pending.set(id, { resolve, reject });
    worker.postMessage({ id, method, args }, transfer);
  });
  const callWithProgress = (method, args, onProgress) => new Promise((resolve, reject) => {
    const id = nextId++;
    pending.set(id, { resolve, reject, onProgress });
    worker.postMessage({ id, method, args });
  });
  const meta = await call("meta");
  return {
    version: meta.version,
    wasmBytes: meta.wasmBytes,
    worker: true,
    threads: meta.threads || 1,
    mode: meta.mode || "single-thread",
    memory: () => call("memory"),
    generate: (params) => call("generate", params),
    erode: (params) => call("erode", params),
    erodeChunked: (params, onProgress) => callWithProgress("erodeChunked", [params], onProgress),
    brush: (params) => call("brush", params),
    paths: (input) => call("paths", input),
    objects: (input) => call("objects", input),
    process: (params) => call("process", params),
    map: (name) => call("map", name),
    height: () => call("height"),
    stats: () => call("stats"),
    undo: () => call("undo"),
    redo: () => call("redo"),
    exportPng: (kind) => call("exportPng", kind),
    exportRaster: (spec) => call("exportRaster", spec),
    exportMesh: (params) => call("exportMesh", params),
    saveProject: () => call("saveProject"),
    loadProject: (buf) => call("loadProject", buf),
    importHeightmap: (buf) => call("importHeightmap", buf),
    importHeightmapEx: (buf, spec) => call("importHeightmapEx", buf, spec),
    importMesh: (buf, spec) => call("importMesh", buf, spec),
    exportScene: (spec) => call("exportScene", spec),
    sessionSave: () => call("sessionSave"),
    sessionLoad: (buf) => call("sessionLoad", buf),
    sessionPlan: () => call("sessionPlan"),
    sessionPart: (kind, index = 0) => call("sessionPart", kind, index),
    sessionHeader: (sizes) => call("sessionHeader", sizes),
    sessionStageBegin: () => call("sessionStageBegin"),
    sessionStageTarget: (kind, index = 0) => call("sessionStageTarget", kind, index),
    sessionStagePart: (buf) => {
      const b = buf instanceof Uint8Array ? buf : new Uint8Array(buf);
      // Move the snapshot buffer to the worker instead of cloning it; the
      // page no longer needs it once the part is staged.
      if (b.byteOffset === 0 && b.byteLength === b.buffer.byteLength) {
        return callTransfer("sessionStagePart", [b], [b.buffer]);
      }
      return call("sessionStagePart", b);
    },
    sessionCommit: () => call("sessionCommit"),
    mask: (payload) => call("mask", payload),
    splat: (payload) => call("splat", payload),
    graph: (payload) => call("graph", payload),
    graphPlugin: (buf, spec) => call("graphPlugin", buf, spec),
    materials: (payload) => call("materials", payload),
    albedo: (payload) => call("albedo", payload),
    albedoImport: (buf, spec) => call("albedoImport", buf, spec),
    exportSplat: (spec) => call("exportSplat", spec),
    exportSet: () => call("exportSet"),
    terminate: () => worker.terminate(),
  };
}
