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
  release build is 1,243,053 bytes (1,214 KB); the live Pages build is
  1,369,947 bytes (SHA-256
  `1b7524606e49d003a23ba4e011bbb5441347b1621a0fec4383b26b4a60f8089f`; the
  previous live build, 1.3.0-web.3, was 1,338,028 bytes).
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
  core supports up to 8192×8192; the browser caps the grid at 2048×2048 (see
  the memory plan below) and runs every core call in a Web Worker so the page
  stays responsive.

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
  plus undo/redo stacks) to IndexedDB, and a reload restores it; see
  "Local persistence" below.
- **Status:** a footer naming the solver version, grid size, renderer backend,
  local save state and limits (including "core calls run in a Web Worker"),
  plus an in-app Status dialog listing what works, what is missing against the
  desktop app and what is not tested.

## Memory plan for grids above 1024

The layers and bytes are read from `crates/terrane-core/src/heightfield.rs`:

- `Heightfield.data`: heights, one `f32` per cell = 4 bytes/cell.
- `Heightfield.maps`: `erosion`, `deposition`, `flow`, `wetness`, `sediment`,
  each an `f32` vector of `cells` values when erosion has run = 5 × 4 =
  20 bytes/cell. Before erosion the map vectors are empty (0 bytes).
- A `Heightfield` is therefore **4 bytes/cell without maps** and **24 bytes/cell
  with all five maps**.
- Each undo/redo step in `terrane-web` is a full `Project` clone (one
  `Heightfield`, with whatever maps it held when the snapshot was taken). The
  undo limit is 8 steps at 256×256 and below, and 4 steps above 256×256.
- Main-thread copies: the height `Float32Array` (4 bytes/cell), the RGBA map
  raster (4 bytes/cell), and a stride-limited WebGL mesh (160×160 vertices
  solid, 96×96 wireframe, about 2 MB together, independent of grid size).

The project encoder (`encode_project`) writes heights plus four maps
(erosion, deposition, flow, wetness = 16 bytes/cell); `sediment` is derived on
load. So one encoded snapshot is **4 bytes/cell** without maps and
**20 bytes/cell** with maps.

Worst case is current terrain plus all undo and redo steps (9 snapshots) each
holding all five maps in memory:

| Grid | Cells | Heights only | All 5 maps | One project with maps in memory | One encoded snapshot with maps | Worst case, 9 snapshots with maps | Typical generate + 4 brush undo steps (5 height-only snapshots) |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1024×1024 | 1,048,576 | 4 MiB | 20 MiB | 24 MiB | 20 MiB | 216 MiB | 20 MiB |
| 2048×2048 | 4,194,304 | 16 MiB | 80 MiB | 96 MiB | 80 MiB | 864 MiB | 80 MiB |
| 4096×4096 | 16,777,216 | 64 MiB | 320 MiB | 384 MiB | 320 MiB | 3.4 GiB | 320 MiB |

(MiB = 1,048,576 bytes.) These are raw wasm/JS array bytes; the browser and
wasm allocator add overhead, and encoding a session makes a temporary copy.

Decision: the browser ceiling is **2048×2048**. 2048×2048 fits the plan on a
normal desktop browser for the normal path (generate, brush, one erosion run),
and the browser check measures it. The worst case at 2048×2048 (9 map-bearing
snapshots, 864 MiB, plus erosion working buffers and session encoding copies)
is the documented risk: it can exceed memory on a low-memory device. 4096×4096
is not shipped: one map-bearing project is 384 MiB, the 9-snapshot worst case
is 3.4 GiB, and wasm32 linear memory plus the copies needed for erosion and
encoding exceed a safe browser budget. Local persistence stores at most
128 MiB per session and drops the oldest snapshots when a grid is too large
for that cap (see below).

## Local persistence (IndexedDB)

- Every finished change (generate, erosion, brush stroke, undo, redo, opened
  project, restored session) schedules a save of the worker's whole session:
  the current `Project` plus the undo and redo stacks, each written with
  `terrane_core::format::encode_project`. The blob is `TSES` + version + a
  JSON header with the snapshot lengths + the project blobs, so the saved
  state always matches the worker's undo state (the snapshot is taken in the
  worker after the edit, not reconstructed on the page).
- The session cap is **128 MiB** (`134,217,728` bytes). The current terrain is
  always kept; undo snapshots are kept newest first while they fit and the
  oldest are dropped; redo snapshots are kept nearest first. The save reports
  the bytes stored, the undo/redo counts kept and how many were dropped.
- Saves go to IndexedDB database `terrane-web`, store `sessions`, key
  `current`. Quota or open errors surface in the status line, the banner and
  the Project panel (no silent failure).
- On page load the saved session is validated and restored before the default
  terrain is generated; if it is missing or invalid the page says so and
  generates the opening alpine terrain. **Clear local save** removes it.
- Stored bytes follow the encoded sizes above: a 1024² height-only snapshot
  is 4 MiB and with maps 20 MiB; a 2048² height-only snapshot is 16 MiB and
  with maps 80 MiB. A 2048² terrain after erosion with two height-only undo
  snapshots is 112 MiB and fits; a further undo snapshot taken after erosion
  carries maps (80 MiB) and pushes the total over the cap, so older snapshots
  are dropped and reported.

## What is missing against the desktop app

