# Terrane Web

The browser build of Terrane, live at <https://opencodepers.github.io/terrane/>.
No install, no account, no server: a static site that runs the repository's own
`terrane-core` as WebAssembly and draws the terrain and its maps with WebGL.
Preview builds use `.github/workflows/preview.yml` (`workflow_dispatch`), which
uploads a `terrane-preview-<run_id>` artifact with a not-stable page and leaves
the stable Pages deploy untouched; see `docs/DEPLOYMENT.md`.

## What it is

- **Solver:** `crates/terrane-web` is a small `cdylib` for
  `wasm32-unknown-unknown` around `terrane-core` (presets and generators,
  hydraulic and thermal erosion, brush edits, map rasters, height statistics,
  PNG/OBJ/STL writers and the project file reader/writer). It exposes a plain C
  ABI (`tw_new`, `tw_erode`, `tw_brush`, `tw_map`, `tw_export`, `tw_save`,
  `tw_load`, `tw_erode_begin`/`tw_erode_step`/`tw_erode_finish`,
  `tw_session_save`/`tw_session_load`, …) and needs no wasm-bindgen. The
  stable release build measured in v1.9.0 is 2,516,608 bytes, SHA-256
  `11d6c8aafec04db452f11d8be77cb30d7f66db016f76c7e63561ddfded0249ae`
  (`docs/measurements/v1.9.0-item5.md`); the optional threaded preview module
  is 2,198,429 bytes (SHA-256
  `743ff0f1bf551257b9ecc4377090cede536b54308b85b7e9f225e26137bb287d`).
- **Worker:** `web/src/engine-worker.js` owns the wasm module and runs every
  `terrane-core` call off the main thread; `web/src/engine-client.js` is the
  Promise-based client the page awaits. The page keeps rendering and taking
  input during long erosion runs. When a large session export or import
  finishes and the engine is idle, the page recycles the worker: it drops the
  old worker, starts a new one (fresh wasm linear memory) and re-imports the
  current terrain and undo/redo stacks through the same part-based path as
  `.tses` import (`tw_session_plan` / `tw_session_part` / `sessionStagePart` /
  `sessionCommit`). After an export the parts already fetched for the file are
  reused (no second encode); after an import the old worker encodes the parts
  again. Undo/redo counts, the current slot record and the page state survive.
  The page reports the whole-session peak and the current worker's peak
  separately.
- **Renderer:** `web/src/app.js` is plain ES modules. The Terrain view draws a
  lit triangle mesh (solid or wireframe), the Map view draws a textured quad of
  the core's map raster, in WebGL 2, with a WebGL 1 fallback (`?gl=1`, or when
  WebGL 2 is missing). Orbit, zoom, pan and double-click reset work on the
  terrain; the brush paints on the terrain or the map.
- **App:** Adobe Spectrum 2. `web/src/spectrum-tokens.css` is generated from
  `@adobe/spectrum-tokens` 15.9.1 by `tools/spectrum2/generate.mjs` and
  `web/src/s2.css` holds every S2 component. Fonts: Adobe Clean (if installed)
  then self-hosted Source Sans 3 and Inter with OFL files. The layout follows
  the mockup: top toolbar, left column (filter, layer cards, parameters,
  two-column action grid), centre viewport with floating bar and hint, right
  node-graph panel, thin status bar; on phones the columns stack. See
  [docs/SPECTRUM2.md](../docs/SPECTRUM2.md). `window.__terrane` is the test
  hook the browser check uses.
- **Grid:** 64×64 to 4096×4096 cells (default 256×256 using 65,536 cells). The
  core supports up to 8192×8192; the browser ceiling is 4096×4096 with 1 undo
  step (written plan 896 MiB, leaving 128 MiB for the last export buffer under
  the 1,024 MiB resident ceiling) and refuses any request above that from the
  written memory plan before allocating (8192×8192 needs about 3,200 MiB
  resident and is refused with a message; `?grid=8192` shows it). Every core
  call runs in a Web Worker so the page stays responsive.

## What works

- **Generators:** the five core presets (alpine, island, canyon, badlands,
  dunes) and the custom `fbm`, `ridged`, `billow` and domain-warped `fbm`
  generators, with seed, grid size, world size, height scale and sea level.
- **Erosion:** hydraulic erosion (droplets, capacity, erosion and deposition
  rates, inertia, gravity, evaporation, min slope, brush radius, max steps,
  wave size, seed) and thermal erosion (talus angle, iterations, rate). Erosion
  stores its maps and they appear in the Map view. Hydraulic erosion runs wave
  by wave through `terrane_core::HydraulicErosion`, so the busy label shows the
  core's finished droplet and wave counts (and the thermal phase). Mask layers
  and protect masks run the same core evaluation as the desktop:
  `terrane_core::protect::project_protect_mask` (stored rivers, roads, pads and
  a painted mask layer named `protect`) combined as `base * (1 - protect)` by
  `combine_with_mask`, then passed to `HydraulicErosion` and
  `erode_thermal_masked`. The Erosion panel has a mask-layer picker and a
  Protect switch with margin and feather. Extended processes run
  `terrane_core::erosion_extra::ProcessParams::apply_masked` for fluvial,
  coastal, wind, glacial, snow and debris with the same mask layer and Protect
  settings, iterations and seed; each run is one undo step and reports in
  `stats.erosion.process`. Thermal erosion also takes optional stratification
  hardness: the Erosion panel sends `strata {layers, seed}`, wasm builds core
  `strata_hardness` and passes it to `erode_thermal_masked` together with the
  mask; the report adds `usedHardness` and `strata`, strata without thermal is
  refused, and bad layer counts are refused by the core. Measurements:
  `docs/measurements/v1.7.1-item2.md`, `docs/measurements/v1.7.0-item5.md`,
  `docs/measurements/v1.7.0-item2.md`.
- **Brush:** raise, lower, smooth, flatten and Erode (deterministic local
  erosion simulation writing the erosion and deposition maps) with radius and
  strength, painted by dragging on the Terrain or Map view; stroke-level undo
  and redo in the same history stack as path edits.
- **Masks and splat:** mask layers from `terrane-core` generators (slope,
  height, curvature, flow, wetness, noise, painted, protect rivers and roads
  with corridor margin and feather) with invert, blur, erode,
  dilate, levels and combine operations and painted dabs; a splat map with one
  normalized weight plane per material (grass, rock, sand, snow by default, add
  a material, assign from a mask or the whole field, replace switch, paint
  dabs); 8-bit PNG splat export (RGB8 preview and grayscale8 material plane).
  Masks and splat are cleared when the grid changes; they are saved in
  `.terrane` (envelope 7) and `.tses` (version 3) files and in local save slots.
  Over-budget mask or splat operations are refused before allocation against
  the 1,024 MiB resident plan.
- **Colour stacks and textures:** the left-rail Colour and textures panel exposes the shared core colour layer stack: colour, slope, height, noise, splat-mask and texture layers with opacity, blend and enabled controls; PNG import for albedo, roughness and normal textures; texture mapping with tiling, scale, rotation and triplanar projection; roughness and normal channel settings; and Map view previews for albedo, roughness and normal. Bake and previews run through `terrane_core::color::bake_color` in the worker, priced against the 1,024 MiB plan including texture pixels and bake allocation, and `.terrane` save/open keeps layers, mapping and textures (`docs/measurements/v1.9.0-item2.md`). Previews are 2D map rasters, not 3D PBR shading.
- **Rivers and roads:** polyline paths edited on the viewport (click adds a
  point, drag moves a point, select and delete a point, delete the path).
  Rivers take width, depth, bed slope, meander noise, meander frequency and
  bank falloff; roads take width, shoulder, cut/fill mode, max cut slope, max
  fill slope and crown. Carving runs `terrane-core` `carve_rivers` /
  `carve_roads` as one undoable edit and stores the carved-river and road
  masks, shown in the Map view. Paths and parameters are saved in the
  `.terrane` project and restored on open. Pads are edited on the map with
  `Edit paths` → Pads: click adds a pad and flattens it with core
  `flatten_pads`, drag moves and re-flattens, the panel edits radius, falloff
  and target height, remove and undo are one step each; pads live in
  `project.pads`, join `project_protect_mask` for erosion Protect and survive
  `.terrane` and `.tses` (`docs/measurements/v1.7.1-item4.md`).
- **Mesh objects and CSG:** the Objects and CSG panel adds boxes, cylinders
  and cones through the worker; core `csg_terrain_heightfield` runs union,
  subtract and intersect with the heightfield, and core `csg_mesh_objects` runs
  union, subtract and intersect between two objects into a new embedded object.
  Each action is one undo step, reports cell/triangle counts, and objects are
  saved in `.terrane`, `.tses` and local slots
  (`docs/measurements/v1.7.1-item3.md`).
