# Parity checklist

This is the honest feature checklist for Terrane 1.6.0 against the big terrain
tools (World Machine, Gaea, World Creator) and the EmberGen-style simulation
expectations users bring to terrain tools. **Yes** means implemented, tested and
documented in this repository; **No** means not built or not measured, and is
listed as a known gap. It is not a marketing comparison.

## Terrain generation and editing

| Capability | Status | Evidence |
| --- | --- | --- |
| Dense float32 heightfields, 16x16 to 8192x8192, deterministic seeds | Yes | `terrane-core::heightfield`, `generator`, tests in `tests/generator.rs`, `docs/SPEC.md` |
| fBm, ridged, billow, domain warp, island, terraces, gradient generators | Yes | `docs/SPEC.md` section 3, `terrane gen` |
| Add, multiply, blend, min, max, clamp, curve, levels, invert, autolevel operations | Yes | `docs/SPEC.md` section 3, `tests/generator.rs` |
| Node graph with generator, operation, erosion, process, plugin, mask, tile and output nodes | Yes | `terrane-core::graph`, `docs/SPEC.md` section 2.1, `tests/graph.rs`, `tests/graph_tile.rs` |
| Brush tools (raise, lower, smooth, flatten, erode/simulation, mask, splat paint) in CLI, MCP, desktop and web editor | Yes | `terrane brush` (`--tool erode`), `docs/SPEC.md` section 2.2, `crates/terrane-core/tests/brush.rs`, editor brush tests, `check-web.mjs` erosion brush checks |
| Baked mask/splat channels in height exports where the container allows; single-plane formats report dropped layers | Yes | `--bake-layers`, MCP `bake_layers`, `docs/INTERCHANGE.md`, `crates/terrane-core/src/interchange.rs` tests, CLI test, browser baked EXR/PNG16 checks; web combined export priced against the 1,024 MiB resident plan before allocation |
| Web save slots show mask and splat contents; large-grid save refusals shown as persistent alerts | Yes | slot metadata in `session_plan`, `web/src/persist.js`, slot cards and S2 InlineAlert in `web/src/app.js`, `crates/terrane-web` tests and `check-web.mjs` checks |
| Real-window pixel comparison at 1440×900 on Linux under Xvfb with a software rasterizer | Yes | `crates/terrane-app/tests/window_pixel.rs`, golden `window-1440x900-dark.png`, CI job `Window pixel baseline (Xvfb)`; software rasterizer (lavapipe/llvmpipe), not a GPU driver; see `docs/PLATFORMS.md` |
| Tiled large worlds, seamless borders, split/combine, resumable tile render farm | Yes | `terrane tile`, `tests/tile.rs`, `docs/INTERCHANGE.md` |
| Georeferenced GeoTIFF and EXR/TIFF 16/32-bit exports | Yes | `tests/interchange.rs`, `docs/INTERCHANGE.md` |

## Erosion and simulation