Plainly: this browser build does not do the desktop's wgpu offscreen renderer
and tile farm, node graph editor, masks/splat/material layers, rivers/roads/
pads/protect masks, mesh objects with CSG, extended erosion processes,
plugins, EXR/TIFF/GeoTIFF/RAW/glTF export, OBJ/STL/glTF import, native file
dialogs, prompt plans, CLI or MCP server, grids above 2048×2048, wasm threads,
or more than one local save slot shared across browsers.

- The wgpu offscreen renderer (colour render with materials and objects) and
  the tile render farm.
- The node graph editor; masks, splat maps, material layers, colour/albedo
  stack, textures, rivers, roads, pads, protect masks and mesh objects with CSG.
- Extended erosion processes (fluvial, coastal, wind, glacial, snow, debris),
  stratification hardness, erosion protection and WASM plugins.
- EXR, TIFF, GeoTIFF, RAW and glTF/GLB scene export; OBJ/STL/glTF import;
  native file dialogs; the prompt-to-heightmap plans; the CLI and MCP server.
- Grids larger than 2048×2048 (the desktop app handles 8192×8192). The memory
  plan above explains why 4096×4096 is not shipped. The 2048×2048 worst case
  with map-bearing undo snapshots is 864 MiB; the normal path is much smaller.
- Multi-threaded wasm erosion: needs nightly `-Z build-std` + `rust-src` and
  `SharedArrayBuffer` with COOP/COEP headers, which GitHub Pages cannot send;
  the worker moves work off the main thread but the core is single-threaded.
- Undo history and terrains persist only in this browser's IndexedDB for one
  session; there is no project library or multiple saved slots. A session
  over the 128 MiB cap drops its oldest undo snapshots. Undo keeps at most 8
  steps (4 above 256×256).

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
core progress counts are monotonic from 0 to 20,000 droplets in 40 waves, and
that a real page reload restores the terrain and undo stack from IndexedDB
(256² and 2048², including the 128 MiB cap dropping old snapshots):
**49/49 checks pass**. Screenshots and `report.json` are in [checks/](checks/report.json).

Numbers from the check run on this machine (headless Chromium, SwiftShader
software GL):

- Core `terrane-core` 1.3.0 in WebAssembly, local release 1,243,053 bytes;
  live Pages build 1,369,947 bytes (previous live build 1.3.0-web.3,
  1,338,028 bytes); opening grid 256×256 (65,536 cells), WebGL 2 (WebGL 1
  fallback passes too).
- Hydraulic erosion: 4,000 droplets; thermal erosion: 4 iterations; 108.3 ms.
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
  undo snapshots): 2,884,438 bytes stored; session encode 10.2 ms, IndexedDB
  put 14.6 ms; after a page reload the terrain, 2 undo steps and the map data
  were back in 59.3 ms, and undo after reload restored the erosion state
  (height sum 32,245.90 → 31,015.34).
- 1024×1024 generation (1,048,576 cells): 1,211 ms; map raster 4,194,304
  bytes.
- 2048×2048 (4,194,304 cells, alpine seed 7): generation 5,059 ms; map raster
  16,777,216 bytes; one brush dab 4,101 ms; hydraulic erosion of 2,000 droplets
  plus 2 thermal iterations 2,716 ms. Session save after that: 117,441,340
  bytes (112 MiB) with both height-only undo snapshots kept, encode 544 ms,
  IndexedDB put 1,395 ms; reload restored it in 977 ms. One more brush dab made
  the undo snapshot carry maps (80 MiB), so the save kept 83,886,474 bytes
  (80 MiB), dropped the 3 older undo snapshots, encode 447 ms, IndexedDB put
  862 ms; reload restored the terrain in 552 ms. The check prints these
  numbers; the page's own readout shows timings for the viewer's machine.
- PNG map: 165,488 bytes, 256×256. OBJ: 9,030,913 bytes. STL: 6,502,584 bytes
  (130,050 triangles). Project save: 1,310,966 bytes.

The live check also found and fixed a real WebGL bug: after opening a
`.terrane` project while the Map view was showing, the map canvas stayed
black because an enabled vertex attribute still pointed at a deleted mesh
buffer, so WebGL rejected the map draw call. `draw()` now disables attribute
arrays it does not use before each draw.

Not tested: a hardware GPU, Firefox, Safari, iOS or a physical phone.

## Limits stated in the app

- Grid 64–2048; one Web Worker runs the single-threaded wasm core (the worker
  result: the freeze is gone, wall time unchanged), so the page stays
  responsive. Erosion progress comes from the core (hydraulic droplets and
  waves, then the thermal phase); no wasm threads and no grids above 2048.
- Hydraulic and thermal erosion only; no extended processes, stratification,
  protection masks or plugins.
- No node graph, mask/splat/material editing, rivers, roads, objects or CSG.
- One stored session in IndexedDB (128 MiB cap, oldest snapshots dropped when
  over); undo keeps 8 steps (4 above 256×256). No project library or shared
  saves.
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
  move the session blob.
- `src/persist.js` — IndexedDB open/read/write/clear with errors returned to
  the page.
- `src/app.css` — layout, rail, status line and custom scrollbars.
- `src/icons.js`, `vendor/` — real Octicons, Primer CSS, Primer primitives and
  Noto fonts (copied from the repository's own web assets and Primer, MIT).
- `scripts/build-web.mjs`, `scripts/serve-web.mjs`, `scripts/check-web.mjs`.
- `checks/` — screenshots and `report.json` from the browser check.
