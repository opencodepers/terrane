# Terrane Web

The browser build of Terrane, live at <https://opencodepers.github.io/terrane/>.
No install, no account, no server: a static site that runs the repository's own
`terrane-core` as WebAssembly and draws the terrain and its maps with WebGL.

## What it is

- **Solver:** `crates/terrane-web` is a small `cdylib` for
  `wasm32-unknown-unknown` around `terrane-core` (presets and generators,
  hydraulic and thermal erosion, brush edits, map rasters, height statistics,
  PNG/OBJ/STL writers and the project file reader/writer). It exposes a plain C
  ABI (`tw_new`, `tw_erode`, `tw_brush`, `tw_map`, `tw_export`, `tw_save`,
  `tw_load`, `tw_erode_begin`/`tw_erode_step`/`tw_erode_finish`,
  `tw_session_save`/`tw_session_load`, …) and needs no wasm-bindgen. The local
  release build is 1,243,053 bytes (1,214 KB), SHA-256
  `76232e105f3789024ae800979d5e60e19b65d019b03edafde977221458e6840d`; it is the
  same wasm binary as 1.3.0-web.4 because no Rust source changed in
  1.3.0-web.5. The live Pages build for 1.3.0-web.5 is 1,369,947 bytes (same
  wasm binary as 1.3.0-web.4; SHA-256
  `1b7524606e49d003a23ba4e011bbb5441347b1621a0fec4383b26b4a60f8089f`).
- **Worker:** `web/src/engine-worker.js` owns the wasm module and runs every
  `terrane-core` call off the main thread; `web/src/engine-client.js` is the
  Promise-based client the page awaits. The page keeps rendering and taking
  input during long erosion runs.
- **Renderer:** `web/src/app.js` is plain ES modules. The Terrain view draws a
  lit triangle mesh (solid or wireframe), the Map view draws a textured quad of
  the core's map raster, in WebGL 2, with a WebGL 1 fallback (`?gl=1`, or when
  WebGL 2 is missing). Orbit, zoom, pan and double-click reset work on the
  terrain; the brush paints on the terrain or the map.
- **App:** Primer CSS and real Octicons copied into `web/vendor/`, dark, light
  and auto themes, custom scrollbars, one screen with a fixed rail and a status
  line. `window.__terrane` is the test hook the browser check uses.
- **Grid:** 64×64 to 2048×2048 cells (default 256×256 using 65,536 cells). The
  core supports up to 8192×8192; the browser caps the grid at 2048×2048 and
  refuses any request above the 1,024 MiB browser budget from the written
  memory plan before allocating (4096×4096 needs about 2,048 MiB planned and is
  refused with a message; `?grid=4096` shows it). Every core call runs in a Web
  Worker so the page stays responsive.

## What works

- **Generators:** the five core presets (alpine, island, canyon, badlands,
  dunes) and the custom `fbm`, `ridged`, `billow` and domain-warped `fbm`
  generators, with seed, grid size, world size, height scale and sea level.
- **Erosion:** hydraulic erosion (droplets, capacity, erosion and deposition
  rates, inertia, gravity, evaporation, min slope, brush radius, max steps,
  wave size, seed) and thermal erosion (talus angle, iterations, rate). Erosion
  stores its maps and they appear in the Map view. Hydraulic erosion runs wave
  by wave through `terrane_core::HydraulicErosion`, so the busy label shows the
  core's finished droplet and wave counts (and the thermal phase).
- **Brush:** raise, lower, smooth and flatten with radius and strength, painted
  by dragging on the Terrain or Map view; stroke-level undo and redo.
- **Views:** lit 3D terrain mesh, 3D wireframe mesh, and 2D map layers (shaded
  relief, height, normal, colour, flow, sediment, erosion, deposition,
  wetness) in the Map view.
- **Export:** PNG map (encoded by `terrane-core` from the current grid), PNG
  viewport snapshot, OBJ and binary STL with a vertex-budget stride, and the
  `.terrane` project save (schema v2) and open through the core's own project
  reader/writer.
- **Worker and busy label:** while a core call runs, the busy label shows real
  elapsed time and "running in Web Worker". For erosion it also shows real
  progress from the core: `hydraulic 2,048 / 20,000 droplets (10%)` while waves
  run, then `thermal erosion`; thermal iterations are one core call and are not
  itemised.
- **Local save:** every finished edit (generate, erosion, brush, undo, redo,
  open project) schedules a save of the worker's whole session (current terrain
  plus undo/redo stacks) to the active one of three IndexedDB slots, and a
  reload restores it. A slot can be exported to a `.tses` file and imported
  back through the worker's validator; see "Local persistence" below.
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
  undo limit is 8 steps at 256×256 and below, and 4 steps above 256×256. Undo
  moves a snapshot to redo and a new edit clears redo, so the stacks hold at
  most `undoLimit` snapshots in total (4 above 256×256), not 8. (The earlier
  1.3.0-web.4 plan counted 9 snapshots at 2048² = 864 MiB; that was
  conservative and is corrected here.)
