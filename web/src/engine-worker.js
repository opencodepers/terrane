// Web Worker that owns the terrane-core WebAssembly module.
//
// Every call into terrane-core (generation, erosion, brush, maps, exports and
// project files) runs here, off the page's main thread, so a long erosion run
// does not freeze the interface. The worker is a thin pass-through: it adds no
// physics and no caching, it only forwards each call and transfers the result
// buffers back. It also tracks the high-water mark of the wasm linear memory
// (WebAssembly.Memory.buffer.byteLength after every core call), which is the
// peak wasm memory reading the page reports.

import { loadEngine } from "./wasm.js";

let enginePromise = null;
let peakWasmBytes = 0;
function engine() {
  if (!enginePromise) enginePromise = loadEngine(new URL("../terrane_web.wasm", import.meta.url).href);
  return enginePromise;
}
function sample(ex) {
  try {
    const bytes = ex.memoryBytes();
    if (bytes > peakWasmBytes) peakWasmBytes = bytes;
  } catch (err) {
    // A detached buffer cannot be measured; keep the last valid peak.
  }
}

self.onmessage = async (ev) => {
  const { id, method, args } = ev.data || {};
  try {
    const ex = await engine();
    sample(ex);
    if (method === "meta") {
      self.postMessage({ id, ok: true, result: { version: ex.version, wasmBytes: ex.wasmBytes, worker: true, memoryBytes: ex.memoryBytes(), peakWasmBytes } });
      return;
    }
    if (method === "memory") {
      self.postMessage({ id, ok: true, result: { wasmBytes: ex.wasmBytes, memoryBytes: ex.memoryBytes(), peakWasmBytes } });
      return;
    }
    if (method === "erodeChunked") {
      // Run the core's incremental hydraulic erosion one wave per call and
      // post its real progress to the page between calls.
      let progress = ex.erodeBegin(args[0]);
      sample(ex);
      self.postMessage({ id, progress });
      while (!progress.finished) {
        progress = ex.erodeStep(1);
        sample(ex);
        self.postMessage({ id, progress });
      }
      const result = ex.erodeFinish();
      sample(ex);
      self.postMessage({ id, ok: true, result });
      return;
    }
    if (typeof ex[method] !== "function") throw new Error(`unknown engine method '${method}'`);
    const result = ex[method](...(args || []));
    sample(ex);
    const transfer = [];
    if (result instanceof Uint8Array || result instanceof Float32Array || result instanceof ArrayBuffer) {
      transfer.push(result.buffer);
    } else if (result && result.raster instanceof Uint8Array) {
      transfer.push(result.raster.buffer);
    } else if (result && result.bytes instanceof Uint8Array) {
      transfer.push(result.bytes.buffer);
    }
    self.postMessage({ id, ok: true, result }, transfer);
  } catch (err) {
    self.postMessage({ id, ok: false, error: String((err && err.message) || err) });
  }
};