| Capability | Status | Evidence |
| --- | --- | --- |
| Hydraulic erosion with stored erosion, deposition, flow and wetness maps | Yes | `terrane erode`, `docs/EROSION.md`, `tests/erosion.rs` |
| Thermal erosion with talus angle, hardness and strata | Yes | `terrane thermal`, `tests/erosion.rs` |
| Fluvial, coastal/wave, wind, glacial, snow and debris-flow processes | Yes | `terrane process`, `tests/process_plugin.rs`, `docs/EROSION.md` |
| Sediment map derived deterministically from erosion, deposition and flow | Yes | `Maps.sediment`, `sediment_map`, `terrane maps --maps sediment`, `tests/v13.rs` |
| Flow and sediment maps in the editor Map viewer with 8-bit and 16-bit PNG export | Yes | `MapView`, `--map-panel`, `--map-view`, `map_view_state_parses_and_exports_png_and_png16` |
| River carving along a drawn or imported path with per-point width/depth profiles | Yes | `river carve --path-file`, `--width-profile`, `--depth-profile`, `tests/v13.rs`, editor path import test |
| Road carving with cut/fill/both, crown, shoulders and profile smoothing | Yes | `terrane road carve`, `tests/carve.rs` |
| Flat pads flattened and protected from erosion and later carving | Yes | `terrane pad`, `pad_flattens_protects_and_carving_skips_it`, `tests/v13.rs` |
| Protection masks: roads, rivers, pads and hand-painted `protect` mask keep terrain intact, undoable and saved | Yes | `project_protect_mask`, `project_carve_protect_mask`, `Protect` tool, `--protect`/`--no-protect`, `tests/v13.rs` |
| Hardware-GPU erosion or simulation compute | **No** | Erosion and processes run on the CPU (rayon). Only rendering was measured, on llvmpipe; no hardware GPU benchmark exists (`docs/PERFORMANCE.md`) |
| Real-time fluid/smoke/fire volume simulation (EmberGen class) | **No** | Out of scope for Terrane; no sparse volume solver, no advection or combustion simulation |

## Masks, splat maps and material layers

| Capability | Status | Evidence |
| --- | --- | --- |
| Editable mask generators (slope, height, curvature, flow, wetness, noise, painted, protect) and mask operations | Yes | `terrane mask`, `tests/masks.rs` |
| Mask painting in the editor with undo | Yes | `Protect` tool and mask paint tests |
| At least five material layers with colour, roughness and optional colour/roughness/normal textures | Yes | `MaterialLayer`, `default_material_layers`, `terrane material`, `tests/v13.rs`; the default editor project starts with five layers (`grass`, `rock`, `sand`, `snow`, `dirt`), and other projects get one layer per splat material plus any layer the user adds |
| Per-layer weight maps stored in the project (`splat:<name>` channels) | Yes | `SplatMap`, project round-trip in `tests/v13.rs` |
| Automatic weights from slope, height and curvature rules | Yes | `auto_weights`, `apply_auto_weights`, `terrane material auto`, test `material_layers_pads_and_round_trip` |
| Hand brush painting into a material weight plane in the viewport | Yes | Splat brush, `terrane material paint`, `paint_material`, `material_layer_panel_actions_are_undoable_and_saved` |
| Primer Material layers panel: layer list with weight-map thumbnails, add, reorder, mute, delete, texture controls, auto weights, export | Yes | `draw_materials_panel`, `--materials-panel`, `--select-material`, panel layout tests and showcase snapshots |
| Export per-layer weight PNGs, preview, packed RGBA splat maps (four layers each), baked albedo, roughness and combined normal map | Yes | `export_material_maps`, `terrane material export`, `tests/v13.rs` |
| Texture-based normal/roughness combination in the renderer | Yes for baked maps and renderer blending; no for arbitrary shader graphs | `bake_material_*`, `MaterialMaps`; custom PBR shader graphs are not built |
| Browser colour/albedo stack, PNG textures and material channel previews | Yes | `tw_albedo` over shared `terrane_core::color`; colour/slope/height/noise/splat-mask/texture layers, tiling/scale/rotation/triplanar, albedo/roughness/normal Map view previews, core bake, `.terrane` round trip; `docs/measurements/v1.9.0-item2.md` (2D previews, not 3D PBR shading) |
| Vegetation or object scattering driven by masks | **No** | Objects are placed individually or imported; no instanced scatter system |
| Road/rail network routing and traffic simulation | **No** | Roads are explicit polylines, one at a time |

## Mesh objects, interchange and scenes

