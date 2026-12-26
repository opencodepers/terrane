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
  `tw_load`, …) and needs no wasm-bindgen. The local release build is 1,208,375
  bytes (1,180 KB).
- **Renderer:** `web/src/app.js` is plain ES modules. The Terrain view draws a
  lit triangle mesh (solid or wireframe), the Map view draws a textured quad of
  the core's map raster, in WebGL 2, with a WebGL 1 fallback (`?gl=1`, or when
  WebGL 2 is missing). Orbit, zoom, pan and double-click reset work on the
  terrain; the brush paints on the terrain or the map.
- **App:** Primer CSS and real Octicons copied into `web/vendor/`, dark, light
  and auto themes, custom scrollbars, one screen with a fixed rail and a status
  line. `window.__terrane` is the test hook the browser check uses.
- **Grid:** 64×64 to 512×512 cells (default 256×256 using 65,536 cells). The
  core supports up to 8192×8192; the browser caps the grid so a run stays
  responsive in single-threaded WebAssembly.

## What works

- **Generators:** the five core presets (alpine, island, canyon, badlands,
  dunes) and the custom `fbm`, `ridged`, `billow` and domain-warped `fbm`
  generators, with seed, grid size, world size, height scale and sea level.
- **Erosion:** hydraulic erosion (droplets, capacity, erosion and deposition
  rates, inertia, gravity, evaporation, min slope, brush radius, max steps,
  wave size, seed) and thermal erosion (talus angle, iterations, rate). Erosion
  stores its maps and they appear in the Map view.
- **Brush:** raise, lower, smooth and flatten with radius and strength, painted
  by dragging on the Terrain or Map view; stroke-level undo and redo.
- **Views:** lit 3D terrain mesh, 3D wireframe mesh, and 2D map layers (shaded
  relief, height, normal, colour, flow, sediment, erosion, deposition,
  wetness) in the Map view.
- **Export:** PNG map (encoded by `terrane-core` from the current grid), PNG
  viewport snapshot, OBJ and binary STL with a vertex-budget stride, and the
  `.terrane` project save (schema v2) and open through the core's own project
  reader/writer.
- **Status:** a footer naming the solver version, grid size, renderer backend
  and limits, plus an in-app Status dialog listing what works, what is missing
  against the desktop app and what is not tested.

## What is missing against the desktop app

- The wgpu offscreen renderer (colour render with materials and objects) and
  the tile render farm.
- The node graph editor; masks, splat maps, material layers, colour/albedo
  stack, textures, rivers, roads, pads, protect masks and mesh objects with CSG.
- Extended erosion processes (fluvial, coastal, wind, glacial, snow, debris),
  stratification hardness, erosion protection and WASM plugins.
- EXR, TIFF, GeoTIFF, RAW and glTF/GLB scene export; OBJ/STL/glTF import;
  native file dialogs; the prompt-to-heightmap plans; the CLI and MCP server.
- Grids larger than 512×512 (the desktop app handles 8192×8192).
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
edits, undo/redo, maps, mesh views, PNG/OBJ/STL/project exports, layout and a
zero console-error count: **30/30 checks pass**. Screenshots and
`report.json` are in [checks/](checks/report.json).

Numbers from the check run on this machine (headless Chromium, SwiftShader
software GL):

- Core `terrane-core` 1.3.0 in WebAssembly, 1,208,375 bytes; opening grid
  256×256 (65,536 cells), WebGL 2 (WebGL 1 fallback passes too).
- Hydraulic erosion: 4,000 droplets; thermal erosion: 4 iterations; 1,195 ms.
- PNG map: 205,808 bytes, 256×256. OBJ: 9,036,978 bytes. STL: 6,502,584 bytes
  (130,050 triangles). Project save: 1,310,966 bytes.

The live check also found and fixed a real WebGL bug: after opening a
`.terrane` project while the Map view was showing, the map canvas stayed
black because an enabled vertex attribute still pointed at a deleted mesh
buffer, so WebGL rejected the map draw call. `draw()` now disables attribute
arrays it does not use before each draw.

Not tested: a hardware GPU, Firefox, Safari, iOS or a physical phone.

## Limits stated in the app

- Grid 64–512; single-threaded WebAssembly, so large grids and long erosion
  runs are slow.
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
- `src/wasm.js` — loader for `terrane_web.wasm` and the `tw_*` C ABI.
- `src/app.css` — layout, rail, status line and custom scrollbars.
- `src/icons.js`, `vendor/` — real Octicons, Primer CSS, Primer primitives and
  Noto fonts (copied from the repository's own web assets and Primer, MIT).
- `scripts/build-web.mjs`, `scripts/serve-web.mjs`, `scripts/check-web.mjs`.
- `checks/` — screenshots and `report.json` from the browser check.