- **Project library:** folders and tags over the named local save slots;
  search by name or tag, filter by folder or exact tag, rename a slot, move it
  between folders, delete inside a folder, create/rename/delete folders (slots
  move to Unfiled). Folders, tags and slot metadata are browser-local (this
  browser profile only; nothing is uploaded or synced). The part-based `.tses`
  export writes the active slot's name, folder name and tags into an additive
  `library` field of the version 3 header (validated by the core), and Import
  session restores them onto the target slot, recreating a missing folder;
  reload keeps them (`docs/measurements/v1.7.0-item4.md`). Slot cards show the saved mask layers (name and bytes) and
  splat materials/weight bytes from the slot metadata; old slot records load
  with no layers listed. Folders and tags are additive IndexedDB meta records,
  so old slot records load with no folder and no tags; the 512 MiB per-slot
  session budget is unchanged. A local save refused at a large grid shows a
  persistent `s2-InlineAlert` in the Local save and Project library panels with
  the resident-memory breakdown, not only in the status line.
- **Views:** lit 3D terrain mesh, 3D wireframe mesh, and 2D map layers (shaded
  relief, height, normal, colour, flow, sediment, erosion, deposition,
  wetness) in the Map view. The colour panel previews baked albedo, roughness
  and normal maps in the same Map view.
- **Node graph and plugins:** the shared core node graph runs in the worker and
  accepts every core node kind. The Node graph panel picks a `.wasm` or `.wat`
  plugin file, validates it through the shared core sandbox (wasmi ABI v1) and
  runs it as one undo step; broken bytes and wrong ABI versions are refused
  with readable messages. Plugin bytes stay in browser session state only; a
  saved project keeps the node and label and refuses clearly until the file is
  picked again (`docs/measurements/v1.9.0-item4.md`).
- **Export:** PNG map (encoded by `terrane-core` from the current grid), PNG
  viewport snapshot, 16-bit grayscale PNG and uncompressed half-float OpenEXR
  of the height and erosion maps (also flow, deposition, wetness, sediment and
  shaded), OBJ and binary STL with a vertex-budget stride, and the `.terrane`
  project save (schema v2) and open through the core's own project
  reader/writer. The Export panel's S2 switch "Bake mask and splat layers"
  writes `mask_*` / `splat_*` channels into height EXR16/EXR32 exports; PNG16
  cannot carry extra channels and reports the dropped layer names. The combined
  export is priced against the 1,024 MiB resident plan before allocation and
  refused with the breakdown when it would cross the ceiling. glTF and GLB
  scene export uses the shared `terrane_core::gltf::export_scene_bytes` path
  with the mesh vertex budget (terrain mesh, material maps, splat layers when
  present). Height TIFF16 and GeoTIFF16 exports use the shared
  `terrane_core::interchange::raster_bytes_with_georef` writer; GeoTIFF carries
  `GeoKeyDirectoryTag` 34735 and reads back through the Generate panel
  (`docs/measurements/v1.7.1-item5.md`). Import OBJ or STL reads a mesh file
  through core `parse_obj` / `parse_stl` and `validate_objects` (64 MiB cap,
  one undo step, unique name from the file stem) and refuses other formats
  clearly. RAW32 map export writes little-endian float32 for the height,
  normal, shaded and colour maps and the scalar auxiliary maps (flow, erosion,
  deposition, wetness, sediment), refusing unavailable maps clearly. Multi-file
  glTF import reads external buffers and images from a picked folder
  (`Import glTF folder`) or ZIP (`Import glTF ZIP`) through the shared core
  loaders; missing files, path traversal and unsupported ZIP entries are
  refused and listed in `docs/INTERCHANGE.md` (`docs/measurements/v1.9.0-item3.md`).
- **Import heightmap:** the Generate panel imports a heightfield through the
  shared `terrane-core::interchange` readers: 16-bit or 8-bit grayscale PNG
  (samples 0–65535 map to 0–1), uncompressed single-channel OpenEXR (half or
  float), uncompressed single-channel TIFF (16-bit unsigned or 32-bit float),
  GeoTIFF (detected by GeoKeys tag 34735) and RAW (raw16 little-endian uint16
  or raw32 little-endian float32, with width and height fields in the panel).
  `tw_import_heightmap_ex` packs a small JSON header and the file bytes;
  compressed, tiled, multi-sample or colour TIFF/GeoTIFF and compressed EXR are
  refused with a clear message and the current terrain stays. The core reader
  checks the grid (64–4096 per side) and prices the import against the resident
  plan, including the last export buffer, before the terrain is replaced;
  undo/redo are cleared. Committed fixtures in `web/checks/fixtures/`
  (`height-64.exr32.exr`, `height-64.tiff16.tiff`, `height-64.geotiff32.tif`,
  `height-64.raw16.raw`, `height-64.raw32.raw`, `compressed-lzw.tiff`) are read
  back by `check-web.mjs`; measurements: `docs/measurements/v1.7.0-item3.md`.
- **Worker and busy label:** while a core call runs, the busy label shows real
  elapsed time and "running in Web Worker". For erosion it also shows real
  progress from the core: `hydraulic 2,048 / 20,000 droplets (10%)` while waves
  run, then `thermal erosion`; thermal iterations are one core call and are not
  itemised.
- **Local save:** every finished edit (generate, erosion, brush, undo, redo,
  open project) schedules a save of the worker's session (current terrain plus
  undo/redo snapshots, each encoded and stored separately) to the active named
  IndexedDB slot, and a reload restores it. Slots are picked by name, renamed,
  created from the current terrain and deleted; a session can be exported to a part-based `.tses` file (format version 3, same 512 MiB budget; reads version 2 and 1) and imported back part by part, and old single-blob version 1 `.tses` files still import; see "Local persistence" below.
- **Status:** a footer naming the solver version, grid size, renderer backend,
  local save state and limits (including "core calls run in a Web Worker"),
  plus an in-app Status dialog listing what works, what is missing against the
  desktop app and what is not tested.

## Memory plan and the 1,024 MiB grid budget

The layers and bytes are read from `crates/terrane-core/src/heightfield.rs`:

- `Heightfield.data`: heights, one `f32` per cell = 4 bytes/cell.
- `Heightfield.maps`: `erosion`, `deposition`, `flow`, `wetness`, `sediment`,
  each an `f32` vector of `cells` values when erosion has run = 5 × 4 =
  20 bytes/cell. Before erosion the map vectors are empty (0 bytes).
- A `Heightfield` is therefore **4 bytes/cell without maps** and **24 bytes/cell
  with all five maps**.
- Each undo/redo step in `terrane-web` is a full `Project` clone (one
  `Heightfield`, with whatever maps it held when the snapshot was taken). The
  undo limit is 8 steps at 256×256 and below, 4 steps above 256×256 up to
  2048×2048, and 1 step at 4096×4096. Undo moves a snapshot to redo and a new
  edit clears redo, so the stacks hold at most `undoLimit` snapshots in total,
  not 8. (The earlier 1.3.0-web.4 plan counted 9 snapshots at 2048² = 864 MiB;
  that was conservative and is corrected here.)
- The last export buffer: the bytes of the last downloaded export (PNG map,
  viewport PNG, 16-bit PNG/EXR, OBJ/STL, `.terrane` project or `.tses` session)
  stay resident on the page until the next export replaces them, so they count
  toward the same ceiling and toward any import that follows.
- Main-thread copies: the height `Float32Array` (4 bytes/cell), the RGBA map
  raster (4 bytes/cell), and a stride-limited WebGL mesh (160×160 vertices
  solid, 96×96 wireframe, about 2 MB together, independent of grid size).

The project encoder (`encode_project`) writes heights plus four maps
(erosion, deposition, flow, wetness = 16 bytes/cell); `sediment` is derived on
load. So one encoded snapshot is **4 bytes/cell** without maps and
**20 bytes/cell** with maps. Local slots and part-based `.tses` export (format version 3) encode and store
snapshots one at a time, so the largest temporary encode copy is one snapshot
(80 MiB at 2048×2048); the grid plan keeps a conservative **128 MiB working
allowance**. The old single-blob `.tses` format (version 1, still read; written
only by `tw_session_save`) is capped at **128 MiB** (`MAX_SESSION_BYTES`).
Part-based `.tses` files use the **512 MiB** per-slot budget
(`SESSION_BUDGET_BYTES`).

**Planned worst case** = current project with all five maps + `undoLimit`
map-bearing snapshots (raw arrays) + the 128 MiB working allowance + the last
export buffer still resident:

