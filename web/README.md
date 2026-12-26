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
  release build is 1,259,385 bytes (1,230 KB), SHA-256
  `961aff167dc6b68597f65e8a6abe9b171f37af2893b2a292cc5aff2498481fed`; the live Pages build is
  1,390,404 bytes (SHA-256 `1e08d9e09f88438c5630c18225e181b0730e7b288352a597f65b712cc12c0449`; the CI Pages toolchain builds a larger wasm
  than this local release build).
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
  open project) schedules a save of the worker's session (current terrain plus
  undo/redo snapshots, each encoded and stored separately) to the active named
  IndexedDB slot, and a reload restores it. Slots are picked by name, renamed,
  created from the current terrain and deleted; a slot can be exported to a
  `.tses` file and imported back through the worker's validator; see "Local
  persistence" below.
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
**20 bytes/cell** with maps. Local slots store snapshots one at a time, so the
largest temporary encode copy is one snapshot (80 MiB at 2048×2048); the grid
plan keeps a conservative **128 MiB working allowance** (also the single-blob
cap for `.tses` export/import, `MAX_SESSION_BYTES`).

**Planned worst case** = current project with all five maps + `undoLimit`
map-bearing snapshots (raw arrays) + the 128 MiB working allowance:

| Grid | Cells | One project with maps (24 B/cell) | Projects in the worst case | Raw snapshots | + 128 MiB encode copy = planned worst case | Measured wasm peak |
| --- | --- | --- | --- | --- | --- | --- |
| 1024×1024 | 1,048,576 | 24 MiB | 5 (undo limit 4) | 120 MiB | 248 MiB | not measured |
| 2048×2048 | 4,194,304 | 96 MiB | 5 (undo limit 4) | 480 MiB | 608 MiB | **675.1 MiB** (707,854,336 bytes) in 1.3.0-web.6; 674.6 MiB in 1.3.0-web.5 |
| 4096×4096 | 16,777,216 | 384 MiB | 5 (undo limit 4) | 1,920 MiB | 2,048 MiB | refused before allocation |

(MiB = 1,048,576 bytes.) These are raw array bytes; the wasm allocator and
temporary encode/decode copies add overhead.

**Measured 2048×2048 peak (check run, 1.3.0-web.6):** a page reload gave a
fresh Web Worker, whose high-water mark of
`WebAssembly.Memory.buffer.byteLength` is sampled after every worker call.
After the reload restored the saved eroded 2048² session (2 undo snapshots),
six brush dabs pushed the two older height-only snapshots out of the
4-snapshot undo stack, leaving four map-bearing undo snapshots. The peak wasm
linear memory was **675.1 MiB (707,854,336 bytes)**, 67.1 MiB above the 608 MiB
plan because of wasm allocator overhead, the one-snapshot encode copy and
worker input/output buffers, and below the 1,024 MiB budget. The save stored
**419,431,640 bytes = 83,886,328 current + 4 × 83,886,328 undo** snapshots
(400.0 MiB), with **0 dropped**; snapshot encode took 1,332 ms and IndexedDB
writes 6,279 ms; a reload restored all four undo snapshots in 2,177 ms. JS
heap is sampled at checkpoints with `performance.memory` only (136.6 MiB in
that sample) and is not a tracked peak; GPU buffers, the browser process and
non-wasm memory are not counted. (1.3.0-web.5 measured 674.6 MiB, but its
128 MiB local-slot cap dropped all four snapshots when saving.)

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
the plan rather than attempted; 8192×8192 stays closed too. Local slots use a
512 MiB budget and store snapshots separately; a session over budget is
refused before encoding and keeps the last saved session (see below).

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
- **Export session** downloads the active session as one `TSES` blob
  `terrane-session-slot<N>-<W>x<H>.tses` (single-blob cap **128 MiB**);
  **Import session** reads a `.tses` file, validates it through the worker's
  `tw_session_load` (magic, version, header, snapshot lengths, grid limits,
  trailing bytes) and restores terrain and undo into the active slot. Invalid
  or truncated files show an error and leave the current terrain and slots
  untouched. A 2048×2048 session with four map-bearing undo snapshots (about
  400 MiB) is refused for `.tses` export with a message while its local slot
  still stores and restores it.
- Stored snapshot sizes: a 1024² height-only snapshot is 4 MiB and with maps
  20 MiB; a 2048² height-only snapshot is 16 MiB and with maps 80 MiB. A
  2048² terrain after erosion with two height-only undo snapshots stores
  117,441,176 bytes; with four map-bearing undo snapshots it stores
  419,431,640 bytes (400.0 MiB) and drops nothing.