- Main-thread copies: the height `Float32Array` (4 bytes/cell), the RGBA map
  raster (4 bytes/cell), and a stride-limited WebGL mesh (160×160 vertices
  solid, 96×96 wireframe, about 2 MB together, independent of grid size).

The project encoder (`encode_project`) writes heights plus four maps
(erosion, deposition, flow, wetness = 16 bytes/cell); `sediment` is derived on
load. So one encoded snapshot is **4 bytes/cell** without maps and
**20 bytes/cell** with maps. A session encode makes a temporary copy capped at
128 MiB (`MAX_SESSION_BYTES`).

**Planned worst case** = current project with all five maps + `undoLimit`
map-bearing snapshots (raw arrays) + one 128 MiB session encode copy:

| Grid | Cells | One project with maps (24 B/cell) | Projects in the worst case | Raw snapshots | + 128 MiB encode copy = planned worst case | Measured wasm peak |
| --- | --- | --- | --- | --- | --- | --- |
| 1024×1024 | 1,048,576 | 24 MiB | 5 (undo limit 4) | 120 MiB | 248 MiB | not measured in 1.3.0-web.5 |
| 2048×2048 | 4,194,304 | 96 MiB | 5 (undo limit 4) | 480 MiB | 608 MiB | **674.6 MiB** (707,330,048 bytes) |
| 4096×4096 | 16,777,216 | 384 MiB | 5 (undo limit 4) | 1,920 MiB | 2,048 MiB | refused before allocation |

(MiB = 1,048,576 bytes.) These are raw array bytes; the wasm allocator and
temporary encode/decode copies add overhead.

**Measured 2048×2048 peak (check run, 1.3.0-web.5):** a fresh page/worker
restored the eroded 2048² terrain with maps (0 undo steps), then four brush
dabs filled the undo stack with four map-bearing snapshots. The peak wasm
linear memory was **674.6 MiB** (`WebAssembly.Memory.buffer.byteLength`, a
high-water mark sampled after every worker call), 66.6 MiB (+11%) above the
608 MiB plan because of allocator overhead and temporary copies, and below the
1,024 MiB budget. A standalone run of the same path read 604.9 MiB. The JS
heap is sampled at checkpoints with `performance.memory` only (135.9 MiB in
this run) and is not a tracked peak; GPU buffers, the browser process and
non-wasm memory are not counted. The saved session under the 128 MiB cap was
83,886,474 bytes, with the 4 oldest undo snapshots dropped by the cap.

**Browser budget and clean refusal:** a grid request is priced with the same
formula before any core call (24 bytes/cell × cells × (1 + undoLimit) + 128
MiB). If the planned worst case is above **1,024 MiB**, the page refuses with a
visible message, allocates nothing and keeps the current terrain. 2048×2048
plans 608 MiB and fits; 4096×4096 plans 2,048 MiB and is refused. The core's
own `MAX_GRID` also stays at 2048. In the check, 4096² is refused in the normal
browser and under a capped JS heap (`--js-flags=--max-old-space-size=96`,
reported `jsHeapSizeLimit` 192 MiB): `?grid=4096` shows the refusal, the page
stays alive and then generates a 128² grid. 4096² was not allocated to see it
die; the refusal is a pre-flight plan check.

Decision: the browser ceiling is **2048×2048**, and 4096×4096 is refused by
the plan rather than attempted. Local persistence stores at most 128 MiB per
slot and drops the oldest snapshots when a grid is too large for that cap (see
below).

## Local persistence (IndexedDB): three save slots and `.tses` files

- Every finished change (generate, erosion, brush stroke, undo, redo, opened
  project, imported session) schedules a save of the worker's whole session to
  the active slot: the current `Project` plus the undo and redo stacks, each
  written with `terrane_core::format::encode_project`. The blob is `TSES` +
  version + a JSON header with the snapshot lengths + the project blobs, so the
  saved state always matches the worker's undo state (taken in the worker after
  the edit, not reconstructed on the page).
- There are **three numbered save slots** (`slot-1`, `slot-2`, `slot-3`) in
  the IndexedDB database `terrane-web`, store `sessions`; the active slot is
  kept in the `meta` store. A version 1 database's single `current` record is
  migrated to slot 1 on open. The Project panel has a slot picker, per-slot
  byte/grid/undo summaries, **Clear this slot**, **Export session** and
  **Import session**. Switching to a non-empty slot flushes any pending save to
  the old slot, loads the other slot's terrain and undo history; switching to
  an empty slot keeps the current terrain and saves it there.
