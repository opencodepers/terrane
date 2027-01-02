# Changelog

## [1.9.0] - 2027-01-02

Round-5 browser and shared-core release. All figures below were measured in
this round; details are in `docs/measurements/v1.9.0-item{2..5}.md`.

### Added

- **Triage:** start `c4b5c08`: 0 open issues; open PRs #52 and #53, and later
  #54 and #55, had bot-only comments (Codex review failed by usage limit,
  CodeRabbit skipped; no code findings). All four PRs merged on green and their
  branches were deleted.
- **Item 2 browser colour stacks and textures:** the shared core colour layer
  stack (colour, slope, height, noise, splat-mask and texture layers) runs in
  the browser; PNG texture import with tiling, scale, rotation and triplanar
  projection; albedo, roughness and normal channel previews; bake through
  `terrane_core::color::bake_color`; `.terrane` round trip keeps layers and
  textures. Measured 512²: 99.8 ms wall, 16 animation frames, 75.8 ms longest
  main-thread gap, plan peak 161.5 / 1,024 MiB; 1024²: 311.4 ms wall, 46
  frames, 79.2 ms gap, plan peak 259.0 / 1,024 MiB; worker peak wasm 17.25
  MiB. Workbench case `colour-stack` and four screenshots at 1440 and 390 px,
  dark and light (`docs/measurements/v1.9.0-item2.md`).
- **Item 3 browser interchange:** RAW32 export for normal, shaded, colour and
  scalar auxiliary maps; multi-file glTF import with external buffers and
  images read from a picked folder or ZIP through shared core loaders; clear
  refusals listed in `docs/INTERCHANGE.md`. 256² normal RAW32 wrote 786,432
  bytes in 13 ms; folder and ZIP imports each added one triangle/three
  vertices; missing-image and path-traversal fixtures were refused.
- **Item 4 browser plugin nodes:** a picked `.wasm` or `.wat` file runs through
  the shared `terrane-core` sandbox (`apply_plugin_bytes`, wasmi ABI v1) as one
  undo step. `terrain_terrace.wasm` (560 bytes) measured 512²: 89.0 ms wall
  and core, 39 frames, 89 ms longest gap, height sum 124,076.3 -> 141,022.0;
  1024²: 407.0 ms wall and core, 68 frames, 84 ms gap, height sum 527,394.0 ->
  564,111.0. Broken bytes and wrong ABI 2 WAT are refused with readable
  messages; plugin bytes stay in browser session state. Workbench case
  `graph-plugin` and four screenshots (`docs/measurements/v1.9.0-item4.md`).
- **Item 5 wasm threads preview:** optional 4-thread rayon wasm build behind a
  COOP/COEP-served preview (`npm run build:threaded`, `npm run serve:threaded`)
  with automatic single-thread fallback when `crossOriginIsolated` or
  `SharedArrayBuffer` is absent. Stable GitHub Pages stays single-threaded.
  Shared 4-vCPU VM, 100,000 droplets, 3-run medians: 512² threaded 1396.2 ms
  vs single 1497.7 ms (6.8% shorter); 1024² threaded 1853.6 ms vs single
  1951.1 ms (5.0% shorter); plain-server fallback 1399.9 / 1817.4 ms. Outputs
  identical (512² hash `a25feff1`, 1024² hash `6e738a43`); peak wasm 24.4 vs
  16.3 MiB at 512² and 60.3 vs 56.9 MiB at 1024². Ranges overlap on the
  shared VM; this is a small real speedup, not a scaling claim
  (`docs/measurements/v1.9.0-item5.md`).
- **Item 6 docs and release:** README, `web/README.md`, ROADMAP, CHANGELOG,
  DESIGN_AUDIT, `docs/PARITY.md`, the four measurement files and these notes;
  tag `v1.9.0` with the same archive set as v1.8.0.

### Fixed

- **Session import and worker recycle race:** main CI on `17255c7` failed at
  `check-web.mjs:1077` when the worker recycle scheduled after an old v1
  session import raced the next invalid/truncated import. `importSession` now
  cancels a pending recycle timer and waits for a running recycle before it
  validates the picked file. No timeout or threshold changed.

## [Unreleased]

### Added (2027-01-01, v1.8.0 round 4)

