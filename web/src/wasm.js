// Loader for the Terrane WebAssembly core (crates/terrane-web).
//
// Plain Rust compiled to wasm32-unknown-unknown with no imports and no
// wasm-bindgen. JSON requests go in through a shared input buffer; results
// come back as bytes or text in the output buffer. Views are copied right
// after each call because a growing memory detaches old ArrayBuffers.

export async function loadEngine(url) {
  const response = await fetch(url);
  if (!response.ok) throw new Error(`could not load terrane-core (${response.status} ${response.statusText})`);
  const bytes = await response.arrayBuffer();
  const { instance } = await WebAssembly.instantiate(bytes, {});
  const ex = instance.exports;
  const encoder = new TextEncoder();
  const decoder = new TextDecoder();
  const memory = () => ex.memory.buffer;

  function writeInput(data) {
    const buf = typeof data === "string" ? encoder.encode(data) : data;
    // Matches tw_input_ptr's cap in crates/terrane-web/src/lib.rs. Refuse
    // larger writes instead of copying past the input buffer.
    if (buf.length > 256 << 20) throw new Error(`input is ${buf.length} bytes, above the 256 MiB worker input cap`);
    const ptr = ex.tw_input_ptr(buf.length);
    new Uint8Array(memory(), ptr, buf.length).set(buf);
    return buf.length;
  }

  function message() {
    const len = ex.tw_message_len();
    if (!len) return "";
    return decoder.decode(new Uint8Array(memory(), ex.tw_message_ptr(), len));
  }

  function outputBytes() {
    return new Uint8Array(memory(), ex.tw_output_ptr(), ex.tw_output_len()).slice();
  }

  function outputText() {
    return decoder.decode(outputBytes());
  }

  function call(code) {
    if (code !== 0) throw new Error(message() || "terrane-core rejected the call");
  }

  function jsonCall(fn, input) {
    if (input !== undefined) writeInput(input);
    call(fn());
    return JSON.parse(outputText());
  }

  const version = decoder.decode(new Uint8Array(memory(), ex.tw_version_ptr(), ex.tw_version_len()));

  return {
    wasmBytes: bytes.byteLength,
    version,
    memoryBytes() {
      return ex.memory.buffer.byteLength;
    },

    generate(params) {
      return jsonCall(ex.tw_new, JSON.stringify(params));
    },
    erode(params) {
      return jsonCall(ex.tw_erode, JSON.stringify(params));
    },
    erodeBegin(params) {
      return jsonCall(ex.tw_erode_begin, JSON.stringify(params));
    },
    erodeStep(waves = 1) {
      writeInput(JSON.stringify({ waves }));
      call(ex.tw_erode_step());
      return JSON.parse(outputText());
    },
    erodeFinish() {
      writeInput("");
      call(ex.tw_erode_finish());
      return JSON.parse(outputText());
    },
    brush(params) {
      return jsonCall(ex.tw_brush, JSON.stringify(params));
    },
    // Extended erosion processes (fluvial, coastal, wind, glacial, snow, debris)
    // through core ProcessParams::apply_masked with optional mask and protect.
    process(params) {
      return jsonCall(ex.tw_process, JSON.stringify(params));
    },
    // Rivers and roads: get/set paths, carve, render a carved-corridor mask.
    // Returns the JSON reply; actions that render a mask also carry `raster`.
    paths(input) {
      const meta = jsonCall(ex.tw_paths, JSON.stringify(input || {}));
      if (meta && meta.hasRaster) {
        return { ...meta, raster: new Uint8Array(memory(), ex.tw_raster_ptr(), ex.tw_raster_len()).slice() };
      }
      return meta;
    },
    // Mesh objects and CSG: get/add/update/remove objects and run core CSG.
    objects(input) {
      return jsonCall(ex.tw_objects, JSON.stringify(input || {}));
    },
    map(name) {
      writeInput(name);
      call(ex.tw_map());
      const meta = JSON.parse(outputText());
      const raster = new Uint8Array(memory(), ex.tw_raster_ptr(), ex.tw_raster_len()).slice();
      return { ...meta, raster };
    },
    height() {
      const n = ex.tw_height_len();
      return new Float32Array(memory(), ex.tw_height_ptr(), n).slice();
    },
    stats() {
      return jsonCall(ex.tw_stats);
    },
    undo() {
      return jsonCall(ex.tw_undo);
    },
    redo() {
      return jsonCall(ex.tw_redo);
    },
    exportPng(name) {
      writeInput(name);
      call(ex.tw_export_png());
      return outputBytes();
    },
    // 16-bit PNG or EXR of a scalar map: { format: "png16" | "exr16", map }.
    exportRaster(spec) {
      writeInput(JSON.stringify(spec));
      call(ex.tw_export_raster());
      return outputBytes();
    },
    exportMesh(params) {
      writeInput(JSON.stringify(params));
      call(ex.tw_export_mesh());
      return outputBytes();
    },
    // Full scene as glTF (self-contained JSON) or GLB bytes: { format, maxVertices }.
    exportScene(spec) {
      writeInput(JSON.stringify(spec));
      call(ex.tw_export_scene());
      return outputBytes();
    },
    saveProject() {
      writeInput("");
      call(ex.tw_save_project());
      return outputBytes();
    },
    loadProject(bytes) {
      return jsonCall(ex.tw_load_project, bytes);
    },
    // Raw file bytes of a grayscale PNG (16-bit or 8-bit) or uncompressed
    // single-channel OpenEXR heightmap; returns the core stats JSON.
    importHeightmap(bytes) {
      return jsonCall(ex.tw_import_heightmap, bytes);
    },
    // Heightmap import with a format header: PNG, EXR, TIFF and GeoTIFF are
    // detected from the bytes; RAW uses { format: "raw16" | "raw32", width, height }.
    // Layout: 4-byte little-endian JSON header length, JSON header, file bytes.
    importHeightmapEx(bytes, spec) {
      const header = encoder.encode(JSON.stringify(spec || {}));
      const packed = new Uint8Array(4 + header.length + bytes.length);
      new DataView(packed.buffer).setUint32(0, header.length, true);
      packed.set(header, 4);
      packed.set(bytes, 4 + header.length);
      return jsonCall(ex.tw_import_heightmap_ex, packed);
    },
    // Import an OBJ or STL mesh as a placed object through the shared core
    // parsers. Layout matches importHeightmapEx: 4-byte LE JSON header length,
    // JSON spec { format: "obj" | "stl" | "auto", name }, file bytes.
    importMesh(bytes, spec) {
      // Optional picked-folder/ZIP files travel after the main file; the
      // header lists each extra name and byte length in order.
      const extra = (spec && Array.isArray(spec.extra)) ? spec.extra : [];
      const headerSpec = Object.assign({}, spec || {});
      delete headerSpec.extra;
      if (extra.length) {
        headerSpec.files = extra.map((f) => ({ name: f.name, bytes: f.bytes.length }));
      }
      const header = encoder.encode(JSON.stringify(headerSpec));
      let total = 4 + header.length + bytes.length;
      for (const f of extra) total += f.bytes.length;
      const packed = new Uint8Array(total);
      new DataView(packed.buffer).setUint32(0, header.length, true);
      packed.set(header, 4);
      packed.set(bytes, 4 + header.length);
      let pos = 4 + header.length + bytes.length;
      for (const f of extra) {
        packed.set(f.bytes, pos);
        pos += f.bytes.length;
      }
      return jsonCall(ex.tw_import_mesh, packed);
    },
    sessionSave() {
      writeInput("");
      call(ex.tw_session_save());
      const bytes = outputBytes();
      // The blob carries its own JSON header with snapshot lengths and bytes.
      let meta = null;
      try {
        const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
        const headerLen = view.getUint32(8, true);
        meta = JSON.parse(decoder.decode(bytes.subarray(12, 12 + headerLen)));
      } catch (e) {
        meta = null;
      }
      return { bytes, meta };
    },
    sessionLoad(bytes) {
      writeInput(bytes);
      call(ex.tw_session_load());
      return JSON.parse(outputText());
    },
    sessionPlan() {
      return jsonCall(ex.tw_session_plan);
    },
    sessionPart(kind, index = 0) {
      writeInput(JSON.stringify({ kind, index }));
      call(ex.tw_session_part());
      return outputBytes();
    },
    // Prefix + JSON header of a part-based .tses export (format version 2).
    // Input: { current: bytes, undo: [bytes], redo: [bytes] }.
    sessionHeader(sizes) {
      writeInput(JSON.stringify(sizes));
      call(ex.tw_session_container_header());
      return outputBytes();
    },
    sessionStageBegin() {
      return jsonCall(ex.tw_session_stage_begin);
    },
    sessionStageTarget(kind, index = 0) {
      return jsonCall(ex.tw_session_stage_target, JSON.stringify({ kind, index }));
    },
    sessionStagePart(bytes) {
      writeInput(bytes);
      call(ex.tw_session_stage_part());
      return JSON.parse(outputText());
    },
    sessionCommit() {
      return jsonCall(ex.tw_session_commit);
    },
    // Mask and splat actions return the core's JSON status; a preview action
    // also fills the raster buffer with a downsampled RGBA image.
    mask(payload) {
      writeInput(JSON.stringify(payload));
      call(ex.tw_mask());
      const meta = JSON.parse(outputText());
      if (meta.preview) {
        const raster = new Uint8Array(memory(), ex.tw_raster_ptr(), ex.tw_raster_len()).slice();
        return { ...meta, raster };
      }
      return meta;
    },
    // Shared-core node graph: status/list/add/remove/connect/disconnect/evaluate/reset.
    graph(payload) {
      writeInput(JSON.stringify(payload));
      call(ex.tw_graph());
      return JSON.parse(outputText());
    },
    // Pick a .wasm/.wat plugin file: packed 4-byte LE JSON header, JSON spec,
    // plugin bytes. The core validates it through the shared wasmi sandbox.
    graphPlugin(bytes, spec) {
      const header = encoder.encode(JSON.stringify(spec || {}));
      const packed = new Uint8Array(4 + header.length + bytes.length);
      new DataView(packed.buffer).setUint32(0, header.length, true);
      packed.set(header, 4);
      packed.set(bytes, 4 + header.length);
      writeInput(packed);
      call(ex.tw_graph());
      return JSON.parse(outputText());
    },
    // Albedo colour layer stack, PNG textures and baked material channels.
    albedo(payload) {
      writeInput(JSON.stringify(payload));
      call(ex.tw_albedo());
      const meta = JSON.parse(outputText());
      if (meta.preview) {
        const raster = new Uint8Array(memory(), ex.tw_raster_ptr(), ex.tw_raster_len()).slice();
        return { ...meta, raster };
      }
      return meta;
    },
    // PNG texture import: packed 4-byte LE JSON header, JSON spec, PNG bytes.
    albedoImport(bytes, spec) {
      const header = encoder.encode(JSON.stringify(spec || {}));
      const packed = new Uint8Array(4 + header.length + bytes.length);
      new DataView(packed.buffer).setUint32(0, header.length, true);
      packed.set(header, 4);
      packed.set(bytes, 4 + header.length);
      writeInput(packed);
      call(ex.tw_albedo());
      return JSON.parse(outputText());
    },
    // Material layers: shared core MaterialLayer stack and auto_weights; a
    // preview action also fills the raster buffer with a downsampled RGBA map.
    materials(payload) {
      writeInput(JSON.stringify(payload));
      call(ex.tw_materials());
      const meta = JSON.parse(outputText());
      if (meta.preview) {
        const raster = new Uint8Array(memory(), ex.tw_raster_ptr(), ex.tw_raster_len()).slice();
        return { ...meta, raster };
      }
      return meta;
    },
    splat(payload) {
      writeInput(JSON.stringify(payload));
      call(ex.tw_splat());
      const meta = JSON.parse(outputText());
      if (meta.preview) {
        const raster = new Uint8Array(memory(), ex.tw_raster_ptr(), ex.tw_raster_len()).slice();
        return { ...meta, raster };
      }
      return meta;
    },
    // One-action texture set: ZIP with height/normal/AO/splat-or-mask and manifest.
    exportSet() {
      writeInput("{}");
      call(ex.tw_export_set());
      return outputBytes();
    },
    // 8-bit PNG splat export: { kind: "preview" } or { kind: "plane", material }.
    exportSplat(spec) {
      writeInput(JSON.stringify(spec));
      call(ex.tw_export_splat());
      return outputBytes();
    },
    lastMessage: message,
  };
}
