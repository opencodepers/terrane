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
  `tw_load`, `tw_erode_begin`/`tw_erode_step`/`tw_erode_finish`, …) and needs
  no wasm-bindgen. The local release build is 1,216,094 bytes (1,188 KB); the
  live Pages build is 1,326,873 bytes.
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
- **Grid:** 64×64 to 1024×1024 cells (default 256×256 using 65,536 cells). The
  core supports up to 8192×8192; the browser caps the grid at 1024×1024 and
  runs every core call in a Web Worker so the page stays responsive.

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
- **Status:** a footer naming the solver version, grid size, renderer backend
  and limits (including "core calls run in a Web Worker"), plus an in-app Status
  dialog listing what works, what is missing against the desktop app and what
  is not tested.

## What is missing against the desktop app

- The wgpu offscreen renderer (colour render with materials and objects) and
  the tile render farm.
- The node graph editor; masks, splat maps, material layers, colour/albedo
  stack, textures, rivers, roads, pads, protect masks and mesh objects with CSG.
- Extended erosion processes (fluvial, coastal, wind, glacial, snow, debris),
  stratification hardness, erosion protection and WASM plugins.
- EXR, TIFF, GeoTIFF, RAW and glTF/GLB scene export; OBJ/STL/glTF import;
  native file dialogs; the prompt-to-heightmap plans; the CLI and MCP server.
- Grids larger than 1024×1024 (the desktop app handles 8192×8192). Memory
  maths for 2048²/4096² (about 0.5–0.6 GiB / 2.2–2.6 GiB peak with undo
  snapshots) is in the release note; the ceiling stays 1024 until a memory
  plan and browser test exist.
- Multi-threaded wasm erosion: needs nightly `-Z build-std` + `rust-src` and
  `SharedArrayBuffer` with COOP/COEP headers, which GitHub Pages cannot send;
  the worker moves work off the main thread but the core is single-threaded.
- Undo history and generated terrains live in memory only; reloading the page
  starts fresh. Undo keeps at most 8 steps.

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
that a 512×512 erosion run keeps the page animating and accepts input, and that
1024×1024 generation, the 3D view and the map raster work, and that core
progress counts are monotonic from 0 to 20,000 droplets in 40 waves:
**37/37 checks pass**. Screenshots and `report.json` are in [checks/](checks/report.json).

Numbers from the check run on this machine (headless Chromium, SwiftShader
software GL):

- Core `terrane-core` 1.3.0 in WebAssembly, local release 1,216,094 bytes /
  live Pages 1,326,873 bytes; opening grid 256×256 (65,536 cells),
  WebGL 2 (WebGL 1 fallback passes too).
- Hydraulic erosion: 4,000 droplets; thermal erosion: 4 iterations; 111.5 ms.
- 1.3.0-web.3 (same 512×512 alpine grid, seed 7, 20,000 droplets, 64 max
  steps, wave 512, brush radius 3, thermal 12): 768.9 ms worker wall with 41
  core progress updates, 52 animation frames and a 76 ms longest main-thread
  gap; the same run as one blocking worker call took 663.2 ms. The droplet
  loop fix (20,000 droplets now actually run instead of 262,144) explains most
  of the drop from 1.3.0-web.2's 5,537–6,074 ms; chunked round-trips add
  ~106 ms over one call. No thread speedup is claimed.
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
  6,074 ms with 367 frames and a 64 ms longest gap. The page no longer freezes.
- Raised ceiling: 1024×1024 generation (1,048,576 cells) took 967 ms; map
  raster 4,194,304 bytes.
- PNG map: 205,808 bytes, 256×256. OBJ: 9,036,978 bytes. STL: 6,502,584 bytes
  (130,050 triangles). Project save: 1,310,966 bytes.

The live check also found and fixed a real WebGL bug: after opening a
`.terrane` project while the Map view was showing, the map canvas stayed
black because an enabled vertex attribute still pointed at a deleted mesh
buffer, so WebGL rejected the map draw call. `draw()` now disables attribute
arrays it does not use before each draw.

Not tested: a hardware GPU, Firefox, Safari, iOS or a physical phone.

## Limits stated in the app

- Grid 64–1024; one Web Worker runs the single-threaded wasm core, so the page
  stays responsive. Erosion progress comes from the core (hydraulic droplets
  and waves, then the thermal phase); no wasm threads and no grids above
  1024.
- Hydraulic and thermal erosion only; no extended processes, stratification,
  protection masks or plugins.
- No node graph, mask/splat/material editing, rivers, roads, objects or CSG.
- 8 undo steps held in memory; no persistent storage between page loads.
- Project files hold the heightfield and erosion maps; materials, masks,
  splat, graph, rivers, roads and objects are desktop only.

## Files

- `index.html` — the single-screen workspace.
- `src/app.js` — Primer workspace, panels, WebGL views, brush, undo/redo,
  exports and the `window.__terrane` test hook.
- `src/wasm.js` — loader for `terrane_web.wasm` and the `tw_*` C ABI
  (including `erodeBegin`/`erodeStep`/`erodeFinish`).
- `src/engine-worker.js`, `src/engine-client.js` — worker and Promise client;
  `erodeChunked` streams core progress messages.
- `src/app.css` — layout, rail, status line and custom scrollbars.
- `src/icons.js`, `vendor/` — real Octicons, Primer CSS, Primer primitives and
  Noto fonts (copied from the repository's own web assets and Primer, MIT).
- `scripts/build-web.mjs`, `scripts/serve-web.mjs`, `scripts/check-web.mjs`.
- `checks/` — screenshots and `report.json` from the browser check.