| Grid | Cells | One project with maps (24 B/cell) | Projects in the worst case | Raw snapshots | + 128 MiB encode copy = planned worst case | Measured wasm peak |
| --- | --- | --- | --- | --- | --- | --- |
| 1024×1024 | 1,048,576 | 24 MiB | 5 (undo limit 4) | 120 MiB | 248 MiB | not measured |
| 2048×2048 | 4,194,304 | 96 MiB | 5 (undo limit 4) | 480 MiB | 608 MiB | **610.8 MiB** (640,483,328 bytes) stored-slot run in 1.3.0-web.10 (also 610.8 MiB in 1.3.0-web.8 and 1.3.0-web.9); 675.1 MiB (707,854,336 bytes) in 1.3.0-web.6 and 1.3.0-web.7; 674.6 MiB in 1.3.0-web.5. `.tses` in 1.3.0-web.10: export 594.8 MiB; fresh-worker import (quoted import figure) **579.6 MiB** (607,715,328 bytes); honest same-session import after recycle 996.3 MiB (1,044,709,376 bytes); idle memory after a recycle 514.7 MiB (539,688,960 bytes). 1.3.0-web.9 had the same three `.tses` figures without recycle; 1.3.0-web.7 export 723.3 MiB and same-worker import 1,044.5 MiB |
| 4096×4096 | 16,777,216 | 384 MiB | 2 (undo limit 1) | 768 MiB | 896 MiB + last export buffer (≤ 128 MiB) | **65.9 MiB** fresh 4096² generate, **130.0 MiB** after a second 4096² generate, 130.0 MiB peak across a 4096² height PNG16 export (13.1 MiB buffer) — see `docs/MEASUREMENTS.md`; the full 768 MiB all-maps worst case was not exercised |
| 8192×8192 | 67,108,864 | 1,536 MiB | 2 (undo limit 1) | 3,072 MiB | 3,200 MiB | refused before allocation |

(MiB = 1,048,576 bytes.) These are raw array bytes; the wasm allocator and
temporary encode/decode copies add overhead.

**Measured 2048×2048 stored-slot peak (check run, 1.3.0-web.10):** a page
reload gave a fresh Web Worker, whose high-water mark of
`WebAssembly.Memory.buffer.byteLength` is sampled after every worker call.
After the reload restored the saved eroded 2048² session (2 undo snapshots),
six brush dabs pushed the two older height-only snapshots out of the
4-snapshot undo stack, leaving four map-bearing undo snapshots. The peak wasm
linear memory was **610.8 MiB (640,483,328 bytes)**, 2.8 MiB above the 608 MiB
plan, and below the 1,024 MiB budget. The save stored **419,431,640 bytes =
83,886,328 current + 4 × 83,886,328 undo** snapshots (400.0 MiB), with **0
dropped**; snapshot encode took 1,460 ms and IndexedDB writes 7,780.6 ms; a
reload restored all four undo snapshots in 2,001.7 ms. JS heap is sampled at
checkpoints with `performance.memory` only (136.7 MiB in that sample) and is
not a tracked peak; GPU buffers, the browser process and non-wasm memory are
not counted. The VM was under parallel load during this check run, so wall
times are higher than on an idle VM. (1.3.0-web.9 measured 610.8 MiB, encode
1,061 ms, IndexedDB 5,750 ms, restore 1,259 ms; 1.3.0-web.8 measured 610.8 MiB,
encode 1,326 ms, IndexedDB 4,872 ms, restore 1,303 ms; 1.3.0-web.6 and
1.3.0-web.7 measured 675.1 MiB with the same procedure; 1.3.0-web.5 measured
674.6 MiB, but its 128 MiB local-slot cap dropped all four snapshots when
saving.)