- Measured in the check (1.3.0-web.6): 'Alpine ridge' (slot 1) held a 256²
  terrain A with 1 undo step (524,700 bytes) and 'Island' (slot 2) held a 128²
  island B (65,743 bytes); a reload restored the active slot by name
  ('Island', 128×128); picking 'Alpine ridge' by name restored 256×256 and its
  undo step in 149 ms and undo worked (sum 31,191.69 → 31,017.94); a duplicate
  name was refused; export produced `terrane-session-slot1-256x256.tses`
  (524,846 bytes, `TSES` magic); importing it into 'Island' restored 256×256
  with 1 undo (524,700 bytes stored); a garbage file and a truncated file
  were refused with "not a Terrane session blob" and "header is truncated"
  and the terrain stayed intact; saving the current terrain as new slot 4
  'Alpine copy' (524,700 bytes) survived a reload, deleting it switched to
  'Alpine ridge', and a reload restored 'Alpine ridge'; a legacy `current`
  TSES record (524,846 bytes) migrated to slot 1 'Slot 1' and restored
  256×256 with 1 undo and the same height sum.

## What is missing against the desktop app

Plainly: this browser build does not do the desktop's wgpu offscreen renderer
and tile farm, node graph editor, masks/splat/material layers, rivers/roads/
pads/protect masks, mesh objects with CSG, extended erosion processes,
plugins, EXR/TIFF/GeoTIFF/RAW/glTF export, OBJ/STL/glTF import, native file
dialogs, prompt plans, CLI or MCP server, grids above 2048×2048 (4096×4096 is
refused by the memory plan), wasm threads, a full project library beyond the
named browser-local slots, or local saves synced between browsers or devices
(named slots and `.tses` export/import files exist).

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
  four map-bearing undo snapshots was 675.1 MiB wasm linear memory.
- Multi-threaded wasm erosion: needs nightly `-Z build-std` + `rust-src` and
  `SharedArrayBuffer` with COOP/COEP headers, which GitHub Pages cannot send;
  the worker moves work off the main thread but the core is single-threaded.
- Undo history and terrains persist in this browser's IndexedDB in named
  slots (slots 1–3 plus extra named slots; 512 MiB budget each, priced before
  encoding so an over-budget session is refused and the last save kept) and
  slots can be moved as `.tses` files (single blob, 128 MiB cap). There is no
  full project library with folders/tags and no sync between browsers or
  devices. Undo keeps at most 8 steps (4 above 256×256).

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
a real page reload restores the terrain and undo stack from separate IndexedDB
snapshot records (256² and 2048², with all four map-bearing undo snapshots at
2048² stored and 0 dropped), that the 2048² memory test peaks at 675.1 MiB
wasm linear memory inside the 1,024 MiB budget, that 4096² is refused cleanly
in the normal browser and under a capped JS heap (`?grid=4096`), and that
named save slots (two named terrains, pick by name, rename, duplicate-name
refusal, new slot from the current terrain, delete, legacy migration), `.tses`
export/import and invalid-file refusal all work: **62/62 checks pass** (about
5 minutes on the check machine). Screenshots and `report.json` are in
[checks/](checks/report.json).

Numbers from the check run on this machine (headless Chromium, SwiftShader
software GL):

- Core `terrane-core` 1.3.0 in WebAssembly, local release 1,259,385 bytes,
  SHA-256 `961aff167dc6b68597f65e8a6abe9b171f37af2893b2a292cc5aff2498481fed`;
  live Pages build 1,390,404 bytes (SHA-256 `1e08d9e09f88438c5630c18225e181b0730e7b288352a597f65b712cc12c0449`, CI toolchain); opening
  grid 256×256 (65,536 cells), WebGL 2 (WebGL 1 fallback passes too).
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
- Named save slots in IndexedDB (slots 1–3 by default plus extra named slots;
  512 MiB budget each, priced before encoding so an over-budget session is
  refused and the last save kept; snapshots stored separately), active slot
  kept, plus `.tses` session export/import (single blob, 128 MiB cap); undo
  keeps 8 steps (4 above 256×256). No full project library with folders/tags
  and no shared/synced saves between browsers or devices.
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
- `src/persist.js` — IndexedDB (version 3) with named slots, generation-keyed
  snapshot records (`parts`), active-slot and name meta, legacy record
  migration, per-slot summaries, slot create/rename/delete and session clear;
  errors are returned to the page.
- `src/app.css` — layout, rail, status line and custom scrollbars.
- `src/icons.js`, `vendor/` — real Octicons, Primer CSS, Primer primitives and
  Noto fonts (copied from the repository's own web assets and Primer, MIT).
- `scripts/build-web.mjs`, `scripts/serve-web.mjs`, `scripts/check-web.mjs`.
- `checks/` — screenshots and `report.json` from the browser check.
