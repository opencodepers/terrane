// Main-thread client for the terrane-core worker (src/engine-worker.js).
//
// Returns the same method surface as wasm.js, but every method returns a
// Promise. Results are plain values or typed arrays moved back from the worker
// by transfer, so there is no extra copy in the page for maps, heights,
// exports and project files.

export async function createEngine(workerUrl = new URL("./engine-worker.js", import.meta.url)) {
  if (typeof Worker === "undefined") throw new Error("this browser has no Web Worker support");
  const worker = new Worker(workerUrl, { type: "module" });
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
    memory: () => call("memory"),
    generate: (params) => call("generate", params),
    erode: (params) => call("erode", params),
    erodeChunked: (params, onProgress) => callWithProgress("erodeChunked", [params], onProgress),
    brush: (params) => call("brush", params),
    map: (name) => call("map", name),
    height: () => call("height"),
    stats: () => call("stats"),
    undo: () => call("undo"),
    redo: () => call("redo"),
    exportPng: (kind) => call("exportPng", kind),
    exportMesh: (params) => call("exportMesh", params),
    saveProject: () => call("saveProject"),
    loadProject: (buf) => call("loadProject", buf),
    sessionSave: () => call("sessionSave"),
    sessionLoad: (buf) => call("sessionLoad", buf),
    sessionPlan: () => call("sessionPlan"),
    sessionPart: (kind, index = 0) => call("sessionPart", kind, index),
    sessionHeader: (sizes) => call("sessionHeader", sizes),
    sessionStageBegin: () => call("sessionStageBegin"),
    sessionStageTarget: (kind, index = 0) => call("sessionStageTarget", kind, index),
    sessionStagePart: (buf) => call("sessionStagePart", buf),
    sessionCommit: () => call("sessionCommit"),
    terminate: () => worker.terminate(),
  };
}