**Measured `.tses` export, recycle and import (check run, 1.3.0-web.10):**
the same 2048×2048 session with four map-bearing undo snapshots (current + 4
undo, 400.0 MiB of snapshots) exported as a part-based version 3 file of
**419,431,822 bytes** (header 170 bytes + 83,886,328 current +
4 × 83,886,328 undo parts; 0 dropped). Export took **8,569 ms** wall (the
page's worker encode timing was 1,089 ms; VM under parallel load) and the peak
wasm linear memory after the export was **594.8 MiB (623,640,576 bytes)**.

All four cases, same file, same procedure:

| Case | Import peak wasm | Idle wasm after the operation | Wall time |
| --- | --- | --- | --- |
| 1. Fresh page import (quoted import figure) | **579.6 MiB (607,715,328 bytes)** | 579.6 MiB (fresh worker) | import + restore + resave 5,920 ms |
| 2. Export then import | **996.3 MiB (1,044,709,376 bytes)** on the recycled worker | export recycle 594.8 → 514.7 MiB; import recycle 996.3 → 514.7 MiB | export 8,569 ms; export recycle 3,186.6 ms; import 5,473 ms; import recycle 3,501.2 ms |
| 3. Import then recycle then import (honest same-session figure) | **996.3 MiB (1,044,709,376 bytes)** | recycle 996.3 → 514.7 MiB | first import recycle 3,501.2 ms; second import 2,498 ms; following recycle 3,065.2 ms |
| 4. Stored-slot test (reload restore + six brush dabs + save) | **610.8 MiB (640,483,328 bytes)** | 610.8 MiB | encode 1,460 ms; IndexedDB 7,780.6 ms; restore 2,001.7 ms |

- **Import figure quoted by this project (fresh worker): 579.6 MiB
  (607,715,328 bytes).** New browser context, new worker, empty IndexedDB; it
  restored 2048×2048 with **4 undo / 0 redo** and height sum 2,063,462.79,
  stored **419,431,640 bytes** into the slot, in 5,920 ms wall (page staging
  timing 2,521 ms; VM under parallel load).
- **Honest same-session figure (recycled worker, import then recycle then
  import): 996.3 MiB (1,044,709,376 bytes).** The second import ran on the
  worker created by the preceding recycle (which held only the live
  514.7 MiB session) and still peaked at 996.3 MiB, the same as the export
  then import case and the old no-recycle stress case. Recycling does **not**
  lower the import peak: the live session (current + four map-bearing undo
  snapshots = 514.7 MiB) stays resident while the incoming 419 MiB session is
  staged, so the peak is about 480 MiB live + 480 MiB staged. Only a fresh
  worker with no live session sees 579.6 MiB.
- **What recycling does change is idle memory:** after the export, the
  recycle (parts reused, no second encode) took **3,186.6 ms** (stage+commit
  3,183 ms) and dropped the worker's memory from **594.8 MiB to 514.7 MiB
  (623,640,576 → 539,688,960 bytes)**, keeping the terrain sum (2,063,462.79),
  **4 undo / 0 redo**, and the 419,431,640-byte slot record. After an import,
  the recycle (old worker encodes the parts again, then the new worker stages
  them) took **3,501.2 ms** (encode 970.2 ms, stage 2,530.2 ms) and dropped it
  from **996.3 MiB to 514.7 MiB (1,044,709,376 → 539,688,960 bytes)**, again
  with 4 undo / 0 redo and the same terrain sum. An earlier run in this
  release on an idle VM measured export recycle 1,776.5 ms and import recycle
  1,887.9 ms for the same drops.
- **Is recycling worth its cost?** Plainly: **it does not lower the import
  peak** (still 996.3 MiB), and it costs about **1.8–3.5 s** per 2048² large
  operation. It returns **481.6 MiB** of idle memory after an import
  (996.3 → 514.7 MiB), which is worth it when more work follows in the same
  tab because it keeps the worker at the live session footprint instead of the
  import high-water mark. After an export it returns only **80.1 MiB**
  (594.8 → 514.7 MiB) for about 1.8–3.2 s, which is marginal; if the tab is
  closed right after the operation, the recycle is not worth its cost at all.
  It is kept after both operations because one deterministic rule ("recycle
  the worker when a session export or import finishes and the engine is
  idle") covers both, and it never changes the terrain, undo/redo, slot
  records or the quoted import figure.

**Why the import peak is lower than 996.3 MiB only on a fresh worker:** every
staged part is released as it is staged. In the worker,
`tw_session_stage_begin` drops any input/output buffers left from the export
or a local save; `tw_session_stage_target` and `tw_session_stage_part` take
the input buffer (`std::mem::take`) so each part's encoded copy is freed as
soon as it is parsed; a staged snapshot also releases its derived sediment
map while it waits, and `tw_session_commit` swaps the old terrain and stacks
out before rebuilding that map from erosion/deposition/flow. `tw_session_part`
drops the previous encoded part before encoding the next one, and
`tw_session_load` takes its input instead of cloning it. In the page, every
snapshot part is handed to the worker by transfer (`sessionStagePart`) instead
of being cloned, and the page drops its reference as soon as the part is
staged.

The 256² session exported as **524,846 bytes** (header 134 bytes + 262,350
current + 262,350 undo) and imported back with 1 undo (524,700 bytes stored);
an old version 1 copy of the same 256² session (524,846 bytes) imported
through `tw_session_load` in 10 ms. A part-based header priced at 566,231,040
bytes was refused for export before any snapshot was encoded ("session export
refused: … above the 512 MiB .tses export budget"); an import file whose
header listed 566,231,227 bytes was refused before any part was read ("…
above the 512 MiB .tses export budget; nothing was loaded").

**Why the import peak is lower:** every staged part is released as it is
staged. In the worker, `tw_session_stage_begin` drops any input/output
buffers left from the export or a local save; `tw_session_stage_target` and
`tw_session_stage_part` take the input buffer (`std::mem::take`) so each
part's encoded copy is freed as soon as it is parsed; a staged snapshot also
releases its derived sediment map while it waits, and `tw_session_commit`
swaps the old terrain and stacks out before rebuilding that map from
erosion/deposition/flow. `tw_session_part` drops the previous encoded part
before encoding the next one, and `tw_session_load` takes its input instead
of cloning it. In the page, every snapshot part is handed to the worker by
transfer (`sessionStagePart`) instead of being cloned, and the page drops
its reference as soon as the part is staged.

**Resident ceiling and clean refusal:** a grid request is priced with the same
formula before any core call (24 bytes/cell × cells × (1 + undoLimit) + 128
MiB + last export buffer). If the resident worst case is above **1,024 MiB**,
the page refuses with a visible message, allocates nothing and keeps the
current terrain. 2048×2048 plans 608 MiB and fits; 4096×4096 plans 896 MiB
and fits while the last export buffer is at most 128 MiB (a 4096² 16-bit
PNG/EXR is 32–64 MiB, and a 4096² `.tses` export is refused by the 512 MiB
session budget); 8192×8192 plans 3,200 MiB and is refused. The core's own
`MAX_GRID` is 4096. In the check, `?grid=8192` shows the refusal in the normal
browser and under a capped JS heap (`--js-flags=--max-old-space-size=96`), and
the page stays alive and then generates a 128² grid. 8192² is not allocated to
see it die; the refusal is a pre-flight plan check.

**Import guard:** before a `.tses` session import (part-based version 3 or 2, grid
from the header; old version 1, grid from its header when readable) or a
`.terrane` project open (grid from the project header), the page prices the
resident worst case for that grid — current terrain and the snapshots the
import holds, plus the 128 MiB session copy — plus the last export buffer
still resident. If that is above 1,024 MiB, the import is refused with a clear
message before anything is staged or decoded, and the current terrain is
unchanged. Example: importing a 4096² session (768 MiB raw plan + 128 MiB
session copy = 896 MiB) while a 384 MiB `.tses` export buffer is still resident
needs 1,280 MiB and is refused; after a small 16-bit PNG export (about 32 MiB)
the same import needs 928 MiB and fits. The guard uses the same arithmetic as
the grid plan (`residentImportGuard` in `app.js`). Local slots use a 512 MiB
budget and store snapshots separately; a session over budget is refused before
encoding and keeps the last saved session (see below).

Decision: the browser ceiling is **4096×4096 with 1 undo step**, priced by the
plan with the last export buffer counted toward the 1,024 MiB resident
ceiling; 8192×8192 stays closed.

## Local persistence (IndexedDB): named save slots and `.tses` files

- Every finished change (generate, erosion, brush stroke, undo, redo, opened
  project, imported session) schedules a save of the worker's session to the
  active slot. The core prices the session first (`tw_session_plan`: current
  terrain, each undo snapshot and each redo snapshot; 20 bytes/cell with maps,
  4 bytes/cell without, plus a 4 KiB header allowance per snapshot). If the
  planned total is over the **512 MiB per-slot budget**, the save is refused
  before any snapshot is encoded, with a message, and the last saved session
  in the slot stays intact. At 2048×2048, current + four map-bearing undo
  snapshots plans 400 MiB and fits; four undo plus four redo (about 720 MiB)
  would be refused.
- Snapshots are encoded and stored **one at a time** (`tw_session_part`): the
  current terrain, then undo snapshots, then redo snapshots, each in its own
  IndexedDB record under a new generation key (`parts` store, keys
  `<slot>:g<gen>:current`, `<slot>:g<gen>:undo:<i>`, `<slot>:g<gen>:redo:<i>`).
  After all records are written, one transaction switches the slot's metadata
  record (`sessions` store, key `slot-<N>`) to that generation and deletes
  older generations. There is no combined blob or full encode copy: a
  2048×2048 session with four map-bearing undo snapshots stores 419,431,640
  bytes as five records and all four undo snapshots are restored.
- Saves are consistent: if an edit lands while snapshots are being written,
  the staged generation is removed, the previous saved session is untouched,
  and the save retries after the edits settle. A part-by-part restore stages
  each snapshot in the worker (`tw_session_stage_begin`/`target`/`part`,
  each blob validated by the core project reader) and only
  `tw_session_commit` replaces the terrain and undo/redo stacks; an error
  leaves the current terrain untouched.
- Slots have **names**. Slots 1–3 always exist by default ("Slot 1"–"Slot 3");
  extra named slots are created from the current terrain and get the next id.
  Names must be non-empty, 1–64 characters and unique (case-insensitive); a
  duplicate or empty name is refused with a message and the slot keeps its
  name. The Project panel lists slots by name with bytes, grid, undo/redo
  counts and saved time, picks a slot by name, renames it, saves the current
  terrain as a new named slot, and deletes it (a default slot is cleared and
  gets its default name back; an extra slot is removed and the page switches
  to another existing slot). The active slot is kept in the `meta` store.
  Switching to a non-empty slot flushes any pending save to the old slot and
  loads the other slot's terrain and undo history; switching to an empty slot
  keeps the current terrain and saves it there.
- Legacy records stay readable: a version 1 `current` record is moved to slot
  1 ("Slot 1") on open (also when it appears in a version 3 database), and old
  version 2 `slot-N` TSES records are read as legacy slots with default names
  and restored through `tw_session_load`; the next save rewrites the slot in
  the part format. The IndexedDB database is `terrane-web`, version 3, stores
  `sessions` (slot metadata or legacy records), `parts` (snapshot blobs) and
  `meta` (active slot, slot names).
- On page load the active slot's session is validated and restored before the
  default terrain is generated; if it is missing or invalid the page says so
  and generates the opening alpine terrain. Quota, open or validation errors
  surface in the status line, the banner and the Project panel (no silent
  failure). While a save is pending the status line shows "local save (slot
  'name'): pending/saving"; the banner shows "Local save failed: …" on errors.
- **Export session** downloads the active session as a part-based `TSES`
  file, `terrane-session-slot<N>-<W>x<H>.tses`, **format version 3**: a
  12-byte prefix (`TSES`, u32 version 3, u32 header length), a JSON header
  (grid, current/undo/redo part byte lengths, total bytes, `droppedUndo`/
  `droppedRedo` = 0, undo limit), then the parts in order: current, undo[0..],
  redo[0..]. The worker prices the session with `tw_session_plan` first; the
  whole file must fit the same **512 MiB** budget as the local slots and is
  refused before any snapshot is encoded when it is over. Snapshots are
  encoded one at a time (`tw_session_part`) and the header is built by
  `tw_session_container_header`; no combined copy is made in the worker. The
  2048×2048 session with four map-bearing undo snapshots (about 400 MiB)
  exports and imports.
- **Import session** reads a `.tses` file. A **version 3** file (and an older **version 2** file) is checked in
  the page first (magic, version, header, part lengths, total bytes, trailing
  bytes, budget, no dropped snapshots) before any snapshot part is read, then
  each part is sliced from the file and staged through
  `tw_session_stage_begin`/`target`/`part`, and `tw_session_commit` swaps the
  terrain and stacks; an error leaves the current terrain and slots untouched.
  An old **version 1** single-blob file (128 MiB cap) still goes through
  `tw_session_load` exactly as before. Invalid, truncated or over-budget files
  show an error, release any staged snapshot, and leave the current terrain
  untouched.
- Stored snapshot sizes: a 1024² height-only snapshot is 4 MiB and with maps
  20 MiB; a 2048² height-only snapshot is 16 MiB and with maps 80 MiB. A
  2048² terrain after erosion with two height-only undo snapshots stores
  117,441,176 bytes; with four map-bearing undo snapshots it stores
  419,431,640 bytes (400.0 MiB) and drops nothing.
- Measured in the check (1.3.0-web.7): 'Alpine ridge' (slot 1) held a 256²
  terrain A with 1 undo step (524,700 bytes) and 'Island' (slot 2) held a 128²
  island B (65,743 bytes); a reload restored the active slot by name
  ('Island', 128×128); picking 'Alpine ridge' by name restored 256×256 and its
  undo step in 73.6 ms; a duplicate name was refused; export produced
  `terrane-session-slot1-256x256.tses` (written by the current build: `TSES` version 3 header
  134 bytes: 262,350 current + 262,350 undo parts); importing it into 'Island'
  restored 256×256 with 1 undo (524,700 bytes stored); an old single-blob
  version 1 copy (524,846 bytes) imported through `tw_session_load` in 63 ms;
  a garbage file and a truncated file were refused with "not a Terrane
  session blob" and "header is truncated", and an over-budget version 3
  header was refused before any part was read ("… above the 512 MiB .tses
  export budget; nothing was loaded"); the terrain stayed intact each time;
  saving the current terrain as new slot 4 'Alpine copy' (524,700 bytes)
  survived a reload, deleting it switched to 'Alpine ridge', and a reload
  restored 'Alpine ridge'; a legacy `current` v1 TSES record (524,846 bytes)
  migrated to slot 1 'Slot 1' and restored 256×256 with 1 undo and the same
  height sum.

## What is missing against the desktop app

Plainly: this browser build does not do the desktop's wgpu offscreen renderer
and tile farm, node graph editor, material layers, colour stacks, textures,
plugins, GPU erosion, 32-bit TIFF/GeoTIFF and RAW raster export, glTF import,
native file dialogs, prompt plans, CLI or MCP server, grids above 4096×4096
(8192×8192 is refused by the memory plan), wasm threads in the stable channel (available in the optional COOP/COEP preview), or local saves synced
between browsers or devices (named slots with folders and tags, and `.tses`
export/import files with library metadata exist in this browser only).

- The wgpu offscreen renderer (colour render with materials and objects) and
  the tile render farm.
- Material channel previews are 2D Map view rasters, not 3D PBR shading in the
  terrain viewport. Plugin bytes stay in browser session state and are not
  written into `.terrane` or `.tses`; pick the plugin again after reload.
  Masks, splat maps, mesh objects, pads, colour layers and textures are saved
  in `.terrane` (envelope 7), `.tses` (version 3) and local slots;
  carved-river, road and pad protect paths persist in `.terrane`.
- GPU erosion. Stratification hardness, extended processes, the shared core
  node graph and sandboxed plugin nodes run in the browser
  (`docs/measurements/v1.9.0-item4.md`, `docs/measurements/v1.7.1-item2.md`,
  `docs/measurements/v1.7.0-item2.md`).
- Native OS save/save-as dialogs; the prompt-to-heightmap plans; the CLI and
  MCP server. The browser writes 16-bit grayscale PNG, uncompressed half-float
  OpenEXR, TIFF16, GeoTIFF16, RAW32 height/normal/colour/auxiliary maps, glTF,
  GLB and the texture set ZIP; it imports grayscale PNG (8/16-bit), uncompressed
  single-channel EXR, uncompressed single-channel TIFF/GeoTIFF, RAW
  (raw16/raw32 with width and height), OBJ/STL meshes, single-file glTF/GLB
  and multi-file glTF from a picked folder or ZIP (external buffers and
  images).
- Grids larger than 4096×4096 (the desktop app handles 8192×8192). The memory
  plan above prices 8192×8192 at 3,200 MiB resident (above the 1,024 MiB
  ceiling) and refuses it before allocation; 4096×4096 fits with 1 undo step
  at 896 MiB planned. The measured 2048×2048 peak with four map-bearing undo
  snapshots was 610.8 MiB wasm linear memory (675.1 MiB in 1.3.0-web.6 and
  1.3.0-web.7). The quoted `.tses` import peak is the
  fresh-worker figure, 579.6 MiB (607,715,328 bytes) in 1.3.0-web.9; the
  same-worker export-then-import stress case is 996.3 MiB (1,044,709,376
  bytes), 27.7 MiB under the 1,024 MiB budget (996.3 MiB in 1.3.0-web.8,
  1,044.5 MiB in 1.3.0-web.7).
- Multi-threaded wasm erosion is in an optional COOP/COEP preview only:
  `npm run build:threaded` writes `web/dist-threaded` and `npm run
  serve:threaded` serves it with COOP/COEP on port 4175. The preview carries
  the stable single-thread module for fallback; the worker selects the
  4-thread module only when `crossOriginIsolated` and `SharedArrayBuffer` are
  present, and falls back with no console errors otherwise. GitHub Pages
  cannot send COOP/COEP, so the stable channel stays single-threaded. The
  preview build needs nightly Rust with `rust-src` and wasm-bindgen-cli
  0.2.130; measurements are in `docs/measurements/v1.9.0-item5.md`.
- Undo history and terrains persist in this browser's IndexedDB in named
  slots (slots 1–3 plus extra named slots; 512 MiB budget each, priced before
  encoding so an over-budget session is refused and the last save kept) and
  slots can be moved as part-based `.tses` files (format version 2, 512 MiB budget; old single-blob version 1 files still import). Folders and tags, name and tag search, rename, move between folders and
  delete inside a folder are in the Project library panel; there is no sync
  between browsers or devices. Undo keeps at most 8 steps (4 above 256×256).

## Build, serve and check

Requirements: Rust 1.88+ with the `wasm32-unknown-unknown` target, Node 20+.
`rust-toolchain.toml` pins 1.88.0, so select a toolchain that has the wasm32
target (the CI workflow installs 1.88.0 with `targets: wasm32-unknown-unknown`).

```sh
rustup target add wasm32-unknown-unknown
cargo build --release -p terrane-web --target wasm32-unknown-unknown
cd web
npm ci
cd ..
node web/scripts/build-web.mjs     # writes web/dist (wasm, src, vendor, build.json)
node web/scripts/serve-web.mjs     # http://127.0.0.1:4174/
```

If `CARGO_TARGET_DIR` is set, `build-web.mjs` looks for
`$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/terrane_web.wasm`; set
`TERRANE_WASM` to point at another file.

The browser check needs Playwright's Chromium once:

```sh
cd web && npx playwright install chromium && cd ..
node web/scripts/check-web.mjs
```

Optional threaded preview (stable `web/dist` is not changed by this):

```sh
rustup toolchain install nightly --profile minimal --component rust-src --target wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130
cd web
npm run build:threaded   # writes web/dist-threaded with stable + threaded wasm
npm run serve:threaded   # http://127.0.0.1:4175/ with COOP/COEP headers
node scripts/check-threads.mjs --runs 3 --droplets 100000
```

`check-threads.mjs` checks the plain-server fallback, the COOP/COEP threaded
run and a forced `?threads=single` baseline, asserts identical erosion output
and writes `web/checks/threads.json`. Measured figures are in
`docs/measurements/v1.9.0-item5.md`.

`check-web.mjs` serves `web/dist` and drives headless Chromium with real
pointer, keyboard and download events at 1440×900 and 390×844 in dark and
light, plus the WebGL 1 fallback. It asserts the generator, erosion, brush
edits, undo/redo, maps, mesh views, PNG/OBJ/STL/project exports, layout, and a
zero console-error count. It also checks that the core runs in a Web Worker,
that a 512×512 erosion run keeps the page animating and accepts input, that
1024×1024 and 2048×2048 generation, the 3D view and the map raster work, that
core progress counts are monotonic from 0 to 20,000 droplets in 40 waves, that
a real page reload restores the terrain and undo stack from separate IndexedDB
snapshot records (256² and 2048², with all four map-bearing undo snapshots at
2048² stored and 0 dropped), that the 2048² memory test peaks at 610.8 MiB
wasm linear memory inside the 1,024 MiB budget, that the quoted `.tses` import
figure is the fresh-worker peak (579.6 MiB, below the 996.3 MiB same-worker
export-then-import case), that the worker recycles after a large export and
after a large import (new worker, terrain, undo/redo and slot record kept,
linear memory back to 514.7 MiB), that import on the recycled worker gives the
honest same-session 996.3 MiB figure, that 4096² is refused cleanly
in the normal browser and under a capped JS heap (`?grid=4096`), and that
named save slots (two named terrains, pick by name, rename, duplicate-name
refusal, new slot from the current terrain, delete, legacy migration), `.tses`
export/import (part-based version 2 at 256² and 2048² with four undo snapshots, old version 1 single-blob import, invalid/over-budget refusal) all work, and that the fresh-worker import is the quoted `.tses` import figure: **72/72 checks pass** (about
5 minutes on the check machine). Screenshots and `report.json` are in
[checks/](checks/report.json).

Numbers from the check run on this machine (headless Chromium, SwiftShader
software GL):

- Core `terrane-core` 1.3.0 in WebAssembly, local release 1,270,518 bytes,
  SHA-256 `b71986451903d460b915856162d922e137df72fedafb3f5abbef36fcd38be645`;
  live Pages build 1,399,483 bytes (SHA-256 `5f4c081af3db3be59dfd0c2bf67156d594141722a462c640bc9f92237a28f415`, CI toolchain);
  opening grid 256×256 (65,536 cells), WebGL 2
  (WebGL 1 fallback passes too).
- Hydraulic erosion: 4,000 droplets; thermal erosion: 4 iterations; 108.3 ms.
- 1.3.0-web.6 final check run (this machine, headless Chromium SwiftShader):
  2048×2048 generation 4,535 ms; one brush dab 2,717 ms; 2,000 droplets + 2
  thermal iterations 1,368 ms; session save 117,441,176 bytes (83,886,328
  current + 2 × 16,777,424 undo), encode 720 ms, IndexedDB writes 2,768 ms;
  reload restore 2 undo 825 ms. 2048² with four map-bearing undo snapshots:
  peak wasm 675.1 MiB, stored 419,431,640 bytes = 83,886,328 current +
  4 × 83,886,328 undo, 0 dropped, encode 1,332 ms, IndexedDB writes 6,279 ms,
  reload restore 4 undo 2,177 ms. 256² persistence: 2,884,282 bytes, encode
  21.0 ms, IndexedDB writes 30.2 ms, restore 126.7 ms. 512² worker run: 725.2
  ms wall, 41 progress updates, 49 frames, 71.4 ms longest gap, one blocking
  call 636.6 ms (erosion code unchanged; the freeze is gone, wall time
  unchanged).
- 1.3.0-web.5 final check run (this machine, headless Chromium SwiftShader):
  2048×2048 generation 6,631 ms; one brush dab 3,975 ms; 2,000 droplets + 2
  thermal iterations 2,667 ms; session save 117,441,340 bytes in 609 ms encode
  + 891 ms IndexedDB put, reload restore 1,124 ms; cap-drop save 83,886,474
  bytes (3 undo dropped) in 575 ms + 1,065 ms, restore 955 ms; 1024×1024
  generation 1,207 ms. 256² persistence: 2,884,438 bytes, encode 7.8 ms, put
  15.6 ms, restore 194.6 ms.
- 2048² memory test (1.3.0-web.6): peak wasm linear memory 675.1 MiB
  (707,854,336 bytes) with current terrain + 4 map-bearing undo snapshots; raw
  plan 480 MiB + 128 MiB conservative working allowance = 608 MiB planned; JS
  heap checkpoint sample 136.6 MiB (not a tracked peak). Stored 419,431,640
  bytes (400.0 MiB) as five separate snapshot records, 0 dropped; reload
  restored all four undo snapshots in 2,177 ms. (1.3.0-web.5 measured
  674.6 MiB but dropped the snapshots under its 128 MiB cap.)
- 2048² `.tses` part-based export/import (1.3.0-web.10, VM under parallel
  load, quoted import number is the fresh-worker peak): exported
  419,431,822 bytes = header 170 bytes + 83,886,328 current + 4 × 83,886,328
  undo parts (0 dropped); export 8,569 ms wall (page worker encode 1,089 ms),
  peak wasm after export 594.8 MiB (623,640,576 bytes). Export recycle:
  3,186.6 ms (parts reused), 594.8 → 514.7 MiB idle, 4 undo / 0 redo kept.
  Fresh-worker import (quoted import figure): restored 4 undo / 0 redo (height
  sum 2,063,462.79), stored 419,431,640 bytes in 5,920 ms wall, peak wasm
  **579.6 MiB (607,715,328 bytes)**. Export then import on the recycled worker:
  5,473 ms, peak **996.3 MiB (1,044,709,376 bytes)**; import recycle
  3,501.2 ms to 514.7 MiB. Import then recycle then import: import 2,498 ms,
  peak **996.3 MiB (1,044,709,376 bytes)** (honest same-session figure),
  recycle 3,065.2 ms to 514.7 MiB. Check 72/72, adding the recycle and
  recycled-import checks.
- 2048² stored-slot memory test (1.3.0-web.10, same procedure): peak wasm
  linear memory **610.8 MiB (640,483,328 bytes)**; stored 419,431,640 bytes
  (0 dropped); snapshot encode 1,460 ms, IndexedDB writes 7,780.6 ms, reload
  restored all four undo snapshots in 2,001.7 ms; JS heap checkpoint sample
  136.7 MiB (not a tracked peak).
- 512² worker run, same settings (1.3.0-web.10, VM under parallel load):
  1,952.6 ms wall, 41 progress updates, 115 animation frames, 157 ms longest
  main-thread gap; one blocking worker call 1,119.2 ms (an earlier run on this
  release on an idle VM measured 625 ms wall, 43 frames and a 66 ms gap). The
  erosion code is unchanged since 1.3.0-web.4, so the spread is run-to-run
  variation. Worker result: the freeze is gone, wall time unchanged.
- 2048² `.tses` part-based export/import (1.3.0-web.9, quoted import number is
  the fresh-worker peak): exported 419,431,822 bytes = header 170 bytes +
  83,886,328 current + 4 × 83,886,328 undo parts (0 dropped); export 5,851 ms
  wall (page worker encode 1,526 ms), peak wasm after export 594.8 MiB
  (623,640,576 bytes). Fresh-worker import (new context, empty IndexedDB):
  restored 2048×2048 with 4 undo / 0 redo (height sum 2,063,462.79) in
  13,024 ms wall (page staging 8,483 ms), stored 419,431,640 bytes, peak wasm
  **579.6 MiB (607,715,328 bytes)**. Same-worker export-then-import stress
  case: restored 4 undo / 0 redo in 4,574 ms wall (page staging 1,863 ms),
  stored 419,431,640 bytes back, peak wasm **996.3 MiB (1,044,709,376
  bytes)**. 256² `.tses` export 524,846 bytes; old v1 256² file imported in
  10 ms; over-budget export header (566,231,040 bytes) and import header
  (566,231,227 bytes) refused before start; bad and truncated files refused.
  Check 69/69, adding the check that the fresh-worker import is the quoted
  figure.
- 2048² memory test (1.3.0-web.9, same procedure): peak wasm linear memory
  **610.8 MiB (640,483,328 bytes)** with current terrain + 4 map-bearing undo
  snapshots; stored 419,431,640 bytes (0 dropped); snapshot encode 1,061.1 ms,
  IndexedDB writes 5,750.4 ms, reload restored all four undo snapshots in
  1,259 ms; JS heap checkpoint sample 233.4 MiB (not a tracked peak).
- 512² worker run, same settings (1.3.0-web.9): 802.2 ms wall, 41 progress
  updates, 54 animation frames, 68.8 ms longest main-thread gap; one blocking
  worker call 824.4 ms. Erosion code is unchanged since 1.3.0-web.4, so the
  spread across runs is run-to-run variation. Worker result: the freeze is
  gone, wall time unchanged.
- 2048² `.tses` part-based export/import (1.3.0-web.8): exported
  419,431,822 bytes = header 170 bytes + 83,886,328 current + 4 × 83,886,328
  undo parts (0 dropped); export 3,873 ms wall (page worker encode 1,296 ms),
  peak wasm after export 594.8 MiB (623,640,576 bytes). Same-worker import
  restored 2048×2048 with 4 undo / 0 redo in 3,957 ms wall (page staging
  1,640 ms) and stored 419,431,640 bytes back; peak wasm after import
  **996.3 MiB (1,044,709,376 bytes)**, inside the 1,024 MiB grid budget (was
  1,044.5 MiB / 1,095,237,632 bytes in 1.3.0-web.7). Fresh-worker import
  (new browser context, empty IndexedDB) restored the same session in
  5,173 ms wall (page staging 1,818 ms), stored 419,431,640 bytes and peaked
  at **579.6 MiB (607,715,328 bytes)**. 256² `.tses` export 524,846 bytes
  (header 134 bytes + 262,350 current + 262,350 undo); old version 1
  single-blob copy imported in 60 ms; over-budget export header
  (566,231,040 bytes) refused before encoding; over-budget import header
  (566,231,227 bytes) refused before any part was read; bad and truncated
  files refused with the terrain intact.
- 2048² memory test (1.3.0-web.8, same procedure): peak wasm linear memory
  **610.8 MiB (640,483,328 bytes)** with current terrain + 4 map-bearing undo
  snapshots; stored 419,431,640 bytes (0 dropped); snapshot encode 1,326.1 ms,
  IndexedDB writes 4,872.4 ms, reload restored all four undo snapshots in
  1,303.3 ms; JS heap checkpoint sample 350.1 MiB (not a tracked peak).
- 512² worker run, same settings (1.3.0-web.8): 557.6 ms wall, 41 progress
  updates, 38 animation frames, 49.9 ms longest main-thread gap; one blocking
  worker call 529.5 ms. Erosion code is unchanged since 1.3.0-web.4, so the
  spread across runs is run-to-run variation. Worker result: the freeze is
  gone, wall time unchanged.
- 2048² memory test (1.3.0-web.7, same procedure): peak wasm linear memory
  675.1 MiB (707,854,336 bytes) with current terrain + 4 map-bearing undo
  snapshots; stored 419,431,640 bytes (400.0 MiB), 0 dropped; snapshot encode
  1,303.7 ms, IndexedDB writes 4,789.8 ms, reload restored all four undo
  snapshots in 2,421.3 ms; JS heap checkpoint sample 268.1 MiB (not a tracked
  peak).
- 2048² `.tses` part-based export/import (1.3.0-web.7): exported
  419,431,822 bytes = header 170 bytes + 83,886,328 current + 4 × 83,886,328
  undo parts (0 dropped); export 3,878 ms wall (page worker encode 1,650 ms),
  peak wasm after export 723.3 MiB (758,382,592 bytes). Import restored
  2048×2048 with 4 undo / 0 redo in 4,657 ms wall (page staging 2,147 ms) and
  stored 419,431,640 bytes back; peak wasm after import 1,044.5 MiB
  (1,095,237,632 bytes) in the same worker that had already run the export
  and held the 2048² session — above the 1,024 MiB grid budget, stated
  plainly. 256² `.tses` export 524,846 bytes (header 134 bytes + 262,350
  current + 262,350 undo); old version 1 single-blob copy imported in 63 ms;
  over-budget export header (566,231,040 bytes) refused before encoding;
  over-budget import header (566,231,227 bytes) refused before any part was
  read; bad and truncated files refused with the terrain intact.
- 512² worker run, same settings (1.3.0-web.7): 678.6 ms wall, 41 progress
  updates, 46 animation frames, 70.3 ms longest main-thread gap; one blocking
  worker call 598.2 ms. Erosion code is unchanged since 1.3.0-web.4, so the
  spread across runs is run-to-run variation. Worker result: the freeze is
  gone, wall time unchanged.
- 512² worker run, same settings (1.3.0-web.6): 808 ms wall, 41 progress
  updates, 57 animation frames, 332 ms longest main-thread gap; one blocking
  worker call 758 ms. Worker result: the freeze is gone, wall time unchanged.
- 1.3.0-web.4 (same 512×512 alpine grid, seed 7, 20,000 droplets, 64 max
  steps, wave 512, brush radius 3, thermal 12): 683 ms worker wall with 41
  core progress updates, 43 animation frames and a 113 ms longest
  main-thread gap; the same run as one blocking worker call took 782.4 ms.
  Erosion code did not change from 1.3.0-web.3 (768.9 ms in that run), so the
  difference is run-to-run variation. The droplet loop fix in 1.3.0-web.3
  (20,000 droplets now actually run instead of 262,144) explains most of the
  drop from 1.3.0-web.2's 5,537–6,074 ms; the one blocking worker call measured 782.4 ms in the
  same run; no thread speedup is claimed. Worker result: the freeze is gone, wall time unchanged; no thread
  speedup is claimed.
- Web Worker, same 512×512 alpine grid and seed 7, 20,000 droplets, 64 max
  steps, wave 512, brush radius 3, thermal 12 iterations, seed 7 (before = main
  thread, 1.3.0-web.1; after = worker, 1.3.0-web.2):

  | | Main thread | Web Worker |
  | --- | --- | --- |
  | Generate wall | 245.6 ms | 359.6 ms (first worker call includes startup) |
  | Generate frames / longest gap | 4 / 294.8 ms | 28 / 39.5 ms |
  | Erosion wall | 6,847.8 ms | 5,536.9 ms |
  | Erosion frames / longest gap | 7 / 6,908.3 ms | 338 / 45.2 ms |
  | Erosion result | max 1.2059505, mean 0.47320527 | identical |

  The wall-time difference is run-to-run variance; the worker does not add
  cores, so no speedup is claimed. In the final check run the same erosion took
  6,074 ms with 367 frames and a 64 ms longest gap. Worker result: the freeze
  is gone, wall time unchanged.
- Local persistence at 256² (alpine seed 7, erosion plus a brush stroke, 2
  undo snapshots): 2,884,438 bytes stored; session encode 7.8 ms, IndexedDB
  put 15.6 ms; after a page reload the terrain, 2 undo steps and the map data
  were back in 194.6 ms, and undo after reload restored the erosion state
  (height sum 32,245.90 → 31,015.34).
- 1024×1024 generation (1,048,576 cells): 1,211 ms; map raster 4,194,304
  bytes.
- 2048×2048 in 1.3.0-web.4 (4,194,304 cells, alpine seed 7): generation 5,059 ms; map raster
  16,777,216 bytes; one brush dab 4,101 ms; hydraulic erosion of 2,000 droplets
  plus 2 thermal iterations 2,716 ms. Session save after that: 117,441,340
  bytes (112 MiB) with both height-only undo snapshots kept, encode 544 ms,
  IndexedDB put 1,395 ms; reload restored it in 977 ms. One more brush dab made
  the undo snapshot carry maps (80 MiB), so the save kept 83,886,474 bytes
  (80 MiB), dropped the 3 older undo snapshots, encode 447 ms, IndexedDB put
  862 ms; reload restored the terrain in 552 ms. The 1.3.0-web.5 run is above;
  the page's own readout shows timings for the viewer's machine.
- PNG map: 165,488 bytes, 256×256. OBJ: 9,030,913 bytes. STL: 6,502,584 bytes
  (130,050 triangles). Project save: 1,310,966 bytes.

The live check also found and fixed a real WebGL bug: after opening a
`.terrane` project while the Map view was showing, the map canvas stayed
black because an enabled vertex attribute still pointed at a deleted mesh
buffer, so WebGL rejected the map draw call. `draw()` now disables attribute
arrays it does not use before each draw.

Browser evidence: Chromium is checked by `web/scripts/check-web.mjs`
(133/133 checks passed on PR #20 head `4ef5dc0` in CI, headless Chromium with
SwiftShader software GL; report `web/checks/report.json` in the `web-checks`
CI artifact).
Firefox is checked separately by `web/scripts/check-firefox.mjs`; its report is
`web/checks/firefox.json`, recorded apart from Chromium. In CI on this turn
(ubuntu-24.04 runner, Playwright Firefox 162.0.1 headed under Xvfb, llvmpipe
software GL) it passed 15/15 checks. In the local build VM Firefox launched but
could not create a WebGL context, so the Firefox result is CI evidence only.
WebKit is checked separately by `web/scripts/check-webkit.mjs`; its report is
`web/checks/webkit.json`, recorded apart from Chromium and Firefox. This is
the Linux Playwright WebKit build, **not Safari on macOS or iOS**. When WebKit
cannot launch or cannot create a WebGL context on the runner, the report marks
`untested: true` with the exact reason and CI records it as a named untested
case instead of a pass; when it starts with WebGL, its checks must pass.
Not tested: a hardware GPU, Safari on macOS, iOS or a physical phone.

## Viewport resize and redraw (post-1.6.0 fix)

Repro on the v1.6.0 live build (commit `1eda5b5`):

1. Load `https://opencodepers.github.io/terrane/` in a narrow window about
   1000 px wide. The terrain draws correctly.
2. Resize the window to 1440×900. The 3D viewport goes black; the status line
   still shows the terrain data (for example "Generated 256x256 (65,536 cells)
   ... mesh 65,536 cells, mean 0.473").
3. Clicking Generate or moving the camera brings the terrain back. Any render
   trigger after the resize fixes it; the resize event itself did not.

Cause: `resizeCanvas()` set `canvas.width` and `canvas.height` to the new
wrapper size at the clamped device pixel ratio (1–2) and set the WebGL
viewport. Assigning the canvas size clears the WebGL drawing buffer, and the
`ResizeObserver` and `window` resize listeners only called `resizeCanvas()`, so
no frame was drawn and the cleared buffer stayed black until the next edit,
camera move or view change. All terrain generation and editing runs in the Web
Worker; rendering stays on the main thread, so there is no second drawing path
in the worker.

Fix: `fitCanvas()` owns the size and viewport update and returns whether the
size changed. `resizeCanvas()` (the resize listener) calls `fitCanvas()` and
`draw()` together when it changed, which redraws one frame in the same task;
`draw()` calls `fitCanvas()` without recursing. A light 1 px line in the black
capture was checked: there is no horizontal panel border or layout gap across
the canvas at mid-height, but the canvas wrapper backdrop used
`--s2-gray-1000`, which flips to white in dark mode. Any compositor or rounding
gap under the canvas then showed that white layer. The wrapper backdrop is now
static `--s2-black` in both themes, matching the dark viewport clear colour; a
subpixel seam now stays dark. Desktop app behaviour is unchanged.

Regression check (`web/scripts/check-web.mjs`, window resize section): boot at
1000×800 at device pixel ratio 1 and 2, resize to 1440×900, wait two animation
frames, then assert the canvas buffer equals `round(CSS size × clamped DPR)`,
the `window.__terrane.status().draws` counter increased, and
`window.__terrane.frameNow()` (a readback of the current buffer that does not
call `draw()`) is non-blank. On the old code the same script fails: the
resize changes the buffer to 694×767 but the readback has mean 0 and bright 0,
and there is no draw-path counter; with the fix the draw count goes 3 → 4 and
the readback has mean 62.68 with 8,783 bright samples at 1x (mean 62.70,
8,622 bright at 2x; buffers 694×767 and 1388×1534). Local headless Chromium
screenshots: `docs/measurements/web-resize-before-black-1440.png` (old code,
black viewport) and `docs/measurements/web-resize-after-1440.png` (fixed,
terrain drawn at 1440×900).

## Limits stated in the app

- Grid 64–4096. 4096×4096 fits the written memory plan with 1 undo step
  (896 MiB resident plus the last export buffer, ≤ 128 MiB, under the
  1,024 MiB ceiling); 8192×8192 is refused by the plan (about 3,200 MiB)
  before any allocation. One Web Worker runs the single-threaded wasm core
  (the worker result: the freeze is gone, wall time unchanged), so the page
  stays responsive. Erosion progress comes from the core (hydraulic droplets
  and waves, then the thermal phase). The stable channel has no wasm threads
  and no grids above 4096; the optional COOP/COEP preview runs hydraulic
  erosion on a 4-thread wasm pool (see `docs/measurements/v1.9.0-item5.md`).
- Hydraulic, thermal and extended erosion processes (fluvial, coastal, wind,
  glacial, snow, debris) with mask layers, protect masks and stratification
  hardness for thermal erosion; no GPU erosion or plugins.
- No node graph, material layers, colour stacks or textures. Masks, splat,
  mesh objects with CSG, and pads are saved in `.terrane` (envelope 7),
  `.tses` (version 3) and local slots; rivers, roads and pads are edited,
  carved and saved in `.terrane`.
- Named save slots in IndexedDB (slots 1–3 by default plus extra named slots;
  512 MiB budget each, priced before encoding so an over-budget session is
  refused and the last save kept; snapshots stored separately) with folders
  and tags, active slot kept, plus part-based `.tses` session export/import
  (format version 3, 512 MiB budget; old part-based version 2 and single-blob
  version 1 files still import); undo keeps 8 steps at 256×256 and below, 4
  up to 2048×2048 and 1
  at 4096×4096. No sync between browsers or devices.
- Project files hold the heightfield, erosion maps, rivers, roads, carved
  masks, browser mask layers, splat weights, pads and embedded mesh objects;
  materials, colour stacks, textures and the node graph are not saved (they
  are desktop only).

## Files

- `index.html` — the single-screen workspace.
- `src/app.js` — Spectrum 2 workspace, panels, WebGL views, brush, undo/redo,
  exports, the idle worker recycle and the `window.__terrane` test hook.
- `src/wasm.js` — loader for `terrane_web.wasm` and the `tw_*` C ABI
  (including `erodeBegin`/`erodeStep`/`erodeFinish`).
- `src/engine-worker.js`, `src/engine-client.js` — worker and Promise client;
  `erodeChunked` streams core progress messages; `sessionSave`/`sessionLoad`
  move the session blob; the worker tracks the wasm linear-memory high-water
  mark (`memory()`).
- `src/persist.js` — IndexedDB (version 3) with named slots, generation-keyed
  snapshot records (`parts`), active-slot and name meta, legacy record
  migration, per-slot summaries, slot create/rename/delete and session clear;
  errors are returned to the page.
- `src/app.css` — layout, rail, status line and custom scrollbars.
- `src/icons.js`, `vendor/` — real Octicons (MIT) and the self-hosted Source
  Sans 3 / Inter fonts with their OFL files. Primer and Noto were removed.
- `scripts/build-web.mjs`, `scripts/serve-web.mjs`, `scripts/check-web.mjs`.
- `checks/` — screenshots and `report.json` from the browser check.

## v1.5.0 web notes

- Build version shown on the site and in `build.json` is `1.5.0` with core
  `1.5.0`, matching the desktop release and the repository.
- `.terrane` save/open writes envelope 7 (schema v2) with mask layers and splat
  weights; `.tses` session export writes container version 3 and reads old v1
  and v2 files. Both round-trip mask and splat data.
- Terrain-view pointer path editing adds snapping (1/64 grid), draft state
  under 2 points and undoable point edits; draft paths stay session-only.
- Browser evidence: Chromium (SwiftShader), Firefox 162.0.1 (Xvfb + llvmpipe)
  and Linux Playwright WebKit 27.2 (not Safari) have separate reports under
  `web/checks/`. See `docs/PLATFORMS.md`.


## v1.6.0 web notes

- Build version shown on the site and in `build.json` is `1.6.0` with core
  `1.6.0`, matching the desktop release and the repository.
- Erode brush on the Terrain view runs the core erosion brush inside the brush
  footprint, writes height plus erosion/deposition maps, and shares one undo
  stack and `.terrane`/slot save path with path edits.
- Export panel "Bake mask and splat layers" switch adds `mask_*` and `splat_*`
  channels to EXR16/EXR32 height exports; PNG16 drops them and reports the
  dropped layer names. A combined export that would cross the 1,024 MiB
  resident plan is refused before allocation.
- Project library slot cards list saved mask layers (name and bytes) and splat
  materials/weight bytes from slot metadata; mask/splat edits now schedule the
  same local save path as height edits. Large-grid local save refusals show a
  persistent S2 `InlineAlert` in the Local save and Project library panels.
- Browser evidence on the combined v1.6 feature branch (CI run 52681114070 on
  head `527f6a2`): Chromium 161.0.8219.4 146/146 checks, Firefox 162.0.1
  headed under Xvfb with llvmpipe 15/15, Playwright WebKit 27.2 on Linux
  headed under Xvfb 12/12 (not Safari). Hardware GPU, Safari on macOS/iOS, iOS
  and a physical phone remain untested; see `docs/PLATFORMS.md`.
- Post-release fix: the viewport now redraws when the window resizes (the
  resize handler resizes the canvas buffer at the clamped device pixel ratio
  and draws a frame), and the canvas backdrop is static black in both themes.
  The Chromium check adds a 1000→1440 resize at 1x and 2x DPR that asserts the
  buffer size, a draw-counter increment and a non-blank no-draw readback; see
  "Viewport resize and redraw" above.


## v1.7.2 round 3 web notes

- **Material layers:** Material layers panel and toolbar entry use
  `tw_materials` over the shared core `MaterialLayer`/`auto_weights`; stack
  edits (auto, add, remove, move, mute, preview) are one undo step and save in
  `.terrane`/`.tses`. Committed fixture `web/checks/fixtures/material-fixture.json`
  reads digest `d312454dfbd6c791` and means 0.5746/0.2530/0/0.1724 in both the
  Rust test and the browser; 512² auto weights measured 92.5 ms in the worker
  with 18 animation frames and a 43.7 ms longest main-thread gap
  (`docs/measurements/v1.8.0-round3-item4.md`).
- **Node graph:** the Node graph panel (gear button in the right column) edits
  the shared core `NodeGraph`: add generator/erosion/thermal/output nodes,
  remove nodes, connect and disconnect ports with `NodeGraph::validate`
  refusals, evaluate with `NodeGraph::run_with_context` using project masks,
  rivers and roads (one undo step), reset the default chain, and round-trip
  through `.terrane` and `.tses`. The right-column SVG draws the real nodes and
  links. Measured 1024² evaluate cost is in
  `docs/measurements/v1.8.0-round3-item3.md`.
- **Interchange part two:** height RAW32, float32 TIFF and float32 GeoTIFF
  export, and single-file glTF/GLB mesh import with committed
  `triangle.gltf`/`triangle.glb` fixtures; external `.bin` buffers and
  malformed glTF are refused with a clear message and leave objects unchanged.
  OBJ and STL are unchanged (`docs/measurements/v1.8.0-round3-item5.md`).
- **Still missing:** colour/albedo stacks, textures, GPU erosion, multi-file
  glTF with external buffers, normal/aux RAW32 export. The browser path keeps
  file inputs (native OS dialogs are desktop-only).


## v1.8.0 round 4 web notes

- **Node graph kinds (item 2):** the graph panel `Add node` select offers
  generator, tile, operation, erosion, thermal, process, mask generator, mask
  operation, mask, scalar and output; `graph add` refuses `plugin` with
  "graph: plugin nodes need a .wasm or .wat file on disk and cannot run in the
  browser". 1024² evaluate: 95.8 ms wall/core, 18 animation frames, 32 ms
  longest main-thread gap, one undo step; `.tses` digest `8c6a6e9d9d9aa33d`
  unchanged after round trip (`docs/measurements/v1.8.0-item2.md`).
- **Material blend and weight brush (item 4):** each layer has a blend mode
  (Normal, Multiply, Add, Screen, Overlay) applied by `bake_material_albedo`;
  the Paint weight brush drags on the terrain/map view; `.terrane` keeps the
  stack, blend modes and weights. Web fixture digest `822a220cc77cc4e9` matches
  the core fixture; project round trip `92ce8a914574a665` saved = reopened
  (`docs/measurements/v1.8.0-item4.md`).
- **Texture set export (item 5):** Export panel button `Download texture set
  ZIP` writes height.png, normal.png, ao.png, splat.png or mask-<name>.png and
  manifest.json in one stored ZIP; single-file exports unchanged. CI 256²:
  340,696 bytes total; height 113,793, normal 175,082, AO 47,672, splat 2,709
  bytes (`docs/measurements/v1.8.0-item5.md`).
- **GPU erosion (item 3):** not shipped in the browser; the test VM has no
  hardware GPU (SwiftShader only) and wasm has no GPU scatter path. CPU
  `percentile_high` now selects instead of sorting; 2048² probe median wall
  1976 -> 1843 ms, peak wasm 197.8 MiB; 512² showed no stable gain under shared
  VM load (`docs/measurements/v1.8.0-item3.md`).