- The session cap is **128 MiB per slot** (`134,217,728` bytes). The current
  terrain is always kept; undo snapshots are kept newest first while they fit
  and the oldest are dropped; redo snapshots are kept nearest first. The save
  reports the bytes stored, the undo/redo counts kept and how many were
  dropped. Quota, open or validation errors surface in the status line, the
  banner and the Project panel (no silent failure).
- On page load the active slot's session is validated and restored before the
  default terrain is generated; if it is missing or invalid the page says so
  and generates the opening alpine terrain.
- **Export session** downloads the active session as
  `terrane-session-slot<N>-<W>x<H>.tses` (the same `TSES` blob).
  **Import session** reads a `.tses` file, validates it through the worker's
  `tw_session_load` (magic, version, header, snapshot lengths, grid limits,
  trailing bytes) and restores terrain and undo into the active slot. Invalid
  or truncated files show an error and leave the current terrain and slots
  untouched.
- Stored bytes follow the encoded sizes above: a 1024² height-only snapshot
  is 4 MiB and with maps 20 MiB; a 2048² height-only snapshot is 16 MiB and
  with maps 80 MiB. A 2048² terrain after erosion with two height-only undo
  snapshots is 112 MiB and fits; a further undo snapshot taken after erosion
  carries maps (80 MiB) and pushes the total over the cap, so older snapshots
  are dropped and reported.
- Measured in the check (1.3.0-web.5): slot 1 held a 256² terrain A with one
  undo step (524,846 bytes); slot 2 held a 128² island terrain B (65,881
  bytes); a reload restored slot 2 (128×128), switching to slot 1 restored
  256×256 and its undo step in 103 ms and undo worked; export produced
  `terrane-session-slot1-256x256.tses` (524,846 bytes, `TSES` magic); importing
  it into slot 2 restored 256×256 with 1 undo (slot 2 became 524,846 bytes);
  a garbage file and a truncated file were refused with "not a Terrane session
  blob" and "header is truncated" and the terrain stayed intact.

## What is missing against the desktop app

Plainly: this browser build does not do the desktop's wgpu offscreen renderer
and tile farm, node graph editor, masks/splat/material layers, rivers/roads/
pads/protect masks, mesh objects with CSG, extended erosion processes,
plugins, EXR/TIFF/GeoTIFF/RAW/glTF export, OBJ/STL/glTF import, native file
dialogs, prompt plans, CLI or MCP server, grids above 2048×2048 (4096×4096 is
refused by the memory plan), wasm threads, a named project library, or local
saves synced between browsers or devices (three numbered slots and `.tses`
export/import files exist).

- The wgpu offscreen renderer (colour render with materials and objects) and
  the tile render farm.
- The node graph editor; masks, splat maps, material layers, colour/albedo
  stack, textures, rivers, roads, pads, protect masks and mesh objects with CSG.
- Extended erosion processes (fluvial, coastal, wind, glacial, snow, debris),
  stratification hardness, erosion protection and WASM plugins.
- EXR, TIFF, GeoTIFF, RAW and glTF/GLB scene export; OBJ/STL/glTF import;
  native file dialogs; the prompt-to-heightmap plans; the CLI and MCP server.
- Grids larger than 2048×2048 (the desktop app handles 8192×8192). The memory
  plan above prices 4096×4096 at 2,048 MiB planned (above the 1,024 MiB
  budget) and refuses it before allocation; the measured 2048×2048 peak with
  four map-bearing undo snapshots was 674.6 MiB wasm linear memory.
- Multi-threaded wasm erosion: needs nightly `-Z build-std` + `rust-src` and
  `SharedArrayBuffer` with COOP/COEP headers, which GitHub Pages cannot send;
  the worker moves work off the main thread but the core is single-threaded.
- Undo history and terrains persist in this browser's IndexedDB in three
  numbered slots and can be moved as `.tses` files; there is no named project
  library and no sync between browsers or devices. A session over the 128 MiB
  cap drops its oldest undo snapshots. Undo keeps at most 8 steps (4 above
  256×256).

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

`check-web.mjs` serves `web/dist` and drives headless Chromium with real
pointer, keyboard and download events at 1440×900 and 390×844 in dark and
light, plus the WebGL 1 fallback. It asserts the generator, erosion, brush
edits, undo/redo, maps, mesh views, PNG/OBJ/STL/project exports, layout, and a
zero console-error count. It also checks that the core runs in a Web Worker,
that a 512×512 erosion run keeps the page animating and accepts input, that
1024×1024 and 2048×2048 generation, the 3D view and the map raster work, that
core progress counts are monotonic from 0 to 20,000 droplets in 40 waves, that
a real page reload restores the terrain and undo stack from IndexedDB (256²
and 2048², including the 128 MiB cap dropping old snapshots), that the 2048²
memory test peaks at 674.6 MiB wasm linear memory inside the written plan,
that 4096² is refused cleanly in the normal browser and under a capped JS heap
(`?grid=4096`), and that two save slots, the slot picker, `.tses` export and
import and invalid-file refusal all work: **58/58 checks pass** (about 3.5
minutes). Screenshots and `report.json` are in [checks/](checks/report.json).