- **Item 1 triage:** repo start `4bcdfc3`: 0 open issues, 0 open PRs, bot-only
  comments on round-4 PRs (#47-#50); Codex review comments were failed/usage-limit
  notices with no code findings, CodeRabbit had no automatic review
  (`docs/measurements/v1.8.0-item1.md`).
- **Item 2 browser node graph kinds:** `graph add` now accepts every core
  `NodeKind` except `plugin` (refused: plugin nodes need a `.wasm`/`.wat` file
  on disk): tile, operation, erosion, thermal, process, mask generator, mask
  operation, mask, scalar and output, with the existing generators; the Node
  graph panel exposes the same options. `.tses` round trip keeps digest
  `8c6a6e9d9d9aa33d`; 1024² evaluate 95.8 ms wall/core, 18 animation frames,
  32 ms longest main-thread gap, undo 4 -> 4 with one undo step and redo
  restored the height sum (`docs/measurements/v1.8.0-item2.md`).
- **Item 3 browser GPU erosion:** plain evidence: this VM has no hardware GPU
  (SwiftShader only) and the single-thread wasm build has no GPU scatter path,
  so no GPU pass is shipped; desktop keeps its GPU path. CPU improvement:
  `percentile_high` uses `select_nth_unstable_by` instead of sorting each full
  map three times in `finish`, returning the same values. Browser probe
  512²/2048², 20,000 droplets: 2048² median wall 1976 -> 1843 ms, peak wasm
  197.8 MiB both; 512² wall did not show a stable gain under shared-VM load
  (`docs/measurements/v1.8.0-item3.md`).
- **Item 4 material layers:** `MaterialLayer.blend` (Normal, Multiply, Add,
  Screen, Overlay) uses core `color::BlendMode` and `bake_material_albedo`
  applies it; browser Material layers panel has blend selects and a Paint
  weight brush drag on terrain/map; project `.terrane` round trip keeps blend
  modes and weights. Parity digest fixture `822a220cc77cc4e9` equals the core
  fixture read by the Rust test; layer add `7a32b6fbbd07e24b`, project round
  trip `92ce8a914574a665` saved = reopened; 512² auto weights 34.0 ms, 15
  animation frames, 23 ms longest gap (`docs/measurements/v1.8.0-item4.md`).
- **Item 5 export set:** wasm `tw_export_set` writes one stored ZIP with
  `height.png` (gray16), `normal.png` (RGB8), `ao.png` (gray8 horizon AO),
  `splat.png` or `mask-<name>.png`, and `manifest.json`
  (`format: terrane-texture-set`, grid, worldSizeM, heightScaleM, every file's
  name/format/bytes/units). Browser Export panel button downloads
  `terrane-texture-set-<w>x<h>.zip`; single-file exports unchanged. CI 256²
  example: 340,696 bytes ZIP; height.png 113,793, normal.png 175,082, ao.png
  47,672, splat.png 2,709 bytes (`docs/measurements/v1.8.0-item5.md`).
- **Item 6 measurement filenames debt:** round-3 records renamed from
  `v1.7.2-item{1..6}.md` to `v1.8.0-round3-item{1..6}.md` (v1.7.2 was not a
  release; they ship in v1.8.0) with measured numbers unchanged and references
  updated (`docs/measurements/v1.8.0-item6.md`).
- **Item 7 docs and release:** README, `web/README.md`, ROADMAP, CHANGELOG,
  `docs/DESIGN_AUDIT.md` and `docs/measurements/v1.8.0-item{1..7}.md`; tag
  `v1.8.0` with short release notes `docs/releases/v1.8.0.md`.

### Added (2027-01-01, round 3, shipped in v1.8.0)


- **Item 1 triage:** 0 open issues, 0 open PRs at round start; bot review
  comments on round-3 PRs answered; the existing 2048² section of
  `check-web.mjs` flaked on the 2-vCPU local VM only and passed in CI with
  thresholds unchanged (`docs/measurements/v1.8.0-round3-item1.md`).
- **Item 2 desktop design debt (already shipped):** S2 panels and non-ASCII
  atlas shipped in v1.4.0, PR #5; evidence is in `docs/DESIGN_AUDIT.md`,
  `assets/panel-*.png` and `crates/terrane-app/src/font.rs`
  (`docs/measurements/v1.8.0-round3-item2.md`).
- **Item 3 browser node graph:** `tw_graph` wraps the shared core `NodeGraph`
  with status/list/add/remove/connect/disconnect/evaluate/reset, validation
  refusals, undo per edit, `.terrane`/`.tses` persistence and evaluation
  through `NodeGraph::run_with_context` with project masks, rivers and roads.
  Editable left Node graph panel and right-column SVG drawn from the real
  graph (`docs/measurements/v1.8.0-round3-item3.md`).
- **Item 4 material layers:** `tw_materials` wraps core `MaterialLayer` and
  `auto_weights` (status/auto/add/remove/move/mute/update/preview), one undo
  step per edit, project/session round trip, Material layers panel and map
  preview; committed `material-fixture.json` read by both the Rust test and
  check-web with digest `d312454dfbd6c791`; measured 512² auto weights 92.5 ms,
  18 animation frames, 43.7 ms longest gap (`docs/measurements/v1.8.0-round3-item4.md`).
- **Item 5 interchange part two:** RAW32 height export, 32-bit TIFF and
  GeoTIFF export buttons, single-file glTF/GLB import through core
  `parse_gltf`/`parse_glb`, committed `triangle.gltf`, `triangle.glb`,
  `external-buffer.gltf` and `bad.gltf` fixtures with clear refusals; OBJ and
  STL unchanged; CI fixture checks pass (`docs/measurements/v1.8.0-round3-item5.md`).
- **Item 6 native desktop dialogs (already shipped):** `rfd` OS dialog path in
  `crates/terrane-app/src/dialog.rs`, browser file inputs unchanged; recorded
  what could and could not be driven (`docs/measurements/v1.8.0-round3-item6.md`).
- **Item 7 docs batch:** README, `web/README.md`, DESIGN_AUDIT, ROADMAP,
  CHANGELOG and `docs/measurements/v1.8.0-round3-item{1..6}.md`.

### Added (2026-12-31, v1.7.1 round)

- **Item 1 triage:** 0 open issues and 0 open PRs at round start; v1.7.0 PR
  comments were bot-only with no human question; new PR bot review comments
  (Codex failed/usage limit, CodeRabbit no automatic review) answered; main CI
  run 52925839608 failed once at the known 2-vCPU/SwiftShader 512² `waitStats`
  timeout and passed on rerun without changing thresholds
  (`docs/measurements/v1.7.1-item1.md`).
- **Item 2 swapped (already shipped):** desktop design debt shipped in v1.4.0
  (PR #5), so item 2 was swapped for browser stratification hardness: wasm
  `begin_erode` accepts `strata {layers, seed}`, builds core `strata_hardness`
  and passes it to `erode_thermal_masked` with the mask, refuses strata
  without thermal and bad layer counts, reports `usedHardness` and `strata`;
  Erosion panel toggle, layers and seed controls; wasm unit test and browser
  checks (`docs/measurements/v1.7.1-item2.md`).
- **Item 3 browser mesh objects and CSG:** wasm `tw_objects` wraps core
  `csg_terrain_heightfield` and `csg_mesh_objects`; Objects and CSG panel for
  boxes, cylinders and cones, terrain union/subtract/intersect and mesh CSG
  into embedded objects, one undo step each, `.terrane`/`.tses` persistence,
  measured at 512² and 1024² off the main thread
  (`docs/measurements/v1.7.1-item3.md`).
- **Item 4 browser pad editing:** `tw_paths` `setPads`/`addPad`/`updatePad`/
  `removePad` using core flatten and `project_protect_mask`; map overlay click
  add/drag move/panel edit/remove/undo, `.terrane` and `.tses` round trip
  (`docs/measurements/v1.7.1-item4.md`).
- **Item 5 raster and mesh interchange:** core
  `raster_bytes_with_georef`, wasm TIFF16/GeoTIFF16/32-bit export,
  `tw_import_mesh` through core `parse_obj`/`parse_stl`, committed fixtures
  `cube.obj`, `tetra.stl`, `pyramid-ascii.stl`, clear refusals
  (`docs/measurements/v1.7.1-item5.md`).
- **Item 6 preview deployment channel:** separate `Preview build` workflow,
  not-stable page with link to the stable app, artifact
  `terrane-preview-<run_id>`; workflow_dispatch run 53077351380 success on
  2027-01-01, artifact `terrane-preview-53077351380` (857,064 bytes); live
  Pages build verified HTTP 200 at commit `2f834ac`, 2,156,999 wasm bytes;
  `pages.yml` untouched (`docs/measurements/v1.7.1-item6.md`).
- **Item 7 docs:** README, `web/README.md`, ROADMAP, CHANGELOG,
  `docs/DESIGN_AUDIT.md` and `docs/measurements/v1.7.1-item{1..6}.md`;
  before/after desktop panel captures committed under `assets/`.
- **Desktop design debt closure:** panels and non-ASCII atlas shipped in
  v1.4.0 (PR #5); this round commits the before/after panel captures under
  `assets/` and records them in `docs/DESIGN_AUDIT.md` (PR #42).

### Closed (2027-01-01, v1.7.1 round 2)

- Merged green PRs with squash and deleted branches: #37 pads (`2f834ac`),
  #41 interchange (`f762d70`; replaced closed #40), #42 desktop panel captures
  under `assets/` (`b9bc4ff`), #38 strata (`b426a74`). #39 docs is this batch.
- Triage: no open issues, no inline review findings and no human question;
  bot comments answered. Web check fixes were check-only (zero-mask undo
  expectation, case-insensitive export heading) with thresholds unchanged.
- Fresh preview run 53077351380 success, artifact
  `terrane-preview-53077351380` 857,064 bytes; live
  <https://opencodepers.github.io/terrane/build.json> verified HTTP 200 at
  the final main commit `b426a74`, 2,215,580 wasm bytes, sha256
  `f63c25aa…7d09`, built 2027-01-01T03:03:54.180Z (earlier checks: `f762d70`
  2,206,755 bytes; `2f834ac` 2,156,999 bytes).
- `README.md` and `web/README.md` limits updated: browser pads, mesh
  objects/CSG, strata hardness and interchange are present; native dialogs and
  CSG are no longer listed as missing.

### Fixed (2026-12-31, v1.7.1 round)

- `check-web.mjs`: objects and pads checks read rendered section headings
  case-sensitively while CSS renders them uppercase, and the pads check read
  the panel before the pads re-render; checks now wait and match
  case-insensitively. Objects checks split the pre-object add controls from the
  post-object CSG controls and use the structured `lastReport`/`lastMeshReport`.
  No product threshold changed.

### Added (2026-12-31, v1.7.0 round)

- **Item 1 triage:** 0 open issues; 88 comments since 2026-12-21 read (86 bot
  status/limit notices, 2 owner CI watch notes on closed PRs #23/#24); no
  unanswered human question, nothing closed or kept, no new issue
  (`docs/measurements/v1.7.0-item1.md`).
- **Item 2 swapped (already shipped):** the desktop design-audit panels and
  non-ASCII text atlas shipped in v1.4.0 (PR #5), so item 2 was swapped for
  ROADMAP line 324 (browser extended erosion processes): wasm `tw_process` /
  `apply_process` runs `terrane_core::erosion_extra::ProcessParams::apply_masked`
  for fluvial, coastal, wind, glacial, snow and debris with the same mask layer
  and protect mask (one undo step, report in `stats.erosion.process`), Erosion
  panel "Extended processes" section, 7 browser checks; measured on 256² alpine
  (`docs/measurements/v1.7.0-item2.md`).
- **Item 3 browser interchange:** TIFF (16-bit uint, 32-bit float), GeoTIFF
  (GeoKeys detected) and RAW (raw16/raw32 with width/height) import plus EXR
  fixture read-back through `terrane_core::interchange`
  (`tw_import_heightmap_ex`), glTF/GLB scene export through
  `terrane_core::gltf::export_scene_bytes` (`tw_export_scene`), clear refusals
  for compressed/tiled/colour TIFF and compressed EXR, committed real fixtures
  in `web/checks/fixtures/` (`height-64.exr32.exr`, `height-64.tiff16.tiff`,
  `height-64.geotiff32.tif`, `height-64.raw16.raw`, `height-64.raw32.raw`,
  `compressed-lzw.tiff`), 8 new browser checks
  (`docs/measurements/v1.7.0-item3.md`).
- **Item 4 browser library:** additive `library` object (slot name, folder,
  tags) in the `.tses` version 3 header, validated by the core; Import session
  restores name/folder/tags, recreating a missing folder; browser-local note in
  the UI; 3 new browser checks including reload
  (`docs/measurements/v1.7.0-item4.md`).
- **Item 5 erosion depth:** mask layers and protect masks from the desktop graph
  in the browser through `project_protect_mask` + `combine_with_mask` and
  `HydraulicErosion` / `erode_thermal_masked` masks, `protect` mask generator in
  the Masks panel, mask picker and Protect switch in the Erosion panel, 9 new
  browser checks, measured cost per mask at 1024² and 2048² with medians and
  min/max (`docs/measurements/v1.7.0-item5.md`).
- **Item 6 docs:** README, `web/README.md`, ROADMAP, CHANGELOG,
  `docs/DESIGN_AUDIT.md` and `docs/measurements/v1.7.0-item{1..6}.md`.

### Fixed (2026-12-31, v1.7.0 round)

- `check-web.mjs`: the item 4 library checks compared the imported `.tses`
  terrain with a fixed 128² sum instead of the exported slot, and expected a
  transient "Loaded slot" message; both now use the exported slot snapshot and
  the final "Opened slot" message. Two CI reruns failed on pre-existing browser
  timing checks before this fix (rerun log recorded in
  `docs/measurements/v1.7.0-item6.md`).

### Fixed

- **Web 3D viewport went black after a window resize (post-1.6.0 fix, PR #28):**
  loading Terrane Web near 1000 px wide and widening the window to 1440×900
  made the viewport black while the status line still showed the terrain
  (for example "Generated 256x256 (65,536 cells) ... mesh 65,536 cells, mean
  0.473"); Generate or a camera move brought the terrain back, the resize
  itself did not. `resizeCanvas()` reassigned `canvas.width`/`height` (which
  clears the WebGL drawing buffer) and set the viewport, but the
  `ResizeObserver` and `window` resize handlers never called `draw()`. The
  resize path now uses `fitCanvas()` (buffer = wrapper CSS size × clamped
  device pixel ratio, 1–2) and draws one frame when the size changes;
  `draw()` calls `fitCanvas()` directly so it cannot recurse. The canvas
  wrapper backdrop changed from `--s2-gray-1000` (white in dark mode, which
  showed a 1 px light line through any compositor or rounding gap under the
  canvas) to static `--s2-black`, matching the dark viewport clear colour in
  both themes. A DOM probe at 1440×900 found no horizontal panel border or
  layout gap across the canvas at mid-height. `web/scripts/check-web.mjs`
  loads at 1000×800 at 1x and 2x device pixel ratio, resizes to 1440×900,
  waits two animation frames, and asserts the canvas buffer matches the new
  layout, the draw counter increments, and a no-draw readback of the current
  buffer is non-blank. Desktop and Rust core are unchanged.

## [1.6.0] and [1.6.0-web] - 2026-12-30

**v1.6.0 release:** desktop, crates and web share version 1.6.0 and core
1.6.0. Erode simulation brush with shared undo and save path; baked mask/splat
height exports with dropped-layer reporting and memory guard; web slot cards
with mask/splat contents and visible large-grid save refusals; real-window
pixel comparison under a software rasterizer; Linux CI triggers narrowed to
code paths.

### Added (2026-12-30, v1.6.0)

- **Erosion brush (PR #22):** `terrane-core::brush` adds deterministic `erode`
  (aliases `erosion`, `simulate`, `simulation`): six passes in the brush
  footprint move material to the lowest neighbour, conserve total height,
  accumulate `maps.erosion` and `maps.deposition`, and initialize all four map
  planes so `.terrane` keeps the maps. Desktop toolbar Erode (key `E`), CLI and
  MCP brush tools, and a Terrain-view erosion brush in the web app; one drag is
  one undo step in the same history stack as path edits and saves through the
  shared `.terrane`/slot path. Browser checks assert height sum-of-squares
  change, undo/redo, shared stack with a river path edit, and save/reopen.
- **Baked height exports (PR #23):** CLI `--bake-layers`, MCP `bake_layers`,
  and web Export panel S2 switch "Bake mask and splat layers". EXR16/EXR32,
  TIFF16/TIFF32 and GeoTIFF16/GeoTIFF32 height exports add one `mask_<name>` or
  `splat_<material>` channel per layer and list them in `baked_layers`.
  Single-plane PNG16, PNG8, RAW16 and RAW32 drop masks/splats and list the
  dropped names in `dropped_layers` (and in the web status message). The web
  export prices the combined export against the 1,024 MiB resident plan and
  refuses before allocation with the breakdown when it would cross it.
  Documented in `docs/INTERCHANGE.md`.
- **Web save slots (PR #24):** folder/tag grouping stays; `session_plan` and
  persisted slot metadata now carry mask layers (name, cells, bytes) and splat
  materials/plane cells/bytes, and slot cards show them as S2 badges and meta
  text (old slot records show no layers). Mask and splat edits now schedule
  the same local save path as height edits. A 4096² local save refusal shows a
  persistent S2 `InlineAlert` in both the Local save and Project library
  panels with the resident-memory breakdown, not only the status line.
- **Real-window pixel check (PR #25):** the existing real-winit-window test
  at 1440×900 compares the rendered frame with the committed
  `window-1440x900-dark.png` under Xvfb with lavapipe/llvmpipe. `docs/PLATFORMS.md`
  states this uses a software rasterizer, not a GPU driver, and keeps the
  Windows format-only and untested platform list current. CI `push` and
  `pull_request` triggers now use a code-path allow-list so docs-only changes
  do not start CI.
- **Version alignment and release:** workspace crates and web `package.json` at
  1.6.0, web build and Pages `build.json` at 1.6.0 (core 1.6.0), release notes
  in `docs/releases/v1.6.0.md`, README/ROADMAP/PARITY/PLATFORMS/MEASUREMENTS/
  FORMAT/COMPATIBILITY/web README updated; `.terrane` stays envelope 7 and
  `.tses` stays version 3.

## [1.5.0] and [1.5.0-web] - 2026-12-29

**v1.5.0 release:** desktop and web share version 1.5.0 and core 1.5.0.
`.terrane` envelope 7 and `.tses` container version 3 persist browser masks
and splat maps; Terrain-view pointer path editing with snapping and drafts;
Windows desktop CI; Playwright WebKit evidence; local-VM winit notes.

### Added (2026-12-29, v1.5.0)

- Desktop real-window pixel baseline under Xvfb: `terrane-app --pixel-snapshot PATH` and `crates/terrane-app/tests/window_pixel.rs` compare one frame of the real winit window at 1440×900 with `crates/terrane-app/tests/golden/window-1440x900-dark.png` (tolerance compare; actual/golden/diff artifacts); CI job `Window pixel baseline (Xvfb)` with Xvfb + xkb-data and lavapipe software Vulkan; existing `--smoke` kept. Proven in CI; local VM cannot run winit under Xvfb.
- Web masks and splat maps: wasm `tw_mask`, `tw_splat`, `tw_export_splat` over terrane-core generators (slope, height, curvature, flow, wetness, noise, painted), ops (invert, blur, erode, dilate, levels, combine), painted dabs, splat weights per material and 8-bit PNG splat export; over-budget operations refused before allocation against the 1,024 MiB resident plan; new Masks and splat panel, workbench case and checks. Masks and splat are saved in `.terrane` envelope 7 and `.tses` version 3 since item 1 of v1.5.0 (below).
- Web rivers and roads: wasm `tw_paths` over `carve_rivers`/`carve_roads`, polyline editing on the viewport (click add, drag move, delete point/path), river and road parameters, carve as one undoable edit, carved-river and road masks, `.terrane` save/open round-trip of paths; new Rivers and roads panel, workbench case and checks.
- Web project library: folders and tags over named IndexedDB slots, search and filter by name and tag, rename, move between folders, delete inside a folder; old records load unfiled with no tags; 512 MiB per-slot budget unchanged; `web/src/library.js`, `web/scripts/check-library.mjs`, new Project library panel, workbench case and checks.
- Browser evidence: `web/scripts/check-firefox.mjs` runs Playwright Firefox with its own report `web/checks/firefox.json` and screenshots; CI step in the web job headed under Xvfb with software GL and a separate `firefox-checks` artifact. CI result: Firefox 162.0.1, 15/15 checks, llvmpipe software GL. Status dialog untested list names hardware GPU, Safari, iOS and a physical phone.
- Docs: README, `web/README.md`, ROADMAP, CHANGELOG, MEASUREMENTS, SPECTRUM2, DESIGN_AUDIT, `docs/releases/web-1.3.0-web.14.md`, `docs/releases/v1.4.0.md` post-tag note.


- **Mask and splat persistence (v1.5.0):** browser mask layers and splat weights moved into the shared `Project`; `.terrane` envelope bumped 6 → 7 (schema v2 unchanged), `.tses` container bumped 2 → 3; old envelope 1–6 files and old `.tses` v1/v2 files still open and migrate; header pre-check keeps the 1 GiB budget guard before any allocation on load; mask/splat `.terrane` and `.tses` round-trip tests in core, wasm and browser checks; path edits snapshot for undo; session planning counts mask/splat bytes and refuses a 4096² local slot save with masks before encoding inside the 1,024 MiB memory budget.
- **Terrain-view pointer paths (v1.5.0):** rivers and roads add/move/delete points with the real pointer on the Terrain view, S2 switch snapping to the 1/64 grid, fewer-than-2-point drafts stay client-only with Carve disabled, point edits are undoable; real Chromium check on the Terrain view asserts carved heights, undo, carved mask and `.terrane` save/reopen paths; workbench paths specimen refreshed.
- **Version alignment and release (v1.5.0):** desktop and crates at 1.5.0, web build and Pages version 1.5.0, core 1.5.0; release notes for every item since v1.4.0 in `docs/releases/v1.5.0.md`; tag `v1.5.0`.
- **Windows desktop CI (v1.5.0):** `windows-latest` job builds the desktop binaries, runs CPU desktop tests, validates the window snapshot PNG format (`crates/terrane-app/tests/pixel_snapshot_format.rs`) and runs `--version` checks; `docs/PLATFORMS.md` names the untested platform cases (macOS, iOS, a real phone, hardware GPU, Windows GUI interaction); CI triggers ignore docs-only changes.
- **WebKit evidence and local-VM notes (v1.5.0):** `web/scripts/check-webkit.mjs` runs Playwright WebKit beside Chromium and Firefox and records `web/checks/webkit.json`; on CI it launched WebKit 27.2 on Linux (not Safari) with WebGL 2 and passed 12/12 checks; if WebKit cannot start or has no WebGL it writes a named untested case instead of a pass. `docs/LOCAL_DEVELOPMENT.md` records the exact local-VM winit/Xvfb failure and the CI substitute.

- Added root `design.md` for the Spectrum 2 visual standard and expanded root `AGENTS.md` into the full engineering contract for terrain correctness, desktop/browser parity, testing, data/security, reliability, performance, accessibility and visual QA.

All notable changes to Terrane are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and
Terrane uses [Semantic Versioning](https://semver.org/).

## [1.4.0] and [1.3.0-web.13] - 2026-12-29

**Interface and export turn:** heightfield export and import in real formats,
a larger grid ceiling with measured numbers, desktop panels on the shared
primitives, non-ASCII UI glyphs, density-aware web node truncation.

### Added

- 16-bit PNG and OpenEXR export of the heightfield and erosion (and the other
  scalar maps) through `terrane-core`: `maps::encode_gray16_be_png`,
  `interchange::raster_bytes` (in-memory EXR/TIFF, used by wasm), existing
  `--format png16|exr16 --map height|erosion` CLI and MCP flags verified with
  new tests. Desktop Map viewer gains `EXR` (and existing `PNG16`) with a
  `DialogKind::ExportMapExr` file dialog entry; web gains Height/Erosion/Map
  16-bit PNG and EXR download buttons through wasm `tw_export_raster`.
- Heightfield import: `interchange::import_heightfield` /
  `import_heightfield_bytes` read 16-bit or 8-bit grayscale PNG and our
  uncompressed scanline EXR (half or float). CLI `terrane heightmap-import`,
  desktop Map viewer `Import` dialog entry (`DialogKind::ImportHeight`), web
  Generate panel "Import heightmap (PNG16 / EXR)" through wasm
  `tw_import_heightmap`. Round-trip tests in core, CLI, desktop editor and
  wasm.
- Larger grid ceiling on web: 4096x4096 with 1 undo step (plan 896 MiB plus the
  resident last-export buffer against the 1,024 MiB ceiling; 8192x8192 refused
  at 3,200 MiB). Import, session and project loads are guarded against the
  resident last-export buffer. `docs/MEASUREMENTS.md` records peak RSS and wasm
  memory per grid size from this machine.
- Desktop font atlas: middle dot, multiplication sign, em/en dash, ellipsis,
  arrows, bullet, degree, quotes, math marks and more from the embedded Source
  Sans 3; characters truly missing show a hollow-box placeholder instead of
  "?". Test walks every string literal in the desktop UI sources and fails on
  a character without a glyph.
- Shared desktop primitives: `sidebar_frame`, `floating_frame`, `list_item`,
  `thumb_card`, `empty_state`, `field_label`, `path_dialog`; workbench
  "Panels and dialogs" specimen; goldens `panel-{materials,map,objects,mask,
  export-dialog}-dark` (11 goldens total).
- `--modal NAME` snapshot/window flag to open export/import dialogs for
  screenshots.

### Changed

- Desktop Materials, Objects, Map viewer, Masks/Colour panels and the
  path/export dialogs now draw from the shared primitives with metrics from
  the token tiers only; old overlapping material rows, hand-drawn headers and
  abbreviated stats are fixed (see `docs/DESIGN_AUDIT.md`).
- Web graph nodes read density-aware type sizes and spacing from the tokens
  and use the desktop node-card geometry (156x52, title/id/sub budgets), so
  the same node text truncates at the same character count as desktop.

### Verified / not verified

- PNG16 read back with the `png` crate (independent decoder) in core, CLI,
  desktop and wasm tests. EXR is our uncompressed half-float scanline writer;
  there is no independent OpenEXR decoder on this machine, so EXR files are
  verified by a test-side parser of that layout and by magic bytes. EXR16 is
  half float, so it suits normalised heights (0..1); TIFF/GeoTIFF are not
  exposed in the browser.

## [1.3.2] and [1.3.0-web.12] - 2026-12-28

**Design system turn:** token tiers, shared primitives, workbench on both
surfaces, image snapshot tests. No new roadmap features.

### Added

- Token tiers in `tools/spectrum2/generate.mjs` (still pinned
  `@adobe/spectrum-tokens` 15.9.1, motion from `@react-spectrum/s2` 1.9.0):
  **Tier 2** 47 semantic colour roles, 36 sizes (comfortable and compact) and
  2 plain line-heights; **Tier 3** 79 component tokens. Emitted as `--t2-*`,
  `--t3-*`, `[data-density="compact"]`, `prefers-reduced-motion: reduce`
  zeroing of duration tokens, and Rust `T2_*`/`T3_*` constants with
  `TIER2_COLOUR_COUNT`, `TIER2_SIZE_COUNT`, `TIER3_COUNT`.
- Shared primitives by name on web (`web/src/s2.css`) and desktop
  (`crates/terrane-app/src/primitives.rs`): button, icon button, tabs,
  segmented control, slider (with value/number field), number field, text
  field, picker, combobox, switch, checkbox, tooltip, section, disclosure,
  split pane, table, badge, toast, dialog, scrollable list (layer card),
  status bar, toolbar, panel header, node card, project block. Each measures
  its text, reserves label rows, truncates with a tooltip and uses token
  spacing/sizes only.
- Workbench: desktop `terrane-app --workbench OUT.png [--theme dark|light]
  [--density comfortable|compact]` (1440×1140); web `web/workbench.html` with
  four panes and `web/src/workbench.js` + `workbench.css`.
- Desktop image snapshot tests `crates/terrane-app/tests/workbench_snapshot.rs`
  with six goldens in `crates/terrane-app/tests/golden/` (workbench dark/light
  × comfortable/compact, app dark/light 1440×900) rendered through the real
  offscreen wgpu path; CI adds a "Desktop layout snapshot goldens" step that
  requires a Vulkan adapter.
- `web/scripts/check-spectrum2.mjs` adds checks for Tier 2/3 tokens in both
  outputs, no hard-coded colour in desktop UI sources, primitive token use,
  workbench coverage of all 24 primitives and states on both platforms, and
  golden presence.
- `docs/measurements/workbench-*.png`, `workbench-web-*.png`, refreshed app,
  gallery and before/after images.
- Audit gate rule in `AGENTS.md` and `docs/ROADMAP.md`.

### Changed

- **Desktop:** top bar uses the button primitive (pill, measured label,
  icon-only compact mode with tooltips) and the project block primitive;
  graph panel header, node cards, node rows and port offsets, legend strip,
  sliders and hit rows come from primitives; nodes clamp inside the graph
  canvas. New `--workbench` and `--density` arguments.
- **Web:** graph nodes use measured truncation in reserved rows with a
  `<title>` tooltip and `s2-NodeCard`; top bar/status bar/panels use
  `s2-Toolbar`, `s2-StatusBar`, `s2-PanelHeader`; density toggle button
  (`terrane-web-density`, `data-density`); status copy fix; mobile hint wrap
  and placement above the floating bar; banner link hit height; gallery
  Switch/Checkbox label rows; workbench link in the status dialog.
- `docs/DESIGN_AUDIT.md`, `docs/SPECTRUM2.md`, `README.md`, `docs/ROADMAP.md`
  updated; versions 1.3.2 and web 1.3.0-web.12.

### Still open

- Old desktop panels (materials, objects, maps, export dialogs) still use the
  original immediate-mode drawing on S2 tokens; desktop text atlas is
  ASCII-only; no hardware GPU/Mac/real phones.

## [1.3.1] and [1.3.0-web.11] - 2026-12-28

**Adobe Spectrum 2 rebuild (design turn)** on desktop and web, with a full
visual design audit.

### Added

- `tools/spectrum2/generate.mjs`: committed generator reading pinned
  `@adobe/spectrum-tokens` **15.9.1** (Apache-2.0) and motion values from
  `@react-spectrum/s2` 1.9.0; writes `web/src/spectrum-tokens.css` and
  `crates/terrane-app/src/spectrum_tokens.rs` (2736 tokens: 707 colour ×2,
  977 scale ×2, 1040 plain, 5 easings, 7 durations). `--check` fails when
  either file is stale. Lines are emitted rustfmt-stable.
- `web/src/s2.css`: S2 components (Button, ActionButton, Slider, NumberField,
  TextField, SearchField, Picker, Tabs, Switch, Checkbox, Tooltip, Card,
  Section, InlineAlert, StatusLight, Toast, Dialog, CloseButton, Link,
  Divider, scrollbar, focus ring), token-only values.
- `web/gallery.html`: S2 proof gallery, dark and light side by side.
- `web/scripts/check-spectrum2.mjs`: fails on stale tokens, hard-coded
  colour/font size/spacing/radius/outline outside the token file, unresolved
  `var(--s2-*)`, interactive controls without an S2 class, wrong font order or
  missing OFL files. CI adds a `spectrum2` job; `ci.yml` has concurrency
  cancel-in-progress.
- `docs/SPECTRUM2.md`, `docs/DESIGN_AUDIT.md`, `docs/measurements/` before and
  after images (1440 and 390, dark and light), gallery images, release notes
  `docs/releases/v1.3.1.md` and `docs/releases/web-1.3.0-web.11.md`.

### Changed

- **Web:** Primer CSS removed; the mockup layout replaces the old toolbar and
  rail (top toolbar tools, left column with filter/layer cards/parameters/two-
  column action grid, centre viewport with floating bar and hint, right node
  graph panel, thin status bar); mobile stacks and scrolls. Fonts: Adobe Clean
  → Source Sans 3 → Inter, the free two self-hosted with OFL files.
- **Desktop:** `theme.rs` rewritten on the generated S2 tokens (Primer colours,
  radii and fonts removed; S2 roles, radii 4/8/10, type 12/14/18/20, Source
  Sans 3 embedded); `layout()` uses mockup proportions (20/50/30, 48px top
  bar). New Rust tests: `spectrum2_roles_match_tokens_in_both_themes`,
  `spacing_radius_and_type_follow_spectrum2_scale`,
  `spectrum2_layout_matches_mockup_proportions`. Versions 1.3.0 → **1.3.1**
  (web package 1.3.0-web.10 → **1.3.0-web.11**); `terrane-core` reports
  1.3.1 from the same workspace bump.
- **Sizes:** local release wasm **1,400,723 bytes** (1,367.9 KB), SHA-256
  `7f08d75185d5ab1d9c44080ddfc10a4844d4606bd8c2b5fadd250b5c40fd8ee2`; live
  Pages wasm **1,399,483 bytes** (1,366.7 KB), SHA-256
  `8cb756e7a72997984dfed550a9fa64ff6ebb51a3277b1fccfb0fa3bd96273d9b`
  (the Pages toolchain builds a slightly smaller wasm than the local release
  build; `https://opencodepers.github.io/terrane/build.json` records version
  1.3.0-web.11, core 1.3.1, commit 173a2e6).

### Known gaps (stated in docs/SPECTRUM2.md, docs/DESIGN_AUDIT.md)

- Desktop widgets still use the original hand-drawn geometry with S2 tokens;
  they are not yet rebuilt to S2 component specs, and the desktop top bar
  keeps its file-info block instead of the mockup project block.
- Desktop snapshots and README desktop screenshots were not re-captured (no
  Vulkan/GL runtime on the build VM); egui_kittest is not applicable to the
  winit + wgpu app, so Rust unit tests guard layout and tokens.
- No hardware GPU, no Mac, no real phones.

## [1.3.0-web.10] - 2026-12-26

**Terrane Web: deliberate worker recycle after large session operations** at
<https://opencodepers.github.io/terrane/> (tag `web-v1.3.0-web.10`).
`terrane-core` stays 1.3.0; the `.tses` version 2 format and the wasm are
unchanged. The 512 MiB per-slot budget, the pre-flight refusals, the 1,024 MiB
grid budget and the closed 4096²/8192² limits are unchanged.

### Changed

- **Worker recycle:** when a large session operation (export session or
  import session) finishes and the engine is idle, the page drops the Web
  Worker, starts a new one (fresh wasm linear memory) and re-imports the
  current terrain and undo/redo stacks through the same part-based path as
  `.tses` import (`tw_session_plan` / `tw_session_part` / `sessionStagePart` /
  `sessionCommit`). After an export the parts already fetched for the file
  are reused, so no snapshot is encoded twice; after an import the old worker
  encodes the parts again. Undo/redo counts, the current slot record and the
  page state survive; a pending autosave is flushed first. The page now
  reports the whole-session peak and the current worker's peak separately and
  shows the recycle count in the Wasm memory line. The status dialog names
  the recycle.
- **Quoted numbers:** the **import figure** stays the fresh-worker peak,
  **579.6 MiB (607,715,328 bytes)**. The **honest same-session figure** is the
  recycled worker's import peak, **996.3 MiB (1,044,709,376 bytes)** (import
  then recycle then import). Recycling does **not** lower the import peak: the
  live 514.7 MiB session stays resident while the incoming 419 MiB session is
  staged. It lowers idle memory afterwards: after an export 594.8 → 514.7 MiB
  (80.1 MiB), after an import 996.3 → 514.7 MiB (481.6 MiB), at a cost of
  about 1.8–3.5 s per 2048² large operation.
- **Plainly about cost:** the import recycle is worth its cost when more work
  follows in the same tab (it returns 481.6 MiB of headroom); the export
  recycle returns only 80.1 MiB for 1.8–3.2 s and is marginal; if the tab is
  closed right after the operation, the recycle is not worth its cost at all.
  It is kept after both operations because one deterministic rule covers both,
  and it never changes the terrain, undo/redo, slot records or the quoted
  import figure.
- **Checks:** browser check **72/72**. The 2048² `.tses` block now checks all
  four cases: worker recycles after export (new worker, terrain sum
  2,063,462.79, 4 undo / 0 redo, slot record 419,431,640 bytes unchanged,
  memory 594.8 → 514.7 MiB); export then import on the recycled worker;
  worker recycles after import (996.3 → 514.7 MiB, 4 undo kept); import then
  recycle then import (honest same-session 996.3 MiB figure); fresh-worker
  import remains the quoted import figure (579.6 MiB).
- **Sizes:** local release wasm **1,270,518 bytes** (1,241 KB), SHA-256
  `b71986451903d460b915856162d922e137df72fedafb3f5abbef36fcd38be645`
  (unchanged, no Rust change). Live Pages build: 1,399,483 bytes, SHA-256
  `5f4c081af3db3be59dfd0c2bf67156d594141722a462c640bc9f92237a28f415` (CI
  Pages toolchain builds a larger wasm than the local release build).

### Measured in the check (1.3.0-web.10)

All peak wasm figures are the high-water mark of
`WebAssembly.Memory.buffer.byteLength`, sampled after every worker call in
headless Chromium with SwiftShader (software GL). The VM was under parallel
load during this run, so wall times are higher than on an idle VM; an earlier
run in this release measured export recycle 1,776.5 ms and import recycle
1,887.9 ms for the same memory drops.

- **2048² `.tses` export:** 419,431,822 bytes (header 170 bytes +
  83,886,328 current + 4 × 83,886,328 undo parts, 0 dropped); export
  8,569 ms wall (page worker encode 1,089 ms); peak **594.8 MiB
  (623,640,576 bytes)**.
- **Export recycle:** 3,186.6 ms (parts reused, stage+commit 3,183 ms);
  worker memory **594.8 → 514.7 MiB (623,640,576 → 539,688,960 bytes)**;
  terrain sum 2,063,462.79 unchanged, 4 undo / 0 redo kept, slot record
  419,431,640 bytes unchanged.
- **2048² `.tses` import, fresh worker (quoted import figure):** new browser
  context, new worker, empty IndexedDB; restored 2048×2048 with 4 undo / 0
  redo, height sum 2,063,462.79; 5,920 ms wall (page staging 2,521 ms); stored
  419,431,640 bytes; peak **579.6 MiB (607,715,328 bytes)**.
- **2048² `.tses` import, export then import on the recycled worker:** restored
  4 undo / 0 redo, height sum 2,063,462.79 (before import 2,052,268.49);
  5,473 ms wall (page staging 2,816 ms); stored 419,431,640 bytes; worker peak
  **996.3 MiB (1,044,709,376 bytes)**. Import recycle: 3,501.2 ms (encode
  970.2 ms, stage 2,530.2 ms), **996.3 → 514.7 MiB**.
- **2048² `.tses` import then recycle then import (honest same-session
  figure):** second import 2,498 ms, worker peak **996.3 MiB
  (1,044,709,376 bytes)**; following recycle 3,065.2 ms (encode 1,049.7 ms,
  stage 2,015.0 ms) to 514.7 MiB; 4 undo / 0 redo, height sum 2,063,462.79.
- **2048² stored-slot memory test:** peak **610.8 MiB (640,483,328 bytes)**
  with current + 4 map-bearing undo snapshots; stored 419,431,640 bytes =
  83,886,328 current + 4 × 83,886,328 undo, 0 dropped; encode 1,460 ms,
  IndexedDB writes 7,780.6 ms, reload restored 4 undo in 2,001.7 ms; JS heap
  checkpoint sample 136.7 MiB (not a tracked peak).
- **256² `.tses`:** export 524,846 bytes (header 134 bytes + 262,350 current +
  262,350 undo); import 524,700 bytes stored, 1 undo; old version 1
  single-blob copy (524,846 bytes) imported in 117 ms; bad and truncated files
  refused with the terrain intact.
- **512² worker run, same settings:** 1,952.6 ms wall, 41 progress updates,
  115 animation frames, 157 ms longest main-thread gap; one blocking worker
  call 1,119.2 ms (VM under parallel load; earlier idle-VM run 625 ms wall,
  43 frames, 66 ms gap). Erosion code is unchanged since 1.3.0-web.4.
  **No thread speedup is claimed. Worker result: the freeze is gone, wall time
  unchanged.**
- **Rust:** no Rust changed in this release; `cargo fmt --check` passes.

## [1.3.0-web.9] - 2026-12-26

**Terrane Web: fresh-worker import is the quoted `.tses` import figure** at
<https://opencodepers.github.io/terrane/> (tag `web-v1.3.0-web.9`).
`terrane-core` stays 1.3.0; the `.tses` version 2 format and the wasm are
unchanged. The 512 MiB per-slot budget, the pre-flight refusals, the 1,024 MiB
grid budget and the closed 4096²/8192² limits are unchanged.

### Changed

- **Quoted import figure:** the docs now quote the **fresh-worker** `.tses`
  import peak as the import number, **579.6 MiB (607,715,328 bytes)** in this
  check run (was 579.6 MiB in 1.3.0-web.8). The same-worker
  export-then-import stress case stays recorded as **996.3 MiB
  (1,044,709,376 bytes)**, 27.7 MiB under the 1,024 MiB grid budget, and is
  labelled as a stress case, not the quoted import number.
- **Which number a user sees:** the page creates its Web Worker once per page
  load (`const enginePromise = createEngine()` in `web/src/app.js`) and does
  not recycle it. A user who opens or reloads the page and then imports a
  `.tses` file gets a fresh worker and sees the fresh-worker figure; a user
  who exports and then imports that file in the same tab without reloading
  reuses the worker that ran the export and held the old session, and can
  reach the same-worker figure. The two differ because wasm linear memory
  never shrinks: the same worker keeps the high-water mark left by the export
  and the old session, while a fresh worker starts empty.
- **Checks:** browser check **69/69**. One check line added: the fresh-worker
  import is the quoted `.tses` import figure, below the same-worker
  export-then-import stress case and inside the 1,024 MiB budget. The
  same-worker check text now labels it the export-then-import stress case.
- **Sizes:** local release wasm **1,270,518 bytes** (1,241 KB), SHA-256
  `b71986451903d460b915856162d922e137df72fedafb3f5abbef36fcd38be645`
  (unchanged, no Rust change). Live Pages build: 1,399,483 bytes, SHA-256
  `5f4c081af3db3be59dfd0c2bf67156d594141722a462c640bc9f92237a28f415` (CI
  Pages toolchain builds a larger wasm than the local release build).

### Measured in the check (1.3.0-web.9)

All peak wasm figures are the high-water mark of
`WebAssembly.Memory.buffer.byteLength`, sampled after every worker call in
headless Chromium with SwiftShader (software GL).

- **2048² `.tses` export:** 419,431,822 bytes (header 170 bytes +
  83,886,328 current + 4 × 83,886,328 undo parts, 0 dropped); export
  5,851 ms wall (page worker encode 1,526 ms); peak **594.8 MiB
  (623,640,576 bytes)**.
- **2048² `.tses` import, fresh worker (quoted import figure):** new browser
  context, new worker, empty IndexedDB; restored 2048×2048 with 4 undo / 0
  redo, height sum 2,063,462.79 (saved 2,063,462.79); 13,024 ms wall (page
  staging 8,483 ms); stored 419,431,640 bytes; peak **579.6 MiB
  (607,715,328 bytes)**.
- **2048² `.tses` import, same worker that ran the export (stress case):**
  restored 4 undo / 0 redo, height sum 2,063,462.79 (before import
  2,052,268.49); 4,574 ms wall (page staging 1,863 ms); stored 419,431,640
  bytes; peak **996.3 MiB (1,044,709,376 bytes)**.
- **2048² stored-slot memory test:** peak **610.8 MiB (640,483,328 bytes)**
  with current + 4 map-bearing undo snapshots; stored 419,431,640 bytes =
  83,886,328 current + 4 × 83,886,328 undo, 0 dropped; encode 1,061.1 ms,
  IndexedDB writes 5,750.4 ms, reload restored 4 undo in 1,259 ms; JS heap
  checkpoint sample 233.4 MiB (not a tracked peak).
- **256² `.tses`:** export 524,846 bytes (header 134 bytes + 262,350 current +
  262,350 undo); import 524,700 bytes stored, 1 undo; old version 1
  single-blob copy (524,846 bytes) imported in 10 ms; bad and truncated files
  refused with the terrain intact.
- **Named slots:** 'Alpine ridge' 524,700 bytes, 'Island' 65,743 bytes; pick
  by name restored 'Alpine ridge' in 92.4 ms; new slot 4 'Alpine copy'
  524,700 bytes survived reload, deleting it switched to 'Alpine ridge';
  legacy v1 record migrated to 'Slot 1' (524,846 bytes).
- **Refusals:** over-budget export header (566,231,040 bytes) refused before
  encoding; over-budget import header (566,231,227 bytes) refused before any
  part was read; 4096×4096 refused by the memory plan (2,048 MiB > 1,024 MiB
  budget) before allocation, height sum unchanged; capped-heap 4096² refusal
  clean.
- **Worker, 512², same settings:** 802.2 ms worker wall, 41 progress updates,
  54 animation frames, 68.8 ms longest main-thread gap; one blocking worker
  call 824.4 ms. Erosion code is unchanged since 1.3.0-web.4, so the spread
  across runs is run-to-run variation. **No thread speedup is claimed. Worker
  result: the freeze is gone, wall time unchanged.**

## [1.3.0-web.8] - 2026-12-26

**Terrane Web: the `.tses` import peak is brought inside the 1,024 MiB grid
budget** at <https://opencodepers.github.io/terrane/> (tag `web-v1.3.0-web.8`).
`terrane-core` stays 1.3.0; the `.terrane` project format, the `.tses` version
2 part-based format, the 512 MiB per-slot budget and the closed 4096²/8192²
limits are unchanged.

### Changed

- **Every staged part is freed as it stages.** In `crates/terrane-web/src/lib.rs`:
  `tw_session_stage_begin` releases any `input`/`output` buffers left by an
  export or local save before staging starts; `tw_session_stage_target` and
  `tw_session_stage_part` take the input buffer (`std::mem::take`) so each
  part's encoded copy is dropped as soon as it is parsed; a staged snapshot
  releases its derived sediment map (`maps.sediment`) while it waits, and
  `tw_session_commit` swaps the old terrain and stacks out first, then rebuilds
  the sediment map from erosion/deposition/flow (same values, deterministic).
  `tw_session_part` drops the previous encoded part before encoding the next
  one, and `tw_session_load` takes its input instead of cloning it.
- **Page staging hands each part over and drops it.** `sessionStagePart` in
  `web/src/engine-client.js` transfers the snapshot buffer to the worker
  instead of cloning it; `stageRecord` and the version 2 import path in
  `web/src/app.js` release the page's reference to each part as soon as it is
  staged, so the page does not keep every part of a large session.
- **Checks:** browser check **68/68** (new check: 2048² `.tses` import into a
  fresh worker, new browser context with empty IndexedDB; the same-worker
  import check now also asserts the 1,024 MiB budget). `cargo test -p
  terrane-web` 6 tests (new test checks that staged parts drop the derived
  sediment map and that commit restores it exactly, and that the input copy is
  released). `cargo fmt --check` and `cargo clippy --locked -p terrane-web
  --all-targets --no-deps -- -D warnings` pass.

### Measured in the check (1.3.0-web.8)

- **2048×2048 `.tses` export:** current + four map-bearing undo snapshots
  exported as **419,431,822 bytes** = header 170 bytes + 83,886,328 current +
  4 × 83,886,328 undo parts (400.0 MiB; stored snapshot bytes 419,431,640),
  0 dropped. Export **3,873 ms** wall (page worker encode timing 1,296 ms);
  peak wasm linear memory after export **594.8 MiB (623,640,576 bytes)**.
- **2048×2048 `.tses` import, same worker that ran the export:** over a
  one-step-undone session (sum 2,052,268.49), staged part by part and restored
  2048×2048 with **4 undo / 0 redo**, maps and height sum 2,063,462.79; import
  + restore + resave **3,957 ms** wall (page staging timing 1,640 ms), stored
  back **419,431,640 bytes**. Peak wasm after import **996.3 MiB
  (1,044,709,376 bytes)**, inside the 1,024 MiB grid budget (was 1,044.5 MiB /
  1,095,237,632 bytes in 1.3.0-web.7; 27.7 MiB under the budget).
- **2048×2048 `.tses` import, fresh worker:** a new browser context (empty
  IndexedDB, new worker, new wasm memory) imported the same file, restored
  2048×2048 with 4 undo / 0 redo and the same height sum in **5,173 ms** wall
  (page staging timing 1,818 ms), stored 419,431,640 bytes, and peaked at
  **579.6 MiB (607,715,328 bytes)**.
- **2048×2048 stored-slot memory test, same procedure:** peak wasm **610.8 MiB
  (640,483,328 bytes)** with current + four map-bearing undo snapshots (675.1
  MiB in 1.3.0-web.6 and 1.3.0-web.7); stored 419,431,640 bytes (0 dropped);
  snapshot encode 1,326.1 ms, IndexedDB writes 4,872.4 ms, reload restored all
  four undo snapshots in 1,303.3 ms; JS heap checkpoint sample 350.1 MiB (not a
  tracked peak).
- **256² `.tses` and refusals:** export 524,846 bytes (header 134 bytes +
  262,350 current + 262,350 undo); old version 1 single-blob copy imported in
  60 ms; over-budget export header (566,231,040 bytes) refused before
  encoding; over-budget import header (566,231,227 bytes) refused before any
  part was read; bad and truncated files refused with the terrain intact;
  4096×4096 still refused by the memory plan before allocation.
- **Worker, 512×512, same settings:** 557.6 ms worker wall, 41 progress
  updates, 38 animation frames, 49.9 ms longest main-thread gap; one blocking
  worker call 529.5 ms. Erosion code is unchanged since 1.3.0-web.4, so the
  spread across runs is run-to-run variation. **No thread speedup is claimed.
  Worker result: the freeze is gone, wall time unchanged.**
- **Sizes:** local release wasm **1,270,518 bytes** (1,241 KB), SHA-256
  `b71986451903d460b915856162d922e137df72fedafb3f5abbef36fcd38be645`.
  Live Pages build: 1,399,483 bytes, SHA-256 `5f4c081af3db3be59dfd0c2bf67156d594141722a462c640bc9f92237a28f415` (CI Pages toolchain).

### Limits stated plainly

- 4096×4096 and 8192×8192 stay closed (1,024 MiB grid budget).
- The same-worker `.tses` import peak is 996.3 MiB, 27.7 MiB under the
  1,024 MiB budget in this check run; it is a measured high-water mark of
  `WebAssembly.Memory.buffer.byteLength`, not a hard cap.
- A version 2 `.tses` file must fit the 512 MiB per-slot budget as a whole and
  is refused before start if it does not.
- Full project library (folders/tags) and sync between browsers/devices are
  not in the browser build; named slots stay in one browser profile.
- Wasm threads are not set up (needs nightly `-Z build-std` + `rust-src` and
  COOP/COEP headers; GitHub Pages cannot send them).

## [1.3.0-web.7] - 2026-12-26

**Terrane Web: part-based `.tses` export/import (format version 2), so a
2048×2048 session with four map-bearing undo snapshots exports and imports
instead of being refused by the old 128 MiB single-blob cap** at
<https://opencodepers.github.io/terrane/> (tag `web-v1.3.0-web.7`).
`terrane-core` stays 1.3.0 and the `.terrane` project format is unchanged.

### Added

- **Part-based `.tses` format, version 2:** `TSES` magic + u32 version 2 +
  u32 header length + JSON header (grid, current/undo/redo part byte lengths,
  total bytes, 0 dropped, undo limit) + snapshot parts in order (current,
  undo[0..], redo[0..]). Parts are encoded one at a time with
  `tw_session_part` and written in the page as a Blob; no combined 400 MiB
  copy is built in the worker. New ABI `tw_session_container_header` builds
  the prefix and JSON header from the part byte lengths.
- **Same 512 MiB budget, priced before start:** export calls
  `tw_session_plan` first; a session priced over 512 MiB is refused before any
  snapshot is encoded ("session export refused: … above the 512 MiB .tses
  export budget"), nothing is downloaded, and `tw_session_container_header`
  enforces the same limit. Import checks the version 2 header first (magic,
  version, header, part lengths, trailing bytes, byte count, 0 dropped) and
  refuses an over-budget file before reading any part ("saved session needs …
  bytes, above the 512 MiB .tses export budget; nothing was loaded").
- **Version 1 single-blob files still read:** old `.tses` files and old stored
  records go through `tw_session_load` unchanged (128 MiB cap,
  `MAX_SESSION_BYTES`; `tw_session_save` still writes version 1 for legacy
  writers and tests). `decode_session` reads both versions.
- **Import is staged part by part:** for a version 2 file the page slices each
  snapshot from the file and stages it with `tw_session_stage_begin`/`target`/
  `part`; `tw_session_commit` swaps terrain and stacks only when every part
  validates. Staged stacks above the grid's undo limit are refused, not
  trimmed. Invalid, truncated, over-budget or corrupt files leave the terrain
  and slots untouched and release staged snapshots.
- **UI:** Export session downloads `terrane-session-slot<N>-<W>x<H>.tses` in
  version 2 and reports size, snapshot count and time. Import session accepts
  version 2 part-based files and old version 1 single-blob files, and reports
  which format was read. The Project panel and Status dialog say the new
  limits plainly.
- **Checks:** browser check **67/67**; `cargo test -p terrane-web` 5 tests
  (new test covers v2 round-trip, v1 still reading, budget/snapshot-limit
  refusal and corrupt containers). Browser additions: 2048² four-snapshot
  export/import, old v1 import, over-budget import refusal before start;
  256² export/import now use version 2 with a v1 copy for the old path.

### Measured in the check (1.3.0-web.7)

- **2048×2048 `.tses` export:** current + four map-bearing undo snapshots
  exported as **419,431,822 bytes** = header 170 bytes + 83,886,328 current +
  4 × 83,886,328 undo parts (400.0 MiB; stored snapshot bytes 419,431,640),
  0 dropped. Export **3,878 ms** wall (page worker encode timing 1,650 ms);
  peak wasm linear memory after export **723.3 MiB (758,382,592 bytes)**.
- **2048×2048 `.tses` import:** over a one-step-undone session (sum
  2,052,268.49), the file was staged part by part and restored 2048×2048 with
  **4 undo / 0 redo**, maps and the saved height sum 2,063,462.79; import +
  restore + resave **4,657 ms** wall (page staging timing 2,147 ms), stored
  back **419,431,640 bytes**. Peak wasm after import **1,044.5 MiB
  (1,095,237,632 bytes)** in the same worker that had already run the export
  and held the 2048² session; this is above the 1,024 MiB grid budget and is
  stated plainly (that budget is a plan check before grid allocation, not a
  hard wasm cap).
- **Refusals:** export header with 566,231,040 bytes priced → "session export
  refused: 566231040 bytes needed (current + 4 undo + 0 redo snapshots), above
  the 512 MiB .tses export budget"; import header listing 566,231,227 bytes →
  "Session import failed: saved session needs 566,231,227 bytes, above the
  512 MiB .tses export budget; nothing was loaded"; terrain stayed 256×256.
- **256² `.tses`:** export 524,846 bytes (header 134 bytes + 262,350 current +
  262,350 undo); import restored 256×256 with 1 undo (524,700 bytes stored);
  an old version 1 single-blob copy of the same session (524,846 bytes)
  imported through `tw_session_load` in 63 ms; bad and truncated files were
  refused with the terrain intact; legacy `current` v1 record migrated to
  'Slot 1' and restored.
- **2048² memory test, same procedure:** peak wasm 675.1 MiB (707,854,336
  bytes) with current + four map-bearing undo snapshots; stored 419,431,640
  bytes (0 dropped); snapshot encode 1,303.7 ms, IndexedDB writes 4,789.8 ms,
  reload restored all four undo snapshots in 2,421.3 ms; JS heap checkpoint
  sample 268.1 MiB (not a tracked peak). Reload restore path is unchanged.
- **Worker, 512×512, same settings:** 678.6 ms worker wall, 41 progress
  updates, 46 animation frames, 70.3 ms longest main-thread gap; one blocking
  worker call 598.2 ms. Erosion code is unchanged since 1.3.0-web.4, so the
  spread across runs is run-to-run variation. **No thread speedup is claimed.
  Worker result: the freeze is gone, wall time unchanged.**
- **Sizes:** local release wasm **1,269,414 bytes** (1,240 KB), SHA-256
  `655d537b7f01afee7b4d8fb28fb8ffaff1b79e6ca28ef7639f4a869b7314701e`.
  Live Pages build: 1,398,693 bytes, SHA-256
  `200de116398febc4b680f977570d9ebccfdc73962919c8dca582caf7051d20fe` (CI Pages toolchain).

### Limits stated plainly

- 4096×4096 and 8192×8192 stay closed (1,024 MiB grid budget).
- A version 2 `.tses` file is one file; it must fit the 512 MiB per-slot
  budget as a whole (priced before encoding) and is refused before start if
  it does not.
- Peak wasm memory during the `.tses` import measured 1,044.5 MiB in the
  check worker (above the 1,024 MiB grid budget); it is a measured high-water
  mark, not a hard cap.
- Full project library (folders/tags) and sync between browsers/devices are
  not in the browser build; named slots stay in one browser profile.

## [1.3.0-web.6] - 2026-12-26

**Terrane Web: named save slots, snapshots stored separately so a 2048×2048
session keeps all four undo snapshots, and a 512 MiB per-slot budget priced
before encoding** at <https://opencodepers.github.io/terrane/> (tag
`web-v1.3.0-web.6`). `terrane-core` stays 1.3.0 and the `.terrane` format is
unchanged.

### Added

- **Named save slots:** slots have editable names; slots 1–3 exist by default
  and extra named slots can be created from the current terrain. The Project
  panel picks a slot by name, renames it, saves the current terrain as a new
  named slot and deletes it. Names must be non-empty, 1–64 characters and
  unique; duplicate/empty names are refused with a message and the slot keeps
  its name. Deleting a default slot clears it and restores its default name;
  deleting an extra slot removes it and switches to another existing slot.
- **Separate snapshot storage:** `tw_session_plan`, `tw_session_part`,
  `tw_session_stage_begin`/`target`/`part`/`commit`; each snapshot (current
  terrain, undo[i], redo[i]) is written to its own IndexedDB record under a
  new generation key, then one metadata transaction switches the slot to that
  generation and deletes older generations. No combined ~400 MiB blob/copy.
  A save is discarded and retried if an edit lands while snapshots are being
  written, so a session is never mixed.
- **512 MiB per-slot budget, priced before encoding:** `tw_session_plan`
  estimates each snapshot (20 bytes/cell with maps, 4 without, plus a 4 KiB
  header allowance). A session over budget is refused before any snapshot is
  encoded, with a message, and the last saved session stays intact. At
  2048×2048 current + four map-bearing undo snapshots plans 400 MiB and fits;
  four undo plus four redo (about 720 MiB) would be refused. The old 128 MiB
  local-slot cap that dropped oldest snapshots is removed.
- **Legacy records:** version 1 `current` and version 2 `slot-N` TSES records
  are migrated/read as named slots ("Slot 1"…) through `tw_session_load`.
  `.tses` export/import keeps its single-blob 128 MiB cap; a 2048×2048 session
  with four map-bearing undo snapshots (about 400 MiB) is refused for export
  with a message while its local slot still stores it.
- **Checks:** 62/62.

### Measured in the final check run (this machine, headless Chromium SwiftShader)

- **2048² with four map-bearing undo snapshots stored:** fresh worker after a
  reload restored the saved eroded 2048² session (2 undo), then six brush dabs
  pushed the two older height-only snapshots out of the 4-snapshot undo stack.
  Peak wasm linear memory **675.1 MiB** (707,854,336 bytes, high-water
  `WebAssembly.Memory.buffer.byteLength` after every worker call); stored
  **419,431,640 bytes** = 83,886,328 current + 4 × 83,886,328 undo snapshots
  (400.0 MiB), **0 dropped**; snapshot encode 1,332 ms, IndexedDB writes
  6,279 ms; reload restored 4 undo in 2,177 ms and the same 419,431,640 bytes.
  That peak is 67.1 MiB above the 608 MiB planned worst case (480 MiB raw +
  128 MiB conservative working allowance) and below the 1,024 MiB budget.
- **2048² live undo/redo:** generation 4,535 ms; brush 2,717 ms; 2,000
  droplets + 2 thermal iterations 1,368 ms; session save 117,441,176 bytes
  (83,886,328 current + 2 × 16,777,424 undo), 0 dropped, encode 720 ms,
  IndexedDB writes 2,768 ms; reload restored 2 undo in 825 ms.
- **Named slots:** 'Alpine ridge' (slot 1) 256² + 1 undo, 524,700 bytes;
  'Island' (slot 2) 128², 65,743 bytes; reload restored 'Island'; picking
  'Alpine ridge' by name restored 256×256 and undo worked in 149 ms; duplicate
  name refused; new slot 4 'Alpine copy' 524,700 bytes restored by name after
  reload; deleting it switched to 'Alpine ridge' and reload restored that
  slot; legacy `current` TSES (524,846 bytes) migrated to 'Slot 1' and
  restored 256² with 1 undo; export produced `terrane-session-slot1-256x256.tses`
  (524,846 bytes); import into 'Island' restored 256² (524,700 bytes stored);
  bad/truncated files refused cleanly.
- **4096²** stays closed: plans 2,048 MiB > 1,024 MiB budget, refused before
  allocation in the normal browser and under a capped JS heap, terrain intact.
- **512² worker run** (20,000 droplets, 64 max steps, wave 512, brush 3,
  thermal 12, seed 7; erosion code unchanged): 725.2 ms worker wall, 41
  progress updates, 49 animation frames, 71.4 ms longest main-thread gap; one
  blocking call 636.6 ms. **No thread speedup is claimed. Worker result: the
  freeze is gone, wall time unchanged.**
- **256² persistence:** 2,884,282 bytes (2 undo), encode 21.0 ms, IndexedDB
  writes 30.2 ms, reload restore 126.7 ms.

### Not done, stated plainly

- 4096×4096 and 8192×8192 stay closed (1,024 MiB grid budget).
- `.tses` export/import remains one blob capped at 128 MiB, so a 2048² session
  with several map-bearing undo snapshots cannot be exported as `.tses`.
- Full project library (folders/tags) and sync between browsers/devices are
  not in the browser build; named slots stay in one browser profile.
- Wasm threads are not set up (needs nightly `-Z build-std` + `rust-src` and
  COOP/COEP headers; GitHub Pages cannot send them).

### Sizes

- Local release wasm: 1,259,385 bytes, SHA-256
  `961aff167dc6b68597f65e8a6abe9b171f37af2893b2a292cc5aff2498481fed`.
- Live Pages build: 1,390,404 bytes, SHA-256 `1e08d9e09f88438c5630c18225e181b0730e7b288352a597f65b712cc12c0449` (CI Pages toolchain).
## [1.3.0-web.5] - 2026-12-26

**Terrane Web: 2048² memory peak measured, 4096² refused by the written memory
plan, three save slots and `.tses` session export/import** at
<https://opencodepers.github.io/terrane/> (tag `web-v1.3.0-web.5`). Desktop
crate versions and the `.terrane` format are unchanged; no Rust source changed,
so the wasm binary is the same as 1.3.0-web.4 (local release 1,243,053 bytes,
SHA-256 `76232e105f3789024ae800979d5e60e19b65d019b03edafde977221458e6840d`;
live Pages build 1,369,947 bytes, SHA-256
`1b7524606e49d003a23ba4e011bbb5441347b1621a0fec4383b26b4a60f8089f`, the same wasm binary as 1.3.0-web.4).

### Added

- **Memory plan corrected and measured:** the in-memory stacks hold at most
  `undoLimit` snapshots in total (4 above 256²), so the 2048² worst case is
  current + 4 map-bearing projects = 480 MiB raw, plus a 128 MiB session encode
  copy = **608 MiB planned** (the earlier 864 MiB counted 9 snapshots). A real
  browser test restored an eroded 2048² terrain into a fresh worker and made
  four brush dabs to fill the undo stack with four map-bearing snapshots; the
  wasm linear-memory high-water mark was **674.6 MiB** (707,330,048 bytes),
  66.6 MiB (+11%) above the 608 MiB plan for allocator overhead and temporary
  copies, and below the 1,024 MiB budget. The peak is `WebAssembly.Memory.
  buffer.byteLength` sampled after every worker call; JS heap is only a
  checkpoint sample with `performance.memory` (135.9 MiB in that run), not a
  tracked peak.
- **1,024 MiB browser budget and clean 4096² refusal:** every grid request is
  priced from the plan (24 B/cell × cells × (1 + undoLimit) + 128 MiB) before
  any core call; above 1,024 MiB the page refuses with a visible message,
  allocates nothing and keeps the current terrain. 2048² plans 608 MiB (fits);
  4096² plans 2,048 MiB (refused). `?grid=4096` and
  `window.__terrane.requestGrid(4096)` exercise it. Under a capped JS heap
  (`--js-flags=--max-old-space-size=96`, reported `jsHeapSizeLimit` 192 MiB)
  the page stayed alive after the refusal and then generated a 128² grid.
  4096² was not allocated to watch it die; the refusal is pre-flight.
- **Three save slots:** IndexedDB version 2 keeps `slot-1`, `slot-2` and
  `slot-3` in `sessions` and the active slot in `meta`; a version 1 `current`
  record migrates to slot 1. The Local save panel has a slot picker, per-slot
  bytes/grid/undo summaries, **Clear this slot**, and shows the peak wasm
  memory. Switching slots flushes a pending save to the old slot, then loads
  the other slot's terrain and undo (103 ms restore measured) or keeps the
  current terrain for an empty slot.
- **Session export/import:** **Export session** downloads
  `terrane-session-slot<N>-<W>x<H>.tses` (the same `TSES` blob);
  **Import session** validates a `.tses` file through the worker's
  `tw_session_load` and restores terrain and undo into the active slot. Bad
  and truncated files show "not a Terrane session blob" / "header is
  truncated" and leave the current terrain and slots untouched.
- **Checks:** 58/58 (up from 49), about 3.5 minutes, adding the 2048² memory
  test, 4096² refusal in the normal browser and under a capped JS heap, two
  slots with reload and switching, undo after switching, `.tses` export/import
  and invalid-file refusal. New screenshots `desktop-slots-1440.png` and
  `desktop-refusal-4096-1440.png`.
- **Docs:** `web/README.md` memory plan and persistence sections,
  `docs/ROADMAP.md`, `docs/releases/web-1.3.0-web.5.md`.

### Measured in the final check run (this machine, headless Chromium SwiftShader)

- 2048² memory test: peak wasm 674.6 MiB (707,330,048 bytes), 4 map-bearing
  undo snapshots, stored 83,886,474 bytes, 4 oldest undo dropped by the cap.
- 4096² refusal: plan 2,048 MiB > 1,024 MiB budget; current 2048² terrain
  unchanged (height sum 2,052,269.83 before and after).
- Slots: slot 1 = 256² with 1 undo (524,846 bytes), slot 2 = island 128²
  (65,881 bytes); reload restored slot 2; switching to slot 1 restored 256²
  and undo in 103 ms and undo worked; export = 524,846 bytes; import into
  slot 2 restored 256² with 1 undo.
- 2048² path: generation 6,631 ms, brush dab 3,975 ms, 2,000 droplets + 2
  thermal iterations 2,667 ms, session 117,441,340 bytes (encode 609 ms, put
  891 ms, restore 1,124 ms), cap-drop 83,886,474 bytes (3 dropped, restore
  955 ms). 256² session 2,884,438 bytes (encode 7.8 ms, put 15.6 ms, restore
  194.6 ms).
- 512² worker run, same settings: 808 ms wall, 41 progress updates, 57 frames,
  332 ms longest main-thread gap; one blocking worker call 758 ms. Erosion code
  is unchanged (683 ms in the 1.3.0-web.4 run; 683–808 ms is run-to-run
  variation). Worker result: the freeze is gone, wall time unchanged.

## [1.3.0-web.4] - 2026-12-26

**Terrane Web: IndexedDB persistence for terrain and undo, grid ceiling raised
to 2048×2048 with a written memory plan** at
<https://opencodepers.github.io/terrane/> (tag `web-v1.3.0-web.4`). Desktop
crate versions and the `.terrane` format are unchanged.

### Added

- **Session ABI in `terrane-web`:** `tw_session_save` writes one blob (`TSES` +
  version + JSON header + `encode_project` snapshots) holding the current
  terrain plus the undo and redo stacks, taken in the worker so it always
  matches the engine's undo state. `tw_session_load` validates every snapshot
  (grid limits, same grid, no truncation or trailing bytes) before replacing
  the state. The worker input cap is raised from 64 MiB to 256 MiB so a
  128 MiB session fits; the page refuses larger inputs.
- **Local persistence:** `web/src/persist.js` stores the blob in IndexedDB
  (`terrane-web` / `sessions` / `current`). Edits debounce a save; boot restores
  the saved session before generating the default terrain. Quota, open and
  validation errors show in the banner, status line and Project panel.
- **Session cap:** 128 MiB (`134,217,728` bytes). The current terrain is always
  kept; undo snapshots are kept newest first and the oldest dropped (counts
  reported in the header and status), redo snapshots nearest first.
- **Memory plan and grid ceiling:** the plan in `web/README.md` (4 bytes/cell
  heights, 20 bytes/cell maps in memory, 24 bytes/cell with all five maps;
  encoded snapshot 4 or 20 bytes/cell; undo limits 8/4; 9-snapshot worst case
  216 MiB at 1024², 864 MiB at 2048², 3.4 GiB at 4096²) comes first, then
  `MAX_GRID` rises from 1024 to 2048. 4096² is not shipped.
- **Browser check:** 49/49 checks, adding four IndexedDB reload checks at 256²
  (terrain, undo/redo stacks, undo after reload) and eight 2048² checks
  (generation/view, map raster, brush, erosion, save, reload, cap drop, reload
  after drop). New screenshots `desktop-2048-1440.png` and refreshed others.
- Local release wasm: 1,243,053 bytes, SHA-256
  `76232e105f3789024ae800979d5e60e19b65d019b03edafde977221458e6840d`.
  The live Pages build is 1,369,947 bytes, SHA-256
  `1b7524606e49d003a23ba4e011bbb5441347b1621a0fec4383b26b4a60f8089f`.

### Measured in the check (512² worker run, unchanged erosion code)

- 512² alpine seed 7, 20,000 droplets, 64 max steps, wave 512, brush 3,
  thermal 12: 683 ms worker wall (41 progress updates, 43 frames, 113 ms
  longest main-thread gap); one blocking worker call 782.4 ms. 1.3.0-web.3
  measured 768.9 ms; the difference is run-to-run variation. **Worker result:
  the freeze is gone, wall time unchanged.**
- 256² persistence: 2,884,438 bytes stored with 2 undo snapshots; encode
  10.2 ms, IndexedDB put 14.6 ms, reload restore 59.3 ms; undo after reload
  works (height sum 32,245.90 → 31,015.34).
- 2048²: generation 5,059 ms; map 16,777,216 bytes; brush dab 4,101 ms;
  2,000 droplets + 2 thermal iterations 2,716 ms; save 117,441,340 bytes
  (112 MiB, 2 undo kept) in 544 ms encode + 1,395 ms IndexedDB put; reload
  restore 977 ms. After one more brush dab the save kept 83,886,474 bytes
  (80 MiB), dropped 3 older undo snapshots, in 447 ms encode + 862 ms put;
  reload restore 552 ms.

## [1.3.0-web.3] - 2026-12-26

**Terrane Web: real erosion progress from the core; wasm threads not set up;
droplet-count bug fixed** at <https://opencodepers.github.io/terrane/> (tag
`web-v1.3.0-web.3`). Desktop crate versions and the `.terrane` format are
unchanged.

### Added

- **Incremental hydraulic erosion in `terrane-core`:** `HydraulicErosion`
  (`new`, `advance(hf, max_waves)`, `progress()`, `finish(hf)`) and
  `ErosionProgress { droplets_done, droplets_total, waves_done, waves_total,
  finished }`. `erode_hydraulic`/`erode_hydraulic_masked` delegate to it; the
  new test `crates/terrane-core/tests/progress.rs` proves chunked and one-call
  runs give identical heights, maps and reports.
- **ABI:** `tw_erode_begin`, `tw_erode_step` (`{"waves": N}`),
  `tw_erode_finish`; `tw_erode` stays as the one-call path.
- **Real progress in the UI:** the worker runs `erodeChunked` one wave per core
  call and posts the core's counts; the busy label shows
  `hydraulic N / total droplets (%)` and then `thermal erosion`, plus elapsed
  time. No spinner and no invented percentage.
- **Fixed:** `erode_hydraulic_masked` looped over `cells` instead of
  `params.droplets`, so it simulated one droplet per grid cell (262,144 at
  512²) whatever `droplets` said. It now runs exactly `droplets` in
  `ceil(droplets / wave_size)` waves as documented; terrain output for the same
  input changes slightly.
- **Browser check:** 37/37 checks, adding monotonic core progress (41 updates,
  0 → 20,000 droplets in 40 waves), a 512² responsive run and a same-parameter
  single-call timing comparison; `docs/releases/web-1.3.0-web.3.md`.
- Local release wasm: 1,216,094 bytes, SHA-256
  `1857d9167173d54f7c22ea932f9bc7249e038fa88cb81eb16f1b4e6c88666ac3`.

### Not done, stated plainly

- **Wasm threads:** need nightly `-Z build-std` + `rust-src` (only stable and
  1.88.0 are installed here) and `SharedArrayBuffer` with COOP/COEP headers,
  which GitHub Pages cannot send. No worker pool or shared-memory build.
- **Grids above 1024:** memory maths is written in `web/README.md` and the
  release note; the ceiling stays 1024.

### Measured (512×512 alpine, seed 7, 20,000 droplets, 64 steps, wave 512,
brush 3, thermal 12)

- 1.3.0-web.2: 5,537–6,074 ms wall. 1.3.0-web.3: 768.9 ms worker wall
  (41 progress updates, 52 frames, longest gap 76 ms); same run as one blocking
  worker call 663.2 ms. The wall drop is mostly the fixed droplet loop
  (20,000 droplets now instead of 262,144), not threads; chunked round-trips
  add ~106 ms over one call.

## [1.3.0-web.2] - 2026-12-26

**Terrane Web: Web Worker and a 1024×1024 grid ceiling** at
<https://opencodepers.github.io/terrane/> (tag `web-v1.3.0-web.2`). Desktop
crate versions and the `.terrane` format are unchanged.

### Added

- **Web Worker:** `web/src/engine-worker.js` owns the wasm module and runs every
  `terrane-core` call (generate, erode, brush, undo/redo, map, export, save,
  load) off the main thread; `web/src/engine-client.js` is a small Promise-based
  client (`createEngine()`, `meta` handshake, buffer transfer, `terminate`). The
  page stays interactive during long erosion runs and the busy label shows
  only real elapsed time plus "running in Web Worker" (no fake percentage).
- **Raised ceiling:** `terrane-web` `MAX_GRID` 512 → 1024 and the Grid size
  select now offers 64, 128, 256, 384, 512, 768 and 1024. `cargo test -p
  terrane-web` passes; local release wasm is 1,208,375 bytes, SHA-256
  `096ebb82b7b18d3a2ad6edd892bd1633bffb216641581a446782df78dd9389e5`.
- **Browser check:** 36/36 checks, adding worker ownership, a 512×512 responsive
  erosion run (rAF frame count and longest main-thread gap), theme toggle during
  erosion, the 1024×1024 generation + 3D view + map raster; new screenshots
  `desktop-worker-512-1440.png` and `desktop-1024-1440.png`. Undo/redo checks
  now wait for the async worker result before reading heights.
- **Docs:** [web/README.md](../web/README.md) updated (local and live wasm
  size, worker, 1024 grid, before/after timings), `docs/releases/web-1.3.0-web.2.md`,
  roadmap updated.

### Measured (same 512×512 alpine grid, seed 7, 20,000 droplets, 64 max steps,
### wave 512, brush radius 3, thermal 12 iterations, seed 7; headless Chromium)

| | Main thread (1.3.0-web.1) | Web Worker (1.3.0-web.2) |
| --- | --- | --- |
| Generate wall time | 245.6 ms | 359.6 ms (first worker call includes worker/wasm startup) |
| Generate: frames / longest gap | 4 frames / 294.8 ms | 28 frames / 39.5 ms |
| Erosion wall time | 6,847.8 ms | 5,536.9 ms |
| Erosion: frames / longest gap | 7 frames / 6,908.3 ms | 338 frames / 45.2 ms |
| Erosion result | max erosion 1.2059505, mean 0.47320527 | max erosion 1.2059505, mean 0.47320527 (identical) |

The wall time difference is run-to-run variance: moving work to one worker does
not add CPU cores. The real change is that the page keeps animating and taking
input during the run instead of freezing for the whole run.

## [1.3.0-web.1] - 2026-12-26

First browser build: **Terrane Web**, live at <https://opencodepers.github.io/terrane/>
(tag `web-v1.3.0`). Desktop crate versions and the `.terrane` format are
unchanged.

### Added

- **`crates/terrane-web`**: `cdylib` for `wasm32-unknown-unknown` around
  `terrane-core` with a plain C ABI (`tw_*`, no wasm-bindgen): presets and
  generators, hydraulic and thermal erosion, brush edits with stroke-level
  undo/redo, map rasters, height statistics, PNG/OBJ/STL export, `.terrane`
  project save/open. `cargo test -p terrane-web` passes; local release wasm is
  1,208,375 bytes.
- **`web/`**: single-screen Primer workspace with fixed rail, custom
  scrollbars, dark/light/auto themes, one status line (solver version, grid,
  renderer backend, limits), lit 3D terrain mesh, wireframe, 2D map layers,
  brush on Terrain or Map view, PNG map/viewport snapshot, OBJ, STL and
  `.terrane` save/open. WebGL 2 with a WebGL 1 fallback (`?gl=1`).
- **CI and deployment**: `web` job in `ci.yml` (wasm build, Playwright/Chromium
  browser check, screenshots and report artifact) and `pages.yml` deploying
  `web/dist` to GitHub Pages.
- **Docs**: [web/README.md](../web/README.md) (what works, what is missing,
  build/serve/check), `docs/releases/web-1.3.0-web.1.md`, roadmap browser
  section checked off with evidence and new gaps, `AGENTS.md`.

### Changed

- `terrane-core` gained three additive helpers shared with the existing desktop
  writers: `format::encode_project` (refactored from `write_project`),
  `mesh::export_obj_string` and `mesh::export_stl_bytes` (refactored from the
  existing exporters, same bytes).

### Fixed

- Terrane Web: after opening a `.terrane` project while the Map view was
  showing, the map canvas stayed black because an enabled vertex attribute
  still pointed at a deleted mesh buffer and WebGL rejected the draw call.
  `draw()` now disables unused attribute arrays before each draw.

## [1.3.0] - 2026-12-21

Twelfth release: **Material layers, protection and glTF scenes**. Project
schema v2 and envelope 6 are unchanged: material layers and flat pads are
additive top-level header fields (`materials`, `pads`), water/sediment work
reuses the existing maps and `splat:<name>` weight planes, and older builds
preserve the new header fields while ignoring them.

### Added

- **Material layers**: a `MaterialLayer` per splat material with flat colour,
  roughness, optional stored colour, roughness and normal textures, tiling,
  mute flag and automatic slope/height/curvature weight rules. The default
  editor project starts with five layers (`grass`, `rock`, `sand`, `snow`,
  `dirt`); other projects get one layer per splat material. Automatic weights
  are normalised per cell, muted layers get zero weight, and weight planes stay
  in the existing `splat:<name>` payload channels. CLI:
  `terrane material list|add|remove|move|mute|texture|auto|paint|export`.
  MCP: `terrane_material_list`, `terrane_material_add`,
  `terrane_material_remove`, `terrane_material_move`, `terrane_material_mute`,
  `terrane_material_texture`, `terrane_material_auto`,
  `terrane_material_paint`, `terrane_material_export` (nine new tools).
- **Material layers panel and brush painting**: the Primer-styled panel lists
  layers with live weight-map thumbnails plus add, reorder, mute, delete,
  texture cycle, auto weights and export controls; all layer actions are one
  undo step and save in the project. The splat brush and
  `terrane material paint` / `terrane_material_paint` paint weight planes by
  hand; the panel opens with `--materials-panel` and `--select-material NAME`.
- **Material map exports**: `terrane material export` /
  `terrane_material_export` write one 8-bit weight PNG per layer, a combined
  preview, packed RGBA splat maps (four layers per image), baked material
  albedo, roughness and a combined tangent-space normal map.
- **Sediment map and 16-bit map output**: hydraulic erosion and the extended
  processes store flow and deposition; the sediment map is derived
  deterministically from erosion, deposition and flow (`sediment_map`) and
  re-derived on load, with no new payload channel. `terrane maps --format
  png8|png16` writes scalar maps as 8-bit or 16-bit PNG and includes
  `sediment.png` in the default set; `terrane export --map sediment` works for
  the same maps. `Maps.sediment` is available in core, CLI, MCP and the editor.
- **Map viewer panel**: shows flow, sediment, erosion, deposition, wetness,
  normal, height and shaded maps in the editor with an atlas thumbnail, and
  exports the visible map as PNG or 16-bit PNG. Opens with `--map-panel` and
  `--map-view NAME`; the flow and sediment views are covered by tests and
  showcase snapshots.
- **River paths and profiles**: `river carve --path-file FILE` imports a JSON
  polyline, GeoJSON LineString or CSV `x,y` file (the editor River tool also
  imports path files); `--width-profile` and `--depth-profile` set per-point
  width and depth in metres. `RiverSpec` stores additive `width_profile` and
  `depth_profile` serde-default fields, so existing rivers load unchanged.
- **Flat pads and protection masks**: `terrane pad add|list|remove` and MCP
  `terrane_pad_add`, `terrane_pad_list`, `terrane_pad_remove` flatten a
  circular pad with a smooth falloff into the terrain and protect it. Pads are
  stored additively in the top-level `pads` header field. Erosion protection
  now covers rivers, roads, flat pads and the hand-painted `protect` mask;
  carving protection covers pads, the painted mask and the opposite feature
  type, without protecting the feature being carved. River and road carving
  use protection by default with `--protect-margin-m`, `--protect-feather-m`
  and `--no-protect` (MCP `protect`, `protect_margin_m`, `protect_feather_m`,
  `no_protect`). The editor has a **Protect** tool with paint, pad add/remove
  and build-mask actions, all undoable and saved.
- **glTF 2.0 and GLB import**: `.gltf` and `.glb` files load as mesh objects
  (`MeshObjectKind::Gltf { vertices, triangles }`), with buffers as data URIs,
  external files, BIN chunks or embedded GLB data, and node transforms baked
  into the vertices. `terrane object add --kind gltf --gltf FILE`, MCP
  `terrane_object_add` with `kind: "gltf"`/`glb` and `gltf_path`, and the
  editor Import glTF action add them to the scene.
- **glTF/GLB whole-scene export**: `terrane export --format gltf|glb` and the
  editor Export glTF export the terrain mesh (POSITION, NORMAL, TEXCOORD_0,
  indices) with a PBR terrain material (baked albedo, roughness packed into
  G/B with metallic 0, combined tangent-space normal), every splat weight PNG
  and packed splat PNG as named images, and every placed object as its own
  node and mesh. `.gltf` stores the buffer as a base64 data URI; `.glb` uses a
  binary chunk. `extras.terrane` records the splat and packed texture
  references. Round-trip tests compare geometry and material maps against the
  source project.
- **Parity checklist**: `docs/PARITY.md` records the honest big-tool and
  EmberGen-style checklist with evidence for every **Yes** and explicit **No**
  entries for CPU-only erosion, volume simulation, scattering, USD/FBX/Alembic,
  instancing and hardware-GPU measurements.
- Tests: 425 in total (228 core, 67 CLI, 57 MCP, 19 render, 54 app), fmt and
  clippy clean. New suite `crates/terrane-core/tests/v13.rs` covers material
  layers, auto weights, texture refs, packed splat maps and exports, sediment
  and 16-bit maps, river profiles and path import, pads plus protected erosion
  and carving, glTF/GLB import and scene round-trip, and project round-trips of
  the additive header fields.
- New showcase renders `editor-materials-dark.png`,
  `editor-materials-light.png`, `editor-map-flow.png`,
  `editor-map-sediment.png`, `sediment-map.png`, `sediment-map-16.png`,
  `material-albedo.png`, `material-normal.png`, `protected-pad.png` and
  `gltf-roundtrip.png`; measured v1.3.0 benchmark section on the named VM in
  `docs/PERFORMANCE.md` (`scripts/bench-materials.sh`).

### Changed

- CLI now has 29 top-level commands (`material` and `pad` added); `river carve`
  and `road carve` protect by default, `maps` defaults now include
  `sediment.png` and accept `--format png16`, and `export` accepts
  `--format gltf|glb` and `--map sediment`. `--version` reports `1.3.0`.
- MCP server now exposes 61 tools (was 49): nine material tools, three pad
  tools, plus material/pad/protect/gltf parameters on existing tools.
- The editor adds the Material layers panel, Map viewer, Protect tool, river
  path import and glTF import/export on the existing Primer theme and Octicons.
- Default editor splat materials gain `dirt` as a fifth layer.
- Version bumped to `1.3.0` in the workspace and packaging refreshed for the
  v1.3.0 archives.

### Fixed

- glTF accessor stride handling now treats stride 0 as tightly packed and
  honours explicit byte strides when importing interleaved buffers.

Release assets: Linux x86_64 and macOS arm64 `.tar.gz`, Windows x86_64 `.zip`, source `.tar.gz`, a `.sha256` per archive and `terrane-v1.3.0-SHA256SUMS.txt`.

## [1.2.0] - 2026-12-20

Eleventh release: **Mesh CSG, native file dialogs and live object editing**.
Project schema v2 and envelope 6 are unchanged; object rotation X/Z and
per-axis scale are additive serde defaults, so v1.2.0 opens v1.0.0 and v1.1.0
projects and older Terrane builds ignore the new fields.

### Added

- **CSG for mesh objects and terrain**: union, subtract and intersect between
  two mesh objects with a deterministic BSP solid solver on world-space
  triangles (plane epsilon 1 mm; 20,000 input triangles per object, 200,000
  output vertices and 400,000 output triangles). Both inputs are kept and the
  result is added as a new `obj` mesh object at identity transform. Mesh vs
  terrain CSG is a vertical-column envelope: union raises covered cells to the
  mesh top, subtract lowers them to the mesh bottom, intersect clamps inside
  the footprint and flattens outside; errors when no cell is covered. CLI:
  `terrane object csg --op union|subtract|intersect --a NAME --b NAME|terrain
  [--name RESULT]`. MCP: `terrane_object_csg`. Editor: CSG target selector
  (terrain or another object) plus **Union**, **Subtract** and **Intersect** in
  the Objects panel. Both CSG kinds are one undo step and redo restores them.
- **Mesh object transform editing**: `MeshObject` gains `rotation_x_deg`,
  `rotation_z_deg`, `scale_x`, `scale_y` and `scale_z` (defaults 0/0/1/1/1;
  Euler order Y then X then Z). CLI `object add`/`object move` accept
  `--rotation-x`, `--rotation-z`, `--scale-x`, `--scale-y`, `--scale-z`; MCP
  `terrane_object_add`/`terrane_object_move` accept `rotation_x(_deg)`,
  `rotation_z(_deg)`, `scale_x/y/z`; object summaries include the fields. The
  Objects panel has editable numeric fields for Pos X, Pos Z, Offset Y, Rot
  X/Y/Z and Scale X/Y/Z (click, type, Enter/Tab commits, Esc cancels) and a
  **Duplicate** button, a **Rename** button and an inline **Name** field (Enter/Tab commits, Esc cancels, one undo step, updates the CSG target). CLI `object duplicate` and MCP
  `terrane_object_duplicate` duplicate an object under a unique name.
- **Live viewport mesh objects, selection outline and gizmo**: the editor's
  `LiveTerrain` now renders mesh objects in Colour and Shaded modes with
  terrain height-texture occlusion and cached GPU buffers, and draws a
  selected-object bounding box plus RGB transform-axis gizmo. The Objects
  panel takes the full left column (object list, creation/duplicate/import
  actions, transform grid, CSG, Close) and the floating mask/colour panels
  hide while it is open. `--select-object NAME` selects an object for
  snapshots and a missing name is an error.
- **Native OS file dialogs**: `rfd` 0.17.2 (XDG desktop portal on Linux,
  `NSOpenPanel` on macOS, common file dialogs on Windows) backs Open, Save,
  Import OBJ, Import STL, Render PNG and Export OBJ with file filters,
  current-folder and file-name suggestions and extension completion. The
  text-path modals remain as a fallback on Shift-click or with
  `TERRANE_FILE_DIALOG=text`; cancelling a native dialog reports
  "File dialog cancelled" without changing the document.
- Tests for CSG volumes, determinism, primitives and limits, terrain CSG
  envelope operations, transform fields and serialization, undo/redo of
  duplicate and CSG, CLI and MCP command flows, live viewport object and
  outline pixels, dialog helpers, rename assertions in the editor object test and the Objects panel layout;
  400 tests in total (217 core, 62 CLI, 53 MCP, 19 render, 49 app), fmt and
  clippy clean.
- New showcase renders `csg-mesh.png`, `csg-terrain.png`,
  `editor-objects-csg-dark.png` and `editor-objects-csg-light.png`, a measured
  v1.2.0 benchmark section on the VM named in `docs/PERFORMANCE.md`, and 47
  Octicons (added `copy`).

### Changed

- The Objects panel replaces the left-column tool list and sliders while open;
  close it with **Close objects** to return to the tools. Mask and colour
  overlay panels are hidden while it is open so the selected object and
  outline stay visible.
- MCP server now exposes 49 tools (was 47); the CLI still has 27 top-level
  commands (`object` gains `duplicate` and `csg` subcommands).
- Version bumped to `1.2.0` in the workspace and packaging refreshed for the
  v1.2.0 archives.

### Fixed

- Mesh objects no longer disappear from the editor viewport; they render with
  terrain occlusion and follow transform edits live.
- BSP CSG plane classification uses a 1 mm epsilon so nearly coplanar faces on
  curved primitives (cylinders, cones) do not cause runaway splitting.

## [1.1.0] - 2026-12-20

Tenth release: **Erosion guard, normal maps and STL import**, plus a full
GitHub Primer desktop UI. Project schema v2 and envelope 6 are unchanged, so
v1.1.0 opens and writes the same stable `.terrane` files as v1.0.0.

### Added

- **Erosion protection for roads and rivers**: a new `protect` erosion mask
  corridor built from the stored river and road geometry (half-width plus bank
  falloff or shoulder, optional `margin_m` and `feather_m`). It is available as
  the `protect` mask generator in the graph, CLI and MCP, and as
  `--protect`, `--protect-margin-m` and `--protect-feather-m` on `terrane
  erode`, `terrane thermal` and all six `terrane process` operators (MCP
  `protect`, `protect_margin_m`, `protect_feather_m` on `terrane_erode`,
  `terrane_thermal` and `terrane_process`). Protection combines with an explicit
  mask as `base * (1 - protect)`. A cell with mask value 0 never erodes and
  never receives deposition or snow in any of the eight operators. The editor
  adds **Protect roads/rivers** to the mask panel. See
  [docs/EROSION.md](docs/EROSION.md) and [docs/SPEC.md](docs/SPEC.md).
- **Normal-map generator**: `terrane maps` now writes `normal.png` by default
  (eight default maps with erosion maps), `terrane export --format png8|raster
  --map normal` writes it in PNG, EXR, TIFF and GeoTIFF, and MCP
  `terrane_maps`/`terrane_export` accept `normal` plus `normal_strength`.
  Normals are OpenGL-convention tangent-space RGB (east `+X` red, north `+Y`
  green, out `+Z` blue; flat ground is `128,128,255`); `normal_strength` is
  `0..=16`, default `1.0`. `tiff16` and `geotiff16` now accept `normal`. See
  [docs/INTERCHANGE.md](docs/INTERCHANGE.md).
- **STL import**: binary and ASCII STL files become embedded `stl` mesh
  objects with shared-vertex dedupe and import limits of 200,000 vertices and
  400,000 triangles. CLI: `terrane object add --kind stl --stl FILE`. MCP:
  `terrane_object_add` with `kind: "stl"` and `stl_path`. Editor: **Import
  STL** in the Objects panel. Imported meshes render and appear in OBJ/STL
  scene exports like OBJ meshes. See [docs/FORMAT.md](docs/FORMAT.md) and
  [docs/CLI.md](docs/CLI.md).
- **GitHub Primer desktop UI**: the native Rust editor theme now ports the
  `@primer/primitives` light and dark colour roles, typography scale, 4px
  spacing, borders and radii, and every panel and widget is restyled to Primer
  components. A working light/dark toggle sits in the top bar, on
  `Ctrl+Shift+T`, and as `--theme light|dark` for snapshots. Text uses
  vendored Inter 4.1 through `fontdue`; icons are 46 real `@primer/octicons`
  16px SVG paths rasterised into an atlas, with no typed glyphs or emoji. See
  [docs/BRAND.md](docs/BRAND.md).
- Tests for protect mask geometry and feathering, all eight operators' zero-mask
  guarantee, graph context evaluation, CLI and MCP flags, normal-map values and
  exports, STL parsing and error messages, project round trips and editor
  actions; new showcase renders and v1.1.0 benchmarks on the VM.

### Changed

- Default `terrane maps` output adds `normal.png` (now 8 files after erosion);
  existing explicit `--maps` selections behave as before.
- MCP `terrane_export` PNG8 results now include the `map` field used by raster
  results.
- Version bumped to `1.1.0` in the workspace and refreshed packaging for the
  v1.1.0 archives.

### Fixed

- All six extended process operators now scale deposition and snow
  accumulation by the mask at the receiving cell (and pass debris sediment
  through fully protected cells), so a zero mask value protects a cell from
  upstream deposits as well as local erosion.

## [1.0.0] - 2026-12-19

Ninth release, the final Terrane milestone: **Parity with the big tools**.

### Added

- **Stable project format v2**: `.terrane` envelope version 6 with
  `schema_version: 2` is the stable project format. `docs/FORMAT.md` documents
  the JSON header schema, binary layout, channel order, validation rules and
  migration. Unknown additive top-level header fields are ignored on load and
  preserved on save; unknown channels, unknown graph node types and schema
  mismatches are rejected strictly. Malformed JSON, bad magic, truncation,
  trailing bytes, CRC mismatch, non-finite values and invalid graph/metadata
  all fail with a `file format error:` message.
- **One-way automatic migration from v1-v5**: old projects still open with all
  data intact and are rewritten as envelope 6 / schema v2 on the next save.
  `terrane migrate --in FILE [--out FILE] [--json]` performs the upgrade
  directly (atomic in-place replace when `--out` is omitted); MCP
  `terrane_migrate` returns a report with `from_version`, `from_schema`,
  `to_version`, `to_schema`, `migrated` and `preserved_extra_fields`.
  `terrane info` and `terrane_info` report `format_version: 6` and
  `schema_version: 2`; the CLI has **27 top-level commands** and MCP has
  **47 tools**.
- **Compatibility fixtures**: saved v1, v2, v3, v4 and v5 projects in
  `crates/terrane-core/tests/fixtures/` (`v1.terrane` to `v5.terrane`, plus the
  larger `v5-alpine.terrane`), with tests that load each file, verify its data,
  migrate it to v2 and re-check the bytes and header.
- **Full desktop editor in release archives**: Linux, macOS and Windows
  archives now include `terrane-app` with the CLI, MCP server, LICENSE and
  README. The editor adds a **Tile** graph node (global-coordinate tiled
  evaluator stitched into one heightfield, bit-identical to the full-world
  generator), Process, Plugin and Tile palette entries (Generator, Operation,
  Erosion, Thermal, Process, Plugin, Tile, Output, Scalar, Mask, Evaluate),
  editable Process/Plugin/Tile parameter rows, and **Render** / **Export**
  top-bar actions that render a 1280x800 PNG or export a bounded OBJ from the
  UI. Headless modes `--render-out PATH`, `--export-obj PATH` and
  `--max-vertices N` drive the same editor render/export methods without a
  window.
- **Bounded editor memory**: undo snapshots now obey a 256 MiB budget (at most
  32 steps, fewer on large grids; masks and splat planes count toward the
  snapshot size), and headless OBJ export honours the `--max-vertices` stride limit.
- **Packaging**: `packaging/homebrew/terrane.rb` (Homebrew for macOS arm64 and
  Linux x86_64), `packaging/scoop/terrane.json` (Scoop for Windows x86_64) and
  `scripts/update-packaging.sh VERSION [DIST_DIR]` to update versions, URLs and
  real archive sha256 hashes from a local `dist/` or the published release.
  Archive layout includes `terrane-app`; README documents direct archive,
  Homebrew and Scoop installs. `release.yml` requests `id-token: write` and
  `attestations: write` and runs GitHub's `actions/attest-build-provenance@v2`
  for every platform archive and the source archive using GitHub OIDC, with no
  private key or signing secret.
- **Public hardware GPU performance suite**: `scripts/bench-gpu.sh` runs
  hydraulic erosion, thermal erosion, fluvial and debris processes,
  node graph evaluation, a colour render and a 2x2 tile render farm, records
  the wgpu adapter/backend/driver, and prints a markdown table. The new
  `docs/PERFORMANCE.md` section documents usage and records the VM run
  (llvmpipe software Vulkan only; **no hardware GPU result has been measured
  yet**). `RenderedImage` and CLI/MCP render JSON now report `driver` and
  `driver_info` alongside `adapter` and `backend`.
- **Docs and showcase**: new `docs/FORMAT.md`; README, SPEC, COMPATIBILITY,
  DECISIONS, CLI, MCP, PERFORMANCE, CONTRIBUTING and ROADMAP updated for 1.0.0.
  Five new showcase PNGs (`editor-full-node-set.png`, `editor-tile-node.png`,
  `migrated-project.png`, `editor-rendered-export.png`, `tile-node-render.png`;
  **55 PNGs total**) and the recorded `examples/renders/gpu-bench-vm.txt` with
  `scripts/build-showcase.sh` extended to 38 steps.

### Changed

- Version 1.0.0 across the five workspace crates; Rust API stability follows
  semver from 1.0.0 as described in `docs/COMPATIBILITY.md` (the old pre-1.0
  API-break allowance no longer applies).
- `.terrane` writes move from envelope 5 to envelope 6 / project schema v2.
  Envelopes 1-5 still load; the old files are upgraded on save or with
  `terrane migrate`. Project format v2 is promised stable for 1.x releases.
- CLI and MCP render JSON add `driver` and `driver_info`; `info` adds
  `schema_version` and a `tile` node count.
- Release archives now contain three binaries (`terrane`, `terrane-mcp`,
  `terrane-app`); release smoke tests check the extra binary on Linux, macOS
  and Windows archives.

### Limits (honest)

- **Editor testing**: the editor window was built and tested under Xvfb only
  (`--smoke` plus offscreen snapshots/renders), not on a real display or a
  hardware GPU; manual desktop use on macOS and Windows is unverified.
- **Packaging testing**: the Homebrew formula and Scoop manifest were not
  installed on a real Mac, Linuxbrew or Windows machine here. Archives are not
  Apple-notarised or Windows Authenticode-signed; they carry GitHub build
  provenance attestations and sha256 checksums. No separate tap/bucket
  repositories are created.
- **GPU numbers**: no hardware GPU result has been measured yet. This VM has
  llvmpipe only; the suite table recorded here is a CPU software-rasteriser
  result. Hardware GPU numbers must come from users running
  `scripts/bench-gpu.sh` on their own hardware.
- **Not in 1.0.0**: constructive solid geometry (union/subtract) for mesh
  objects, erosion masks that protect roads and rivers, a normal-map
  generator, STL import and native OS file pickers. The editor still imports
  textures/OBJ by path and uses path prompts for Open/Save/Render/Export;
  graph parameter rows do not scroll at the 960x640 minimum.
- **Carried over from 0.8.0**: extended erosion operators are deterministic
  approximations, not research-grade geophysical models; plugins run in the
  `wasmi` interpreter sandbox (not a formally verified security boundary); the
  prompt local-model path was only tested against mock loopback servers;
  cross-platform bit-identity is not claimed; 8192x8192 is accepted by the
  format but was not benchmarked in the editor.

## [0.8.0] - 2026-12-19

Eighth release: **Wider erosion, plugins and stability**. This completes the
second stage of the v1.0.0 parity list.

### Added

- **Extended erosion and surface processes** (`terrane process`, MCP
  `terrane_process`, graph node `process`): six new deterministic seeded
  operators in `crates/terrane-core/src/erosion_extra.rs`:
  - `fluvial`: priority-flood depression fill, D8 flow accumulation and
    stream-power incision `K * A^m * S^n * dt` with low-slope redeposition.
  - `coastal`: upwind fetch, shoaling wave energy and shoreline attack with
    deposition on adjacent lower or submerged cells.
  - `wind`: upwind exposure entrainment and bilinear downwind saltation.
  - `glacial`: D8 ice discharge above the snowline, abrasion and plucking,
    sediment routing and terminus deposition.
  - `snow`: snowfall above the snowline, wind redistribution, avalanche
    relaxation and snow depth added to heights (heights never decrease).
  - `debris`: steep-slope entrainment, yield-raised stopping angle and fan
    deposition.
  - All operators validate parameters and an optional mask (project mask
    layer or grayscale PNG), write into the existing `erosion`, `deposition`,
    `flow` and `wetness` maps, and keep `.terrane` v5 payload unchanged.
- **Sandboxed WASM plugin nodes** (`terrane plugin`, MCP `terrane_plugin_*`,
  graph node `plugin`): pure-Rust `wasmi` 0.46 interpreter with no imports
  (no WASI, filesystem or network), a 64 MiB memory limit and a deterministic
  fuel limit (`200,000 + 512 * width * height`, capped at 1,000,000,000).
  ABI v1 exports `memory`, `terrane_abi_version() -> i32` (= 1) and
  `terrane_apply(width, height, seed, strength, frequency, aux_a, aux_b) ->
  i32`, transforming little-endian f32 heights in place. A trap, error status,
  bad ABI or non-finite height rejects the run and leaves the heightfield
  unchanged. Example plugin `examples/plugins/terrain_terrace.wat` and
  prebuilt 560-byte `.wasm`, plus `cargo run -p terrane-core --example
  build_plugin` to rebuild it.
- **Compatibility policy**: new `docs/COMPATIBILITY.md` (semver rules for the
  five crates, `.terrane` v1 to v5 compatibility promise, CLI and MCP
  backward-compatibility rules, stability markers and plugin ABI policy).
- **Docs**: new `docs/EROSION.md` (all eight erosion and process operators
  with parameters, invariants and limits) and `docs/PLUGINS.md` (ABI, limits,
  CLI, MCP and graph usage); README, SPEC, DECISIONS (D48 to D52), CLI, MCP,
  PERFORMANCE, ROADMAP and CONTRIBUTING updated.
- **CLI, MCP and batch**: new top-level `process` command with `fluvial`,
  `coastal`, `wind`, `glacial`, `snow` and `debris` subcommands; new top-level
  `plugin` command with `list`, `validate` and `run` (26 top-level commands);
  4 new MCP tools `terrane_process`, `terrane_plugin_list`,
  `terrane_plugin_validate` and `terrane_plugin_run` (46 tools total); batch
  `process` and `plugin` jobs.
- **Showcase and benchmarks**: 7 new showcase renders (`erosion-fluvial.png`,
  `erosion-coastal.png`, `erosion-wind.png`, `erosion-glacial.png`,
  `erosion-snow.png`, `erosion-debris.png` and `plugin-terrace-graph.png`,
  50 total); `scripts/bench-erosion.sh` measures all six operators and the
  example plugin and is wired into `scripts/bench-all.sh`.

### Changed

- Version 0.8.0 across the workspace; minimum Rust version is 1.83 for the
  `wasmi` dependency (pinned toolchain is still 1.88.0).
- `.terrane` stays at v5: v1 to v5 load and v5 is written. Process and plugin
  nodes are stored in the existing graph header, not as new payload channels.
- Node graph adds `process` and `plugin` node kinds; the editor shows their
  parameters in the node panel.
- Roadmap: v0.8.0 shipped; v1.0.0 (stable format with compatibility, full
  editor, signed installers with Homebrew and Scoop, public hardware GPU
  performance suite) is next.

### Tests and limits

- 333 tests: 183 core, 57 CLI, 48 MCP, 17 render and 28 app. New core tests
  cover determinism and seed sensitivity, masks, parameter validation, mass
  conservation for coastal, wind, glacial and debris flow, monotonic heights
  for snow, hostile plugin modules (imports, missing exports, wrong ABI,
  infinite loop, memory growth, non-finite output, error status), plugin nodes
  in a graph and v5 graph round trips. CLI and MCP tests cover every process
  operator and plugin list/validate/run plus hostile rejection.
- Limits of the new operators: D8 flow routing on the grid; coastal and wind
  use one direction per run with no refraction or grain-size classes; glacial
  is a discharge field, not a full ice-sheet model; snow is depth added to
  heights (not a separate material) and can move below the snowline; debris
  flow is single-phase and depth-averaged. These are approximations, not
  research-grade geophysical models.
- Limits of the plugin sandbox: `wasmi` is an interpreter with memory and fuel
  caps, not a formally verified isolation boundary; use it for trusted or
  semi-trusted local plugins. The example plugin runs on a 64 MiB cap; memory
  and fuel limits were tested with hostile modules.
- Compatibility policy is a documented promise from 0.8.0; pre-1.0 Rust API
  breaks are still possible in minor releases and are listed in the changelog.
- Benchmarks ran on the Freebuff cloud VM (host `tl9amwnysw`, 2 vCPU Ryzen 7
  3800X, 3.8 GiB RAM, llvmpipe for renders); numbers are in
  `docs/PERFORMANCE.md`. macOS and Windows archives are built by CI but were
  not run in the VM; hardware GPU rendering is unverified.

## [0.7.0] - 2026-12-19

Seventh release: **Interchange and tiles**. This is the first stage of the
v1.0.0 parity list, split into honest releases.

### Added

- **EXR, TIFF and GeoTIFF exports** (`terrane export --format`):
  - `exr16` (16-bit half float) and `exr32` (32-bit float) uncompressed
    scanline OpenEXR with real header attributes, channel list, offset table
    and 4-byte aligned scanline chunks.
  - `tiff16` (16-bit unsigned) and `tiff32` (32-bit float) uncompressed classic
    TIFF with real IFD tags, one strip per row.
  - `geotiff16` and `geotiff32` add ModelPixelScaleTag, ModelTiepointTag,
    GeoKeyDirectoryTag (user-defined projected CRS, PixelIsArea, metres) and
    GeoAsciiParamsTag; flags `--origin-x`, `--origin-y`, `--pixel-size`.
  - Maps: `height` (normalized grid values), `shaded` and `colour` (RGB from
    the 8-bit maps scaled to `0..1`), and raw `flow`, `erosion`, `deposition`
    and `wetness` floats when erosion maps exist. `tiff16`/`geotiff16` support
    height, shaded and colour only.
  - Written directly as bytes with no GPU and no image library. Independent
    parser tests read the headers and decode the samples.
- **Tiled builds** (`terrane tile build`): evaluate generators, generator
  operands and operations at global world coordinates, so borders are seamless.
  Without `AutoLevel` the combined tiles are bit-identical to a full-world
  `gen`; `AutoLevel` shares one deterministic 128x128 global sample across
  tiles. Total world is capped at 8192x8192, each tile is at least 16x16, peak
  memory is one tile, and tiled builds do not run erosion.
- **Split and combine** (`terrane tile split`, `terrane tile combine`): a tile
  set is a folder with `tiles.json` (`format: "terrane-tiles"`, `version: 1`)
  and tile `.terrane` v5 files. Split requires even division and copies heights
  and all four erosion maps exactly; combine validates the manifest, sizes and
  map presence before stitching. Graph, masks, splat, textures, albedo, rivers,
  roads and objects are not split.
- **Render farm** (`terrane tile render`, MCP `terrane_tile_render`): renders
  each tile to PNG, skips existing PNGs unless `--force` is given, updates
  `render-manifest.json` after each tile, runs `--jobs` OS threads (1 to 64)
  each with its own wgpu instance, and can stitch a mosaic PNG. Single-machine
  only: no cross-machine queue, no partial-tile resume and no automatic retry.
- **CLI and MCP**: new top-level `tile` command with `build`, `split`, `combine`
  and `render` (24 top-level commands); 4 new MCP tools `terrane_tile_build`,
  `terrane_tile_split`, `terrane_tile_combine` and `terrane_tile_render`
  (42 tools total); `terrane_export` extended with the six raster formats and
  GeoTIFF arguments; batch `tile` jobs.
- **Docs and showcase**: new `docs/INTERCHANGE.md`; README, SPEC, DECISIONS
  (D44 to D47), CLI, MCP, PERFORMANCE and ROADMAP updated; 3 new showcase
  renders (`tiled-world.png`, `tiled-mosaic.png`, `geotiff-map-preview.png`,
  43 total); `scripts/bench-interchange.sh` wired into `scripts/bench-all.sh`.

### Changed

- Version 0.7.0 across the workspace. `.terrane` stays at v5: v1 to v5 load
  and v5 is written; tile sets add a separate manifest, not a project format
  change.
- Roadmap split into stages: v0.7.0 shipped; v0.8.0 (wider erosion, WASM
  plugins, API stability) is next; v1.0.0 (stable format, full editor, signed
  installers with Homebrew and Scoop, hardware GPU performance suite) follows.

### Tests and limits

- 317 tests: 171 core, 55 CLI, 46 MCP, 17 render and 28 app. New tests cover
  EXR/TIFF/GeoTIFF headers and sample round trips with independent parsers,
  tile seamlessness against the full grid, determinism, split/combine with
  maps, CLI and MCP tile tools, and the render farm (resume, two jobs, mosaic).
- Only uncompressed scanline EXR and uncompressed classic TIFF are written; no
  compression, tiled EXR, BigTIFF or arbitrary EPSG codes. No external viewer
  or GIS tool was installed in the VM, so third-party application
  compatibility was not tested.
- Benchmarks ran on the Freebuff cloud VM (2 vCPU Ryzen 7 3800X, 3.8 GiB RAM,
  llvmpipe for renders); numbers are in `docs/PERFORMANCE.md`. macOS and
  Windows archives are built by CI but were not run in the VM; hardware GPU
  rendering is unverified.

## [0.6.0] - 2026-12-18

Sixth release: **Prompt to heightmap**.

### Added

- **Prompt plans** (`terrane-core::prompt`): a text description becomes a
  validated, deterministic `PromptPlan` (`format: "terrane-prompt"`,
  `version: 1`) holding disclosure, source, keywords, preset, metadata, a
  typed node graph, rivers, roads, mesh objects, splat materials, mask-driven
  splat weights and albedo layers. `PromptPlan::apply` evaluates the graph
  (generators, operations, hydraulic erosion, thermal erosion), carves rivers
  then roads with their masks, creates the normalized splat map and albedo
  layers, and places the objects. Nothing is written or applied until a caller
  accepts the plan.
- **Offline keyword fallback**: whole-word keyword rules map descriptions to
  eight new prompt-friendly presets (`prompt_presets`): `mountain-river`,
  `alpine-peaks`, `desert-dunes`, `coastal-cliffs`, `rolling-road`,
  `volcanic-crater-lake`, `rolling-hills` and `canyon`. Rules add a river
  (with its mask) for river/stream/valley words, a road (with its mask) for
  road/pass words, and a watchtower, lighthouse or cabin object for those
  words. The same text and seed always produce the same plan. It works with
  zero network and zero model, and says in the plan disclosure that offline
  keyword rules were used. It is simple keyword matching, not language
  understanding.
- **Optional local model path**: an explicitly configured OpenAI-compatible
  HTTP endpoint on loopback only (`http://localhost`, `127.0.0.0/8` or
  `[::1]`). The model replies with a preset choice plus parameters or a full
  `terrane-graph`; Terrane validates the reply into the same plan shape. The
  choice of local server and model is yours (for example llama.cpp or Ollama).
  There is no bundled model, no API key handling, no environment variable
  configuration and no default endpoint. HTTPS, LAN and internet hosts are
  rejected before a socket is opened. Errors are reported clearly; an offline
  plan is not substituted silently. A mock loopback server is included as
  `crates/terrane-core/examples/mock_local_model.rs`; the model path was tested
  against mocks only, not against a real local model, and no model quality is
  claimed.
- **Clear disclosure**: every plan carries `source` (`offline` or `model`),
  optional `model` and `endpoint`, and a plain `disclosure` sentence. CLI,
  MCP and editor output show it; model plans name the model and endpoint, and
  offline plans state that no model was used and no network call was made. A
  CLI test starts a loopback listener, sets common model environment variables
  for the child process and proves that the default prompt path opens zero
  connections.
- **CLI**: new top-level `prompt` command (23 total) with `--text`, `--seed`,
  `--offline`, `--model-endpoint`, `--model`, `--apply`, `--out`, `--size`,
  `--width`, `--height` and `--json`. Preview is the default and writes no
  files; `--apply` requires `--out`. Batch jobs accept `cmd: "prompt"`.
  `presets` lists the eight prompt presets.
- **MCP**: two new tools (38 total): `terrane_prompt_propose` (preview only,
  no writes) and `terrane_prompt_apply` (builds and saves the project), plus
  `prompt_presets` in `terrane_list_presets`.
- **Editor Prompt panel**: top-bar `Prompt` button, typeable description, seed
  stepper, Propose/Enter, Accept, Edit (new seed) and Reject/Esc. The panel
  shows disclosure, preset, seed, keywords, counts and every step. Proposing
  changes nothing; Accept applies the plan as one undo step (redo works); Edit
  advances the seed and proposes again; Reject clears the proposal. Model
  endpoints are optional, loopback-only and never read from the environment.
  Snapshot flags: `--prompt-panel`, `--prompt TEXT`, `--prompt-seed N`,
  `--prompt-model-endpoint URL`, `--prompt-model NAME`.
- **Showcase renders**: four new renders (40 total): `prompt-mountain-river.png`,
  `prompt-desert-dunes.png`, `prompt-road-pass.png` and `editor-prompt.png`.
- **Docs and benchmarks**: new `docs/PROMPT.md`; README, SPEC, DECISIONS, BRAND,
  CLI, MCP, PERFORMANCE, CONTRIBUTING and ROADMAP updated; `scripts/bench-prompt.sh`
  wired into `bench-all.sh` with offline and mock-model timings on the VM.

### Changed

- Workspace version is 0.6.0. `.terrane` stays v5: v1 to v5 files load and
  v5 is written, with no payload change. Prompt plans add no project fields.
- 296 tests (156 core, 52 CLI, 43 MCP, 17 render, 28 app), fmt and clippy clean.

### Limits and what was not verified

- The local model path was tested against mock loopback OpenAI-compatible
  servers only. No real llama.cpp, Ollama or other local model was downloaded or
  run in the VM, and no model reply quality is measured or claimed.
- Offline rules are fixed keyword matches with a small vocabulary. They do not
  understand arbitrary language and fall back to rolling hills.
- Prompt timings are single runs on the Freebuff cloud VM (2 vCPU, 3.8 GiB,
  no hardware GPU); no hardware GPU timings are claimed. Render timings use
  llvmpipe software Vulkan only.
- The editor Prompt panel was verified by unit tests, snapshot argument tests,
  the Xvfb smoke test and the offscreen `editor-prompt.png` snapshot; it was
  not opened as an interactive window on a desktop. The editor is source-only
  and not in the release archives.
- macOS arm64 and Windows binaries are built by CI but were not run in this
  VM. Linux was run.
- Still not built: EXR/TIFF exports, constructive solid geometry
  (union/subtract) for mesh objects, erosion masks that protect roads and
  rivers, a normal-map generator, STL import and signed installers.

## [0.5.0] - 2026-12-18

Fifth release: **Mesh, road and river carving**.

### Added

- **River carving** (`terrane-core::carve`): river specs with a polyline of
  normalized `0..=1` points, width, depth, bed slope, meander amplitude,
  meander frequency and seed, bank falloff and flow-aligned bed detail.
  Channels are carved smoothly from the terrain height at the first point,
  with deterministic flow-aligned ripples on the bed and smoothstep banks.
  Rivers only cut, multiple rivers carve in order, disabled rivers stay
  stored and are skipped, and an optional combined carved-river mask layer is
  returned (`1` in the channel, fading over the banks).
- **Road carving** (`terrane-core::carve`): road specs with a polyline,
  width, shoulder, cut/fill/both mode, max cut and fill slopes, crown and
  profile smoothing. A smoothed centreline profile lays a crowned road
  surface across the width, blends shoulders, and applies slope-limited cut
  and fill side slopes. `cut` never raises and `fill` never lowers; an
  optional combined road mask is returned.
- **Mesh objects** (`terrane-core::objects`): boxes, cylinders, cones and
  imported Wavefront OBJ meshes (vertices and triangles embedded in the
  project) placed with normalized position, yaw rotation, uniform scale,
  snap-to-terrain and vertical offset. Helpers list, validate, move and remove
  objects, build world-space meshes in export and renderer coordinates, parse
  OBJ files (`v`/`f` with UV/normal tokens, negative indices and polygon
  fans), and compute a footprint mask for the editor.
- **`.terrane` format v5**: optional `rivers`, `roads` and `objects` arrays in
  the JSON header with the v4 payload unchanged. Version 1, 2, 3 and 4 files
  still open and rewrite as v5; headers older than v5 with the new arrays are
  rejected and all new fields are validated.
- **Scene mesh export**: `export_obj_scene` and `export_stl_scene` write the
  terrain plus every stored mesh object in world coordinates (OBJ `o terrain`
  followed by one `o <name>` group per object with face normals; STL appends
  object triangles to the same binary mesh). `export_obj` and `export_stl`
  stay terrain-only wrappers.
- **Offscreen renderer**: mesh objects are composited with correct depth
  against the ray-marched terrain. The terrain shader writes perspective
  fragment depth into a depth attachment; objects draw in the same pass with
  flat face normals, sun and ambient shading, haze, ACES tone mapping and
  gamma. `RenderOptions.objects`, `RenderObject` and `objects_from_meshes`
  expose this to callers.
- **CLI**: three new top-level commands (22 total): `river carve|list|remove`,
  `road carve|list|remove` and `object add|list|move|remove`. `info` reports
  rivers, roads and objects; `export` includes stored objects in OBJ/STL by
  default with `--no-objects` to omit them; `render` passes stored objects to
  the renderer; `batch` accepts the new subcommand jobs; `presets` adds river,
  road and object presets.
- **MCP**: 10 new tools (36 total): `terrane_river_carve`, `terrane_river_list`,
  `terrane_river_remove`, `terrane_road_carve`, `terrane_road_list`,
  `terrane_road_remove`, `terrane_object_add`, `terrane_object_list`,
  `terrane_object_move` and `terrane_object_remove`, with full JSON schemas.
  `terrane_info` reports v5 summaries, and `terrane_export`/`terrane_render`
  include stored objects.
- **Editor**: River and Road path tools with carve parameter rows and Finish,
  Undo point and Cancel actions; an Objects panel for adding box, cylinder and
  cone primitives, importing OBJ by path, selecting, placing, moving,
  rotating, scaling, offsetting, snapping and removing objects; River, Road
  and Objects viewport views; undo/redo snapshots include rivers, roads and
  objects; snapshot flags `--view river|road|objects`, `--tool
  river|road|object` and `--objects-panel`.
- **Renders and benchmarks**: new showcase renders `river-carved.png`,
  `road-over-hill.png`, `objects-terrain.png`, `mask-river.png`,
  `mask-road.png`, `editor-river.png`, `editor-road.png` and
  `editor-objects.png` (36 images total); new `scripts/bench-carve.sh` wired
  into `scripts/bench-all.sh`; VM numbers recorded in `docs/PERFORMANCE.md`.
- **Docs**: README, ROADMAP, SPEC, DECISIONS, CLI, MCP, PERFORMANCE, BRAND and
  CONTRIBUTING updated for 0.5.0.

### Changed

- Project files are written as v5; v1 to v4 files open unchanged and rewrite
  as v5 on the next save.
- `terrane info` and `terrane render --json` report the new counts, and CLI/MCP
  descriptions and help text refer to v5.
- Tests: 268 total (145 core, 45 CLI, 39 MCP, 17 render, 22 app), including
  new core carve and object suites and new CLI, MCP, render and editor tests.

### Limits

- The macOS arm64 and Windows x86_64 binaries are built by CI but not run on
  the build VM. Binaries are not code-signed or notarised.
- No hardware GPU timings were measured; all render and editor numbers come
  from Mesa lavapipe (llvmpipe) on the Freebuff cloud VM (2 vCPU Ryzen 7
  3800X, 3.8 GiB RAM).
- The editor is verified by the Xvfb windowed smoke test in CI and offscreen
  snapshots on llvmpipe; it has not been tried by hand on a desktop or on a
  physical GPU. The editor stays source-only and is not in the archives.
- Mesh objects are primitives and imported OBJ only: no CSG subtract/union,
  no STL import, no per-object materials, and the editor's live 3D viewport
  does not draw object geometry (its Objects view shows footprints; use
  `terrane render` for object renders). Wireframe renders do not draw objects.
- River and road carving are one-pass heightfield edits; `remove` deletes the
  stored spec without restoring terrain, and erosion masks that protect
  carved roads and rivers do not exist yet.
- Prompt-to-heightmap tools, EXR/TIFF exports and a normal-map generator are
  not built yet (v0.6.0 "Prompt to heightmap" is next).

## [0.4.0] - 2026-12-18

Fourth release: **Texture and colour splatting**.

### Added

- **Albedo layer stack**: ordered colour layers stored in the project, bottom
  to top, each with opacity, blend mode (`normal`, `multiply`, `add`, `screen`,
  `overlay`), an optional mask (`mask` layer or `splat` material weight) and an
  enabled flag. Layer kinds: `colour`, `slope` (min/max angle in degrees),
  `height` (low/high normalized bounds), `noise` (fBm seed, frequency, octaves,
  lacunarity, gain, two colours), `splat_mask` (one splat material's weight
  times a colour) and `texture`. Every layer is evaluated per cell and cells
  are independent, so bakes are deterministic for any thread count.
- **PNG texture import**: textures are loaded as RGBA8 (gray, RGB, RGBA and
  palette PNGs, 8 or 16 bit; 16-bit uses the high byte), stored in the project
  with a name and kind (`albedo`, `roughness`, `normal`), and referenced by
  texture layers or material channels. Mapping parameters: `tiling` (repeats
  across the tile), `scale` (extra zoom), `rotation_deg`, and `triplanar`
  (top projection on flat ground blended with X and Z side projections by
  normal weight on slopes; `planar` disables it). Bilinear sampling with
  clamp-to-edge at texel edges and repeat wrapping across tiles.
- **Material channels**: roughness (`base`, optional roughness texture,
  `strength`) and normal (optional normal texture, `strength`) settings plus
  baked grid-resolution albedo, roughness and normal maps. The offscreen
  renderer and the editor's live terrain shader blend them: baked albedo is the
  surface colour, roughness scales specular strength and power, and the normal
  map perturbs the shading normal (0.5 neutral leaves it unchanged). Projects
  without material data render exactly as before.
- **Colour-map bake and export**: `bake_color` produces RGB8 albedo, float
  roughness and RGB8 normal at grid resolution. PNG export writes
  `<prefix>-albedo.png`, `<prefix>-roughness.png` and `<prefix>-normal.png`.
  The colour map is also available through the existing `maps` command
  (`--maps albedo`, aliases `baked`, `material`; included by default when the
  project has albedo layers or a splat map) and `export --format png8 --map
  albedo`.
- **CLI**: new top-level commands `texture` (`import`, `list`), `albedo`
  (`layer`, `list`, `roughness`, `normal`, `clear`) and `bake`, for **19
  top-level commands**. `texture`, `albedo` and `bake` work in batch jobs.
  `render` bakes material channels and passes them to the renderer; `info`
  reports format version 4, texture metadata and the albedo stack.
- **MCP**: eight new tools, `terrane_texture_import`, `terrane_texture_list`,
  `terrane_albedo_layer`, `terrane_albedo_list`, `terrane_albedo_roughness`,
  `terrane_albedo_normal`, `terrane_albedo_clear` and `terrane_bake`, for **26
  tools** total. `terrane_info` reports format version 4, textures and albedo.
- **Editor**: `COLOUR / TEXTURE` panel with add colour layer, layer cycle,
  blend cycle, opacity and roughness controls, enable/disable, remove, add
  texture layer from stored textures and cycle a layer's texture; bake used for
  the Texture view; Texture viewport view (key V cycles Terrain, Mask, Splat,
  Texture) showing the baked albedo colour map; Terrain and Shaded views use
  the material channels when the project has them; colour layer and texture
  edits are in the undo stack and saved in the project. New snapshot flag
  `--colour-layer NAME`; `--view texture` works with `--open`.
- **`.terrane` format v4**: optional `textures` metadata (name, kind, width,
  height) and `albedo` config (layers and channel settings) in the JSON header,
  with each texture's raw RGBA8 bytes after the float channels in header order.
  Version 1, 2 and 3 files open unchanged and rewrite as v4; schema in
  `docs/SPEC.md`, choices in `docs/DECISIONS.md` D28 to D34.
- **Showcase**: new renders in `examples/renders` from the release binary:
  `bake-colour.png`, `bake-roughness.png`, `textured-terrain.png`,
  `textured-closeup.png`, `editor-texture.png` and `editor-textured.png`; all
  22 earlier renders kept and regenerated, 28 renders in total, all produced by
  `scripts/build-showcase.sh`.
- **Benchmarks**: `scripts/bench-textures.sh` (included in
  `scripts/bench-all.sh`) measures texture import, each albedo layer kind,
  channel settings, bake, deterministic repeat, v4 load, material render and
  editor preview on the same Freebuff cloud VM (2 vCPU Ryzen 7 3800X, 3.8 GiB
  RAM, llvmpipe); numbers in `docs/PERFORMANCE.md`.
- **Tests**: **236 tests** across the workspace (213 existing plus 23 new, with
  existing version assertions updated): core 130, CLI 39, MCP 36, render 14,
  app 17. New coverage includes texture import and sampling, layer validation,
  every layer kind, blend modes, layer masks, roughness and normal channels,
  bake determinism, PNG export, v3 to v4 rewrite, CLI/MCP commands and editor
  colour/texture editing with undo.

### Changed

- Workspace, crate, CLI, MCP server and editor versions are **0.4.0**.
- `.terrane` files are format version 4; v1, v2 and v3 files open and rewrite
  cleanly as v4.
- `terrane info --json` adds `textures` and `albedo` (`layers`, `roughness`,
  `normal`) and reports `format_version` 4.
- `terrane render --json` adds `material` (`true` when baked material channels
  were passed to the renderer). `terrane maps` default output includes
  `albedo.png` when the project has albedo layers or a splat map, so map
  counts stay the same for projects without them.
- Counts: 236 tests, 19 top-level CLI commands, 26 MCP tools, 5 crates,
  28 showcase renders.

### Notes

- The editor stays source-only in the prebuilt archives; the Linux archive
  contains `terrane`, `terrane-mcp`, `LICENSE` and `README.md`.
- Not in 0.4.0: road and river carving, mesh objects, prompt tools and EXR/TIFF
  exports. Those are later milestones in `docs/ROADMAP.md` (v0.5.0 is next).
- Normal maps are imported and blended in the renderer, but there is no normal
  map generator in 0.4.0; roughness and normal textures are supplied as PNGs.
  Triplanar blending is a weighted normal blend, not a full tangent-space
  triplanar normal reconstruction.
- macOS arm64 and Windows x86_64 binaries are built by CI but not run on the
  build VM. No hardware GPU timings were measured; all renderer, editor and
  preview numbers are llvmpipe software Vulkan on the 2-vCPU VM. The editor
  window is verified by the Xvfb smoke test in CI and offscreen snapshots; the
  editor was not run by hand on a desktop or on macOS/Windows.
- Texture data is stored uncompressed in `.terrane` files (three 1024x1024
  textures add about 12 MiB), and the editor imports textures only through
  projects prepared with the CLI or MCP; there is no file picker in the editor.

## [0.3.0] - 2026-12-18

Third release: **Masks and splat maps**.

### Added

- **Editable mask layers**: named float32 grids in `0..=1` stored in the
  project and editor, with seven deterministic generators: **slope, height,
  curvature, flow, wetness, noise, painted**. Flow and wetness use stored
  erosion maps when present and a deterministic D8 fallback otherwise.
- **Mask operations**: combine (add, multiply, min, max, subtract, screen),
  invert, blur, erode/dilate (min/max filters) and levels, in `terrane-core::mask`
  and the node graph.
- **Mask inputs** on generator, operation, hydraulic erosion and thermal
  erosion nodes (new `mask_field` port type): masks limit where generators
  apply, where operation results blend in, and where erosion and deposition
  happen. Direct CLI flags (`--mask-png` on `gen`; `--mask` on `erode` and
  `thermal`) use the same deterministic core functions; mask 0 leaves heights
  unchanged and mask 1 matches the unmasked run.
- **Splat maps**: per-material float32 weight planes normalized per cell.
  Assign weights from masks or constants, paint weights, and export one 8-bit
  grayscale PNG per material plus a combined 8-bit RGB preview.
- **CLI**: new top-level commands `mask` (`generate`, `op`, `paint`, `export`,
  `list`) and `splat` (`assign`, `paint`, `export`, `list`), for **16 top-level
  commands**. `mask`/`splat` work in batch jobs; `info` reports format version
  3, masks and splat materials.
- **MCP**: six new tools, `terrane_mask_generate`, `terrane_mask_op`,
  `terrane_mask_paint`, `terrane_splat_assign`, `terrane_splat_paint` and
  `terrane_splat_export`, for **18 tools** total. Graph runs, erosion, thermal
  and brush MCP tools preserve masks and splat data.
- **Editor**: mask and splat state with undo/redo; Mask and Splat brush tools
  (keys 6 and 7); generate/edit mask nodes; assign and paint material weights;
  Terrain/Mask/Splat viewport views (key V) with mask/splat overlays in the
  terrain shader; a `MASKS / SPLATS` panel. New snapshot flags `--view`,
  `--mask-name` and `--material`. The default project now has three mask
  layers, a four-material splat map and a height mask limiting hydraulic
  erosion.
- **`.terrane` format v3**: masks and splat planes are stored as float32
  payload channels (`mask:<name>`, `splat:<material>`) with ordered metadata in
  the JSON header. Version 1 and 2 files open unchanged and rewrite as v3;
  schema in `docs/SPEC.md`, choice in `docs/DECISIONS.md` D22.
- **Showcase**: new release-binary renders in `examples/renders`:
  `mask-slope.png`, `mask-flow.png`, `mask-wetness.png`, `mask-snowline.png`,
  `splat-grass.png`, `splat-rock.png`, `splat-snow.png`, `splat-preview.png`,
  `splat-terrain.png`, `editor-mask.png` and `editor-splat.png`; existing
  renders kept and all generated by `scripts/build-showcase.sh`.
- **Benchmarks**: `scripts/bench-masks.sh` measures mask generators, all mask
  operations, masked hydraulic and thermal erosion, splat export and editor
  mask/splat painting on the same Freebuff cloud VM (2 vCPU Ryzen 7 3800X,
  3.8 GiB RAM, llvmpipe); numbers in `docs/PERFORMANCE.md`.
- **Tests**: **213 tests** across the workspace (190 existing plus 23 new):
  core 121, CLI 34, MCP 33, render 11, app 14. New coverage includes every
  mask generator and operation, mask inputs on generator/operation/erosion/
  thermal, splat normalization and 8-bit PNG export, v2 to v3 round trips,
  graph mask nodes, editor mask/splat editing and view modes, CLI and MCP.

### Changed

- Workspace, crate, CLI, MCP server and editor versions are **0.3.0**.
- `.terrane` files are format version 3; v1 and v2 files still open and rewrite
  cleanly as v3.
- `terrane info --json` adds `masks` and `splat`; graph summary `node_types`.
- Counts: 213 tests, 16 top-level CLI commands, 18 MCP tools, 5 crates.

### Notes

- The editor stays source-only in the prebuilt archives; the Linux archive
  contains `terrane`, `terrane-mcp`, `LICENSE` and `README.md`.
- Not in 0.3.0: textures, colour splatting layers, road/river carving, prompt
  tools and EXR/TIFF exports. Those are later milestones in `docs/ROADMAP.md`.
- macOS arm64 and Windows x86_64 binaries are built by CI but not run on the
  build VM. No hardware GPU timings were measured; all renderer, editor and
  painting numbers are llvmpipe software Vulkan on the 2-vCPU VM. The editor
  window is verified by the Xvfb smoke test in CI; the editor was not run by
  hand on a desktop or on macOS/Windows.

## [0.2.0] - 2026-12-18

Second release: **Interactive editor and node graph**.

### Added

- **Native editor** (`terrane-app`, new fifth workspace crate): a winit 0.30 +
  wgpu 0.20 desktop window with a custom immediate-mode Meridian UI (dark
  panels, built-in 5x7 bitmap font, drawn icons, no emoji or typed glyphs).
  Top bar with New, Open, Save, Clear, Undo, Redo, Shade and Eval; left tool
  and parameter panel; live shaded terrain viewport with orbit camera,
  right-drag pan and wheel zoom; right node graph panel. Default window
  1440x900, honest minimum 960x640 with no overlapping panels.
- **Node graph**: generator, scalar, mask, operation, erosion, thermal and
  output nodes with typed ports (`heightfield`, `scalar`, `mask`), typed port
  dots, bezier links, add from palette, select, drag to move, connect,
  disconnect, delete, and parameter editing. Evaluation goes through one
  `terrane-core::graph::NodeGraph::run` used by the editor, CLI and MCP, so
  results match the CLI bit for bit. The default eight-node demo graph combines
  fBm and ridged generators, blend, curve, autolevel, hydraulic erosion
  (30,000 droplets) and thermal erosion (12 iterations, strata 9).
- **Undo and redo** (Ctrl+Z, Ctrl+Shift+Z / Ctrl+Y) for graph edits, node
  moves, brush strokes and Clear; a drag is one undo step, history capped at
  32 snapshots.
- **Brush tools** on the viewport: raise, lower, smooth and flatten with
  radius and strength, deterministic in `terrane-core::brush`, with an
  on-screen brush ring; one drag is one undoable edit. Formula in SPEC.md.
- **`.terrane` format v2**: same preamble, payload and CRC32 as v1, with an
  optional `graph` object in the JSON header. Version 1 files load unchanged
  and rewrite as v2; the editor adds a minimal starter graph to v1 files and
  says so. Graph schema is documented in `docs/SPEC.md` section 2.1 and the
  choice is recorded in `docs/DECISIONS.md` (D17).
- **CLI**: new commands `graph validate`, `graph run` and `brush`, for 14
  top-level commands (`graph` has two subcommands). `graph run` saves a v2
  project with the graph embedded; `graph validate` exits 1 and lists errors;
  `brush` keeps an embedded graph; `info` reports `format_version` and a graph
  summary; batch plans accept `graph` (`action: validate|run`) and `brush`
  jobs.
- **MCP**: three new tools, `terrane_graph_validate`, `terrane_graph_run` and
  `terrane_brush`, for 12 tools total. Graph tools accept a `graph` object,
  `graph_path` or `input` project. `terrane_info` now reports
  `format_version` and graph summary. Schemas and docs in `docs/MCP.md`.
- **Realtime preview**: reduced-resolution terrain render (0.4 scale) while
  orbiting or dragging, then a refine step (0.65) and full resolution when
  idle. `--snapshot` renders the full UI offscreen with wgpu (works headless
  on llvmpipe); `--bench-preview` measures the preview stages; `--smoke
  --frames N` opens the real window, renders frames, tests a brush dab and
  undo, and exits with JSON.
- **Showcase**: three new editor images in `examples/renders` (`editor.png`,
  `editor-graph.png`, `editor-min.png`) rendered by the release binary through
  `scripts/build-showcase.sh`; the README hero is the editor. The manual
  Showcase workflow commits them with the existing renders.
- **Tests**: 190 tests across the workspace (157 existing plus 33 new: graph
  validation/evaluation determinism, project v1/v2 round trips, brush
  operations, undo/redo, editor save/reopen, CLI graph/brush/batch, MCP graph
  and brush tools, layout/no-overlap and font checks).
- **CI**: windowed editor smoke test under Xvfb (`terrane-app --smoke --frames
  3 --backend vulkan`) and an offscreen editor snapshot check on ubuntu-24.04
  with lavapipe, in addition to fmt, clippy, tests and renders.
- **Docs and benchmarks**: `scripts/bench-editor.sh`; new VM-labelled editor,
  graph and brush numbers in `docs/PERFORMANCE.md`; updated SPEC, DECISIONS,
  CLI, MCP, BRAND and CONTRIBUTING.

### Changed

- Workspace, crate, CLI, MCP server and editor versions are 0.2.0.
- `.terrane` files written by `new`, `gen`, `erode`, `thermal`, `set-meta`,
  `graph run` and `brush` are format version 2. Files without a graph are
  otherwise identical to v1, and v1 files still open.
- `terrane info --json` adds `format_version` and `graph`.
- The test count in docs is now 190 (CLI 29, MCP 30, render 11, core 111,
  app 9); the CLI has 14 top-level commands and the MCP server 12 tools.

### Notes

- Editor limits: the editor is one window on one machine (the headless VM with
  llvmpipe); the windowed path is exercised by the CI smoke test under Xvfb,
  and the editor is not included in the prebuilt archives in this release
  (build it with `cargo build --release -p terrane-app`).
- macOS and Windows binaries are built by CI but not run on the build VM; no
  hardware GPU timings were measured. All renderer and preview numbers are
  llvmpipe software Vulkan on a 2-vCPU VM.
- Not in 0.2.0: masks as generators/editing data, splat maps, textures, road
  or river carving, prompt tools and EXR/TIFF exports. Those belong to later
  milestones in `docs/ROADMAP.md`. The mask and scalar node kinds in the graph
  are constant numeric inputs only.
- The release archives keep the 0.1.0 layout (`terrane`, `terrane-mcp`,
  `LICENSE`, `README.md`).

## [0.1.0] - 2026-12-18

First public release: **Heightfield core and erosion**.

### Added

- **Heightfields**: dense float32 grids from 16x16 up to 8192x8192, deterministic
  seeds, metadata (name, world size in metres, height scale, sea level, seed) and
  a native `.terrane` v1 file format: `TERRANE\0` magic, version, length-prefixed
  JSON header, little-endian f32 payload (height plus optional erosion,
  deposition, flow and wetness channels) and a CRC32 checksum. Older versions,
  unsupported channels, truncated payloads and checksum mismatches return clear
  errors instead of panics.
- **Procedural generators**: gradient fBm, ridged multifractal, billow, domain
  warp, island mask (radial or noise-based), terraces and gradient. All run on
  every CPU core and give bit-identical output for any thread count.
- **Operations**: add, multiply, blend, min, max, clamp, curve, levels, invert and
  autolevel, applied as a JSON pipeline (`--ops` or `--ops-file`).
- **Hydraulic erosion**: wave-batched droplet simulation with inertia, sediment
  capacity, erosion rate, deposition rate, evaporation, gravity, minimum slope,
  brush radius, seed, maximum steps and wave size. Turbulence is seeded per
  droplet; there is no grid-axis bias. Erosion, deposition, flow accumulation and
  wetness maps are stored in the `.terrane` file and exposed by CLI and MCP.
  Output is bit-identical for any thread count; `wave_size` only changes batching.
- **Thermal erosion**: talus-angle relaxation with optional rock hardness from a
  grayscale PNG or procedural strata layers, so hard beds show as cliffs and
  ledges.
- **Maps and exports**: 16-bit grayscale PNG heightmaps, 8-bit PNG maps for
  shaded relief, colour, flow, erosion, deposition and wetness (colour ramps by
  default, grayscale with `--grey`), RAW R16 and R32, OBJ and binary STL meshes
  with explicit vertex stride or automatic stride for large grids.
- **Offscreen renderer** (`terrane-render`, wgpu 0.20): hillshade lighting,
  raymarched terrain self-shadow, horizon-based ambient occlusion, elevation /
  slope / curvature materials (rock, grass, sand, snow, sediment, water), open
  sea for island terrains, wireframe mode, haze and exposure controls. Runs
  headless on Mesa lavapipe (llvmpipe) with no display.
- **CLI** (`terrane`): `new`, `gen`, `erode`, `thermal`, `info`, `maps`, `export`,
  `render`, `set-meta`, `batch`, `mcp` and `presets`, with `--json` output on every
  command, runnable presets (alpine, island, canyon, badlands, dunes) and clear
  error messages.
- **MCP server** (`terrane mcp` or `terrane-mcp`): newline-delimited JSON-RPC 2.0
  over stdio with `initialize`, `ping`, `tools/list` and `tools/call`. Nine tools
  with JSON input schemas cover presets, generation, hydraulic and thermal
  erosion, info, metadata, maps, export and rendering (render returns JSON plus a
  base64 PNG).
- **Tests**: 157 tests across the workspace (core determinism, format corruption,
  erosion and thermal sanity, maps and meshes, CLI, MCP protocol, renderer).
- **Showcase**: eight renders in `examples/renders` produced by
  `scripts/build-showcase.sh` with the release binary.
- **Benchmarks**: `scripts/bench-core.sh`, `scripts/bench-render.sh` and
  `scripts/bench-all.sh`, with results recorded in `docs/PERFORMANCE.md`.
- **Docs**: README, `docs/SPEC.md`, `docs/ROADMAP.md`, `docs/DECISIONS.md`,
  `docs/CLI.md`, `docs/MCP.md`, `docs/PERFORMANCE.md`, `docs/CONTRIBUTING.md` and
  `docs/BRAND.md` (Meridian palette).
- **CI and release workflows**: `ci.yml` (fmt, clippy, tests, headless render
  smoke), `release.yml` (Linux x86_64, macOS arm64 and Windows x86_64 archives,
  source archive, `.sha256` files, `SHA256SUMS.txt`, release notes extracted from
  this file) and a manual `showcase.yml`.

### Notes

- The interactive editor is not part of this release. It is planned for a later
  version; see `docs/ROADMAP.md`. The crate layout leaves room for a future
  `terrane-app` crate.
- Measured numbers come from a 2-vCPU cloud VM using llvmpipe (software Vulkan).
  Hardware GPU timing and the macOS and Windows binaries were not run on the
  build VM; see `docs/PERFORMANCE.md`.
- No prebuilt binaries were code-signed or notarised.

[0.4.0]: https://github.com/opencodepers/terrane/releases/tag/v0.4.0
[0.3.0]: https://github.com/opencodepers/terrane/releases/tag/v0.3.0
[0.2.0]: https://github.com/opencodepers/terrane/releases/tag/v0.2.0
[0.1.0]: https://github.com/opencodepers/terrane/releases/tag/v0.1.0