| Capability | Status | Evidence |
| --- | --- | --- |
| Primitive mesh objects (box, cylinder, cone) with position, rotation and per-axis scale | Yes | `terrane object`, `tests/objects.rs`, `tests/v13.rs` |
| OBJ and binary/ASCII STL import as terrain objects | Yes | `load_obj_file`, `load_stl_file`, `tests/objects.rs` |
| glTF 2.0 and GLB import as terrain objects (node transforms, buffers and embedded/external data) | Yes | `load_gltf_file`, `parse_gltf`/`parse_glb`, `terrane object add --kind gltf --gltf`, `tests/v13.rs`; browser also reads multi-file glTF external buffers/images from a picked folder or ZIP (`docs/measurements/v1.9.0-item3.md`, refusals in `docs/INTERCHANGE.md`) |
| RAW32 normal, colour, shaded and scalar auxiliary map export in the browser | Yes | Shared core raster writer through wasm export; 256² normal RAW32 786,432 bytes; missing erosion maps refused; `docs/measurements/v1.9.0-item3.md` |
| glTF/GLB export of the whole scene: terrain mesh, terrain PBR material, baked albedo/roughness/normal, splat weight and packed splat PNG images, placed objects as nodes/meshes | Yes | `export_gltf_scene`, `export_glb_scene`, `terrane export --format gltf|glb`, `tests/v13.rs` |
| Round-trip tests comparing geometry and materials | Yes | `tests/v13.rs`: exported glTF buffers/images and re-imported glTF/GLB geometry and material maps checked against the source project |
| OBJ/STL whole-scene export | Yes | `export_obj_scene`, `export_stl_scene` |
| Mesh CSG (mesh-mesh BSP and mesh-terrain column envelope) | Yes | `terrane object csg`, `tests/csg.rs`; terrain CSG is an envelope, not an overhang boolean |
| USD, FBX or Alembic interchange | **No** | Not implemented |
| Multi-object instancing or skinned/animated meshes | **No** | Imported meshes are static geometry; node transforms are baked on import |

## Editor, automation and operations

| Capability | Status | Evidence |
| --- | --- | --- |
| Native GitHub Primer desktop UI, light/dark themes, real Octicons, 4px spacing, borders and radii | Yes | `terrane-app`, `tests/app` and snapshot renders; Primer tokens ported from `@primer/primitives` |
| Editor Material layers panel, Map viewer, Protect tool, pads, river path import, glTF import/export, native file dialogs | Yes | `--materials-panel`, `--map-panel`, `--map-view`, `--tool protect`, `--select-object`; app tests and snapshots |
| Undo/redo for edits, including material layer actions, pads, protect painting, carving and glTF import | Yes | Editor snapshot undo tests |
| CLI with JSON output, batch jobs and presets | Yes | `terrane`, 29 top-level commands, 67 CLI tests |
| MCP server over stdio with typed JSON schemas | Yes | `terrane-mcp`, 61 tools, 57 protocol tests |
| Sandboxed WASM plugin nodes | Yes | `terrane plugin`, ABI v1, `tests/process_plugin.rs`; browser picks `.wasm`/`.wat` bytes and runs the same `apply_plugin_bytes` sandbox (`docs/measurements/v1.9.0-item4.md`) |
| Native OS file dialogs on all three platforms | Yes in code and unit tests; not clicked on a real desktop from this VM | `rfd` 0.17.2; Windows/macOS archives built by CI, not run here |
| Real display / hardware GPU interaction test | **No** | Editor verified with offscreen snapshots and synthetic GPU tests on llvmpipe only |
| Public formula/manifest install on a real Mac/Windows machine | **No** | Formula and manifest are checked in and refreshed from release hashes; installs were not run here |

## Honest limits of 1.3.0

- Terrane is a CPU terrain tool. Erosion, processes, masks and material baking
  are deterministic CPU code; only rendering uses wgpu, and this VM has llvmpipe
  (software Vulkan) only. No hardware GPU timing has been measured.
- EmberGen-style fluid, smoke or fire volume simulation is not implemented and
  is not promised.
- Folder/document formats that are not listed above (USD, FBX, Alembic, DEM
  import beyond TIFF/GeoTIFF/PNG) are not implemented.
- The editor and material panels are verified through headless snapshots,
  layout tests and synthetic GPU tests, not on a physical display.