Numbers from the check run on this machine (headless Chromium, SwiftShader
software GL):

- Core `terrane-core` 1.3.0 in WebAssembly, local release 1,243,053 bytes,
  SHA-256 `76232e105f3789024ae800979d5e60e19b65d019b03edafde977221458e6840d`
  (same wasm as 1.3.0-web.4); live Pages build for 1.3.0-web.5 is 1,369,947
  bytes (same wasm binary); opening grid 256×256 (65,536 cells), WebGL 2
  (WebGL 1 fallback passes too).
- Hydraulic erosion: 4,000 droplets; thermal erosion: 4 iterations; 108.3 ms.
- 1.3.0-web.5 final check run (this machine, headless Chromium SwiftShader):
  2048×2048 generation 6,631 ms; one brush dab 3,975 ms; 2,000 droplets + 2
  thermal iterations 2,667 ms; session save 117,441,340 bytes in 609 ms encode
  + 891 ms IndexedDB put, reload restore 1,124 ms; cap-drop save 83,886,474
  bytes (3 undo dropped) in 575 ms + 1,065 ms, restore 955 ms; 1024×1024
  generation 1,207 ms. 256² persistence: 2,884,438 bytes, encode 7.8 ms, put
  15.6 ms, restore 194.6 ms.
- 2048² memory test (1.3.0-web.5): peak wasm linear memory 674.6 MiB
  (707,330,048 bytes) with current terrain + 4 map-bearing undo snapshots; raw
  plan 480 MiB + 128 MiB session copy = 608 MiB planned; JS heap checkpoint
  sample 135.9 MiB (not a tracked peak). Stored 83,886,474 bytes, 4 oldest undo
  snapshots dropped by the 128 MiB cap.
- 512² worker run, same settings: 808 ms wall, 41 progress updates, 57
  animation frames, 332 ms longest main-thread gap; one blocking worker call
  758 ms. Erosion code is unchanged from 1.3.0-web.4 (683 ms in that run;
  683–808 ms across runs is run-to-run variation). Worker result: the freeze is
  gone, wall time unchanged.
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

Not tested: a hardware GPU, Firefox, Safari, iOS or a physical phone.

## Limits stated in the app

- Grid 64–2048; 4096×4096 is refused by the written memory plan (2,048 MiB
  planned > 1,024 MiB budget) before any allocation. One Web Worker runs the
  single-threaded wasm core (the worker result: the freeze is gone, wall time
  unchanged), so the page stays responsive. Erosion progress comes from the
  core (hydraulic droplets and waves, then the thermal phase); no wasm threads
  and no grids above 2048.
- Hydraulic and thermal erosion only; no extended processes, stratification,
  protection masks or plugins.
- No node graph, mask/splat/material editing, rivers, roads, objects or CSG.
- Three save slots in IndexedDB (128 MiB cap each, oldest snapshots dropped
  when over), active slot kept, plus `.tses` session export/import; undo keeps
  8 steps (4 above 256×256). No named project library or shared/synced saves.
- Project files hold the heightfield and erosion maps; materials, masks,
  splat, graph, rivers, roads and objects are desktop only.

## Files

- `index.html` — the single-screen workspace.
- `src/app.js` — Primer workspace, panels, WebGL views, brush, undo/redo,
  exports and the `window.__terrane` test hook.
- `src/wasm.js` — loader for `terrane_web.wasm` and the `tw_*` C ABI
  (including `erodeBegin`/`erodeStep`/`erodeFinish`).
- `src/engine-worker.js`, `src/engine-client.js` — worker and Promise client;
  `erodeChunked` streams core progress messages; `sessionSave`/`sessionLoad`
  move the session blob; the worker tracks the wasm linear-memory high-water
  mark (`memory()`).
- `src/persist.js` — IndexedDB (version 2) with three save slots, active-slot
  meta, legacy migration, per-slot summaries and session clear; errors are
  returned to the page.
- `src/app.css` — layout, rail, status line and custom scrollbars.
- `src/icons.js`, `vendor/` — real Octicons, Primer CSS, Primer primitives and
  Noto fonts (copied from the repository's own web assets and Primer, MIT).
- `scripts/build-web.mjs`, `scripts/serve-web.mjs`, `scripts/check-web.mjs`.
- `checks/` — screenshots and `report.json` from the browser check.
