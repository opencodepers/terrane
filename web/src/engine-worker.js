// Web Worker that owns the terrane-core WebAssembly module.
//
// Every call into terrane-core (generation, erosion, brush, maps, exports and
// project files) runs here, off the page's main thread, so a long erosion run
// does not freeze the interface. The worker is a thin pass-through: it adds no
// physics and no caching, it only forwards each call and transfers the result
// buffers back.

import { loadEngine } from "./wasm.js";

let enginePromise = null;
function engine() {
  if (!enginePromise) enginePromise = loadEngine(new URL("../terrane_web.wasm", import.meta.url).href);
  return enginePromise;
}

self.onmessage = async (ev) => {
  const { id, method, args } = ev.data || {};
  try {
    const ex = await engine();
    if (method === "meta") {
      self.postMessage({ id, ok: true, result: { version: ex.version, wasmBytes: ex.wasmBytes, worker: true } });
      return;
    }
    if (method === "erodeChunked") {
      // Run the core's incremental hydraulic erosion one wave per call and
      // post its real progress to the page between calls.
      let progress = ex.erodeBegin(args[0]);
      self.postMessage({ id, progress });
      while (!progress.finished) {
        progress = ex.erodeStep(1);
        self.postMessage({ id, progress });
      }
      const result = ex.erodeFinish();
      self.postMessage({ id, ok: true, result });
      return;
    }
    if (typeof ex[method] !== "function") throw new Error(`unknown engine method '${method}'`);
    const result = ex[method](...(args || []));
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