- glTF export embeds PNG images and a base64 data-URI buffer (`.gltf`) or GLB
  BIN chunk (`.glb`). It is a static scene export (no animation, skins, cameras
  or lights); import bakes node transforms and ignores materials on imported
  meshes.
- Project schema v2 is unchanged; envelope 7 (v1.5.0 and v1.6.0) writes the same schema and makes browser mask layers and splat weights durable in `.terrane` and `.tses` version 3, with old envelopes 1–6 and old `.tses` v1/v2 still read. New metadata lives in additive top-level `materials` and `pads` header fields, uses existing `mask:<name>`/`splat:<name>` planes, and derives the sediment map on load. WebKit is reported from Linux Playwright WebKit, not Safari on macOS or iOS; see `docs/PLATFORMS.md`.

## Full workflow and surface parity ledger

The feature checklist above records individual terrain capabilities. This section defines end-to-end parity across desktop, browser, shared core, CLI, MCP, tile workers, plugins and interchange formats.

### Status vocabulary
- **Implemented:** exact behavior is present, tested and documented.
- **Partial:** subset exists; list missing semantics, surfaces or limits.
- **Planned:** roadmap-only work.
- **Unverified:** no reproducible proof for claimed environment/external tool.
- **Not applicable:** no meaningful equivalent on that surface.

### Surface responsibilities

| Surface | Responsibility | Parity requirement |
|---|---|---|
| Shared core | Heightfields, graph, masks, erosion/processes, materials, mesh/CSG, tiles and project format | Canonical algorithms/data contracts shared by desktop, web, CLI and MCP |
| Desktop | Terrain authoring, graph, brushes, viewport, layers, map viewer, import/export and settings | Real interaction, undo/redo, save/reopen, progress/cancel and errors |
| Browser | Browser-supported authoring, viewport, graph, map and export | Actual browser interaction, WebGL fallback, picker/download and responsive behavior |
| CLI | Project, generation, erosion, processing, brush, tile, map and export | Same core results/validation; reproducible structured output |
| MCP | Agent access to documented operations | Schemas/results/errors match shared commands; paths/resources bounded |
| Tile workers | Split, process, resume, combine and publish large-world work | Seam correctness, deterministic manifests, idempotent retry and cleanup |
| Plugins/local model | Extend processing or optional local prompt workflows | Explicit permissions, opt-in network, schema validation and sandbox boundaries |
| Interchange | Heightmaps, maps, meshes, materials, georeferenced rasters and project files | Correct dimensions, units, georeferencing, channels, axes and independent validation |

### End-to-end workflow matrix

| Workflow | Required stages | Completion evidence |
|---|---|---|
| Terrain generation | New project → generator/noise/shape → seed/resolution → evaluate → inspect maps → save/reopen | Seed tests, heightfield invariants and round trip |
| Node graph | Add/connect/reorder/edit/disable → validate → evaluate → inspect → undo/redo | Graph tests, invalidation, stable ordering and editor interaction |
| Sculpt/paint | Brush/radius/strength/falloff → raise/lower/smooth/flatten/mask/splat → undo/save | Kernel tests, edge/bounds, history and desktop/browser checks |
| Erosion | Hydraulic/thermal/fluvial/coastal/wind/glacial/snow/debris → run → inspect maps → resume/export | Conservation/bounds invariants, deterministic fixtures, cancel and performance |
| Materials/splat | Layers/materials → weights → masks/slope/height blend → inspect/export | Weight normalization, channel/material round trip |
| Roads/rivers/objects | Import/draw paths → carve/flatten/avoidance → evaluate | Geometric continuity, deterministic path operations and project validation |
| Tiled world | Bounds/tile size/overlap → split → process → resume → combine | Seam tests, coordinate consistency, manifest and retry safety |
| Mesh | Heightfield to mesh → import/CSG/decimate → inspect → export | Valid indices/normals/UVs/bounds and independent parser |
| Map | Select map/channel → inspect range → bit depth/format → export | Pixel/value checks and georeference metadata |
| Batch/farm | Manifest → workers → monitor → cancel/retry/resume → combine | Multi-process recovery, idempotency, tile IDs and output hashes |
| Prompt/local model | Opt in → send declared context → validate generated graph/spec → preview/accept | No network when disabled, schema validation, permissions and reproducibility |

