# Terrane Web 1.3.0-web.1 — 2026-12-26

Tag: `web-v1.3.0` · Live app: <https://opencodepers.github.io/terrane/>

The first real browser build of Terrane. The desktop 1.3.0 application and
crate versions are unchanged; this release adds the new `terrane-web` crate
and the `web/` app, and ships them to GitHub Pages.

## What was built

- **`crates/terrane-web`** — `cdylib` for `wasm32-unknown-unknown` around the
  repository's own `terrane-core`: presets and generators, hydraulic and
  thermal erosion, brush edits, map rasters, height statistics, PNG/OBJ/STL
  writers and the `.terrane` project reader/writer. Plain C ABI (`tw_*`), no
  wasm-bindgen. Local release build (Rust 1.101.0): 1,208,375 bytes (1,180 KB),
  SHA-256 `6fa9f396969f3a7b371c2f807ba7d5cc1d0e259008e70b3412ad7bb62afb44a1`.
  `cargo test -p terrane-web` passes (1 host test covering generate, erode,
  brush, map, export and project round-trip through the ABI).
- **`terrane-core`** — three small additive helpers shared with the desktop
  writers: `format::encode_project` (refactored out of `write_project`),
  `mesh::export_obj_string` and `mesh::export_stl_bytes` (refactored from the
  existing exporters, same bytes). No format or behaviour change.
- **`web/`** — plain ES modules plus Primer CSS and real Octicons, dark, light
  and auto themes, custom scrollbars, one screen with a fixed rail:
  - Generators: the five core presets (alpine, island, canyon, badlands, dunes)
    and custom `fbm`, `ridged`, `billow` and domain-warped `fbm`, with seed,
    grid 64–512, world size, height scale and sea level.
  - Erosion: hydraulic and thermal with their full parameter sets, storing
    their maps.
  - Brush: raise, lower, smooth, flatten on the Terrain or Map view, with
    stroke-level undo and redo (8 steps).
  - Views: lit 3D terrain mesh, 3D wireframe, and 2D map layers (shaded
    relief, height, normal, colour, flow, sediment, erosion, deposition,
    wetness); orbit, zoom, pan, reset camera.
  - Export: PNG map from `terrane-core`, PNG viewport snapshot, OBJ, binary STL
    with a vertex-budget stride, and `.terrane` project save/open through the
    core's own reader/writer.
  - Status line: solver version, grid size, renderer backend, limits. Status
    dialog: what works, what is missing against the desktop app, what is not
    tested. WebGL 2, with a WebGL 1 fallback (`?gl=1`).
- **CI and deployment** — new `web` job in `ci.yml` (builds the wasm, runs the
  browser check and uploads screenshots/report) and a new `pages.yml` workflow
  that builds and deploys `web/dist`.

## Verification

`node web/scripts/check-web.mjs` (headless Chromium, SwiftShader software GL,
1440×900 and 390×844, dark and light, plus `?gl=1`): **30/30 checks pass**,
zero console errors. Screenshots and `web/checks/report.json` are committed.

Numbers from this run:

- Opening grid 256×256 (65,536 cells), WebGL 2; WebGL 1 fallback renders the 3D
  terrain and a map.
- Hydraulic erosion: 4,000 droplets; thermal erosion: 4 iterations; 1,195 ms.
- PNG map: 205,808 bytes, 256×256. OBJ: 9,036,978 bytes. STL: 6,502,584 bytes
  (130,050 triangles). Project save: 1,310,966 bytes, reopened in the Map view.
- Desktop 1440 dark/light and phone 390 dark/light: no sideways scroll, no
  clipped text.

The check exposed one real web bug, fixed and covered: after opening a
`.terrane` project while the Map view was showing, the map canvas stayed
black. An enabled vertex attribute still pointed at a deleted mesh buffer, so
WebGL rejected the map draw call (`INVALID_OPERATION`). `draw()` now disables
unused attribute arrays before each draw.

## Limits stated in the app

- Grid 64–512 in the browser (desktop up to 8192); single-threaded WebAssembly.
- Hydraulic and thermal erosion only; no extended processes, stratification,
  protection masks or WASM plugins.
- No node graph; no masks, splat maps, material layers, colour stacks,
  textures, rivers, roads, pads, mesh objects or CSG.
- No EXR, TIFF, GeoTIFF, RAW, glTF/GLB scene export, no OBJ/STL/glTF import,
  no native file dialogs, prompt plans, CLI, MCP server or tile render farm.
- Undo history and terrains are in memory only; 8 undo steps.
- Not tested on a hardware GPU, Firefox, Safari, iOS or a physical phone.