### Desktop/browser/CLI/MCP matrix

| Capability | Desktop | Browser | CLI | MCP | Tile/worker |
|---|---|---|---|---|---|
| Project lifecycle | Native files | Picker/download/browser persistence | Project commands | Project tools | Manifest/project |
| Graph | Full editor | Supported browser graph | Graph operations | Graph tools | Evaluated graph |
| Generation | Viewport/panels | Web renderer/shared core | Headless generation | Shared tools | Per-tile generation |
| Brushes | Interactive viewport | Pointer/keyboard path | Brush command where available | Brush tools | N/A |
| Erosion/process | Progress/controls | Browser-supported execution | Process commands | Process tools | Distributed where supported |
| Maps/materials | Viewer/panels | Browser viewer/controls | Map/material commands | Map tools | Tile maps/manifests |
| Import/export | Native dialogs | Picker/download | Paths/flags | Bounded paths | Artifacts/combine |
| Wasm erosion threads | Rayon CPU threads | Optional COOP/COEP preview, 4-thread pool, clean single-thread fallback; stable Pages single-threaded | N/A | N/A | N/A |
| Plugins | Native documented path | Sandboxed browser subset only | Plugin commands | Permissioned tools | Worker restrictions |
| Local AI | Explicit opt-in native | Separately verify browser support | Prompt command | Prompt tools where exposed | N/A |

### Project, numerical and interchange invariants

- Heightfield dimensions, sample spacing, origin, axes, vertical scale and georeference remain explicit through import/process/export.
- Fixed-seed generators, erosion and tiled processing are deterministic within documented backend. If parallel/GPU paths use tolerance rather than bitwise equality, define/test it.
- Splat/material weights obey documented normalization and channel semantics. Missing layers and unsupported models fail clearly.
- Tile manifests encode bounds, resolution, overlap, seed, process settings and artifact identity. Split/combine preserves borders and world coordinates.
- Migrations preserve graph, masks, layers, persisted brush state, materials, erosion settings, tiles and metadata. Unknown fields are not silently dropped.
- Georeferenced exports preserve CRS, transform, nodata and pixel interpretation. PNG is not a substitute for numeric GeoTIFF/EXR.
- Mesh exports validate indices, winding, normals, UVs, materials and coordinate scale.
- Imported files, plugins and MCP arguments are untrusted; enforce size/path limits and explicit network permissions.

### Spectrum 2 parity

Design-system parity is separate from terrain-feature parity. Desktop and web consume generated Spectrum 2 token tiers/shared primitives. For each feature, record availability on both surfaces, semantic state parity and surface-specific affordances. Test dark/light, comfortable/compact, focus, hover/disabled/error/loading and practical widths. UI changes update workbench and design audit; token checks do not prove workflow parity.

### Audit procedure

1. Define workflow, reference capability and expected output.
2. Trace through core, desktop, web, CLI, MCP and tile workers.
3. Add deterministic core tests, surface integration tests and save/open/export tests.
4. Test malformed projects, extreme dimensions, degenerate geometry, cancellation, retry and worker restart.
5. Compare desktop/browser on same fixture/seed; document backend tolerance.
6. Validate exports with independent readers and verify metadata, bounds and numeric values.
7. Update PARITY, SPEC, FORMAT, INTERCHANGE, CLI, MCP, ROADMAP, CHANGELOG and design audit.

Desktop-only behavior is not full parity. A successful WASM build is not browser verification. A plausible file is not proof of successful GIS/game-engine import.
