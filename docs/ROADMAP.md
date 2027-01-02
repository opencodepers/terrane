# Roadmap

Terrane ships in small, honest releases.

The detailed [terrain feature and surface parity ledger](PARITY.md) records desktop/browser/CLI/MCP, tile-worker, project-format and interchange coverage with evidence requirements. Each release is cut only when its list
is implemented, tested, measured and documented. Dates are not promised.


The root [design.md](../design.md) defines the Spectrum 2 visual standard. Root [AGENTS.md](../AGENTS.md) extends the existing workbench and audit gate into a full engineering, testing, data-safety, performance, accessibility and desktop/browser parity contract. No outstanding audit item is marked complete.

## v0.1.0 - Heightfield core and erosion (shipped 2026-12-18)

- [x] Dense float32 heightfields, 16x16 to 8192x8192, metadata, deterministic seeds
- [x] `.terrane` v1 file format: magic, version, JSON header, f32 payload, CRC32
- [x] Generators: fBm, ridged, billow, domain warp, island (radial / noise), terraces, gradient
- [x] Operations: add, multiply, blend, min, max, clamp, curve, levels, invert, autolevel
- [x] Hydraulic erosion with erosion, deposition, flow and wetness maps
- [x] Thermal erosion with talus angle and optional rock hardness / strata
- [x] PNG16, PNG8, RAW16, RAW32, OBJ and STL exports with vertex stride
- [x] Offscreen wgpu renderer: hillshade, self-shadow, horizon AO, materials, water, wireframe
- [x] CLI with JSON output, presets and batch jobs
- [x] MCP server with JSON schemas and protocol tests
- [x] 157 tests, fmt and clippy clean, benchmarks, showcase renders, docs
- [x] CI and release workflows with Linux, macOS arm64 and Windows archives

## v0.2.0 - Interactive editor and node graph (shipped 2026-12-18)

The first release with a window. A new `terrane-app` crate sits beside the
existing crates and uses `terrane-core` and `terrane-render`.

- [x] `terrane-app`: native window (winit + wgpu), orbit camera, live preview
- [x] Node graph: generator, operation, erosion and output nodes with typed ports
- [x] Node graph evaluation through the same deterministic core; undo and redo
- [x] Save and open `.terrane` projects with the node graph embedded as JSON
- [x] Brush tools: raise, lower, smooth, flatten, with strength and radius
- [x] Node graph and brush edits exposed to the CLI, batch plans and MCP
- [x] Realtime preview at reduced resolution, progressive refine when idle
- [x] 190 tests, fmt and clippy clean, VM benchmarks, editor renders, docs
- [x] CI windowed smoke test under Xvfb and updated showcase workflow

## v0.3.0 - Masks and splat maps (shipped 2026-12-18)

- [x] Mask generators: slope, height, curvature, flow, wetness, noise, painted
- [x] Mask operations: combine, invert, blur, erode/dilate, levels
- [x] Mask inputs on generators, operations, erosion and thermal erosion
- [x] Splat maps that weight materials per cell and export as 8-bit PNGs
- [x] Mask and splat editing in the editor, CLI, batch jobs and MCP
- [x] `.terrane` format v3 with masks and splat data; v1 and v2 still open
- [x] 213 tests, fmt and clippy clean, VM benchmarks, new showcase renders, docs
- [x] CI and Release green on the v0.3.0 commit with 9 verified assets

## v0.4.0 - Texture and colour splatting

Shipped 2026-12-18.

- [x] Layer stack for albedo: colour, slope, height, noise and splat masks
- [x] Texture import (PNG) with tiling, scale, rotation and triplanar projection
- [x] Material channels: albedo, roughness, normal; blended in the renderer
- [x] Colour-map bake and export at grid resolution
- [x] Deterministic bake pipeline usable from CLI, batch and MCP
- [x] Editor colour and texture panel, Texture view, colour-layer undo and snapshot flags
- [x] `.terrane` format v4 with textures and albedo layers; v1, v2 and v3 still open
- [x] 236 tests, fmt and clippy clean, VM benchmarks, new showcase renders, docs
- [x] CI and Release green on the v0.4.0 commit with 9 verified assets

## v0.5.0 - Mesh, road and river carving

Shipped 2026-12-18.

- [x] River carving: polyline paths with width, depth, bed slope, meander noise, bank falloff and flow-aligned bed detail; multiple rivers and optional carved-river masks
- [x] Road carving: polyline paths with width, shoulder, cut/fill/both mode, max cut and fill slopes, crown, profile smoothing and road masks
- [x] Mesh objects: box, cylinder, cone and imported OBJ with position, yaw rotation, uniform scale, snap-to-terrain and offset; list, move and remove
- [x] `.terrane` format v5 with rivers, roads and objects in the header; v1 to v4 still open and rewrite as v5
- [x] CLI (`river`, `road`, `object`), 10 new MCP tools, batch actions and presets
- [x] Offscreen renderer composites mesh objects with depth against the ray-marched terrain; OBJ and STL scene export includes terrain plus objects
- [x] Editor River and Road path tools, Objects panel, River/Road/Objects views, undo/redo and snapshot flags
- [x] 268 tests, fmt and clippy clean, VM benchmarks, 36 showcase renders, docs
- [x] CI and Release green on the v0.5.0 commit with 9 verified assets

## v0.6.0 - Prompt to heightmap (shipped 2026-12-18)

Shipped 2026-12-18.

- [x] Optional local model support: turn a text description into a node graph or parameters through an explicitly enabled loopback OpenAI-compatible endpoint (llama.cpp, Ollama or another local server); no cloud, no API keys, default off
- [x] Offline fallback: deterministic keyword rules map descriptions to 8 prompt-friendly presets plus rivers, roads, splat materials, albedo layers and mesh objects with zero network and zero model
- [x] Preview, accept or edit the proposed graph; nothing is applied silently in CLI, batch, MCP and the editor (accept is one undo step, edit advances the seed, reject leaves the document untouched)
- [x] Clear disclosure when a model is used and which model, and an explicit offline disclosure; default-off test proves no connection is opened
- [x] `.terrane` format stays v5 (v1 to v5 load, v5 written); prompt plans add no payload change
- [x] CLI `prompt` command (23 top-level commands), batch jobs, 2 new MCP tools (38 total) and 8 prompt presets listed by `presets`
- [x] Editor Prompt panel with proposal steps, Accept, Edit and Reject; snapshot flags `--prompt-panel`, `--prompt TEXT`, `--prompt-seed`, `--prompt-model-endpoint`, `--prompt-model`
- [x] Model path tested against a mock loopback OpenAI-compatible server; a real local model was not run in the VM and no model quality is claimed
- [x] 296 tests, fmt and clippy clean, VM benchmarks, 40 showcase renders, docs
- [x] CI and Release green on the v0.6.0 commit with 9 verified assets

## v0.7.0 - Interchange and tiles (shipped 2026-12-19)

Shipped 2026-12-19.

- [x] 16-bit half float and 32-bit float OpenEXR exports (uncompressed scanline) and 16-bit unsigned / 32-bit float TIFF exports for height, shaded, colour and derivative maps
- [x] GeoTIFF-style georeferenced TIFF with real ModelPixelScaleTag, ModelTiepointTag, GeoKeyDirectoryTag and GeoAsciiParamsTag headers; user-defined projected CRS in metres
- [x] EXR/TIFF/GeoTIFF written without a GPU and verified by independent reader tests that parse the headers and decode the samples
- [x] Tiled builds for very large worlds with seamless borders: global-coordinate evaluation, deterministic output, total world up to 8192x8192, peak memory one tile
- [x] Split and combine tiles with a `tiles.json` manifest; heights and erosion maps survive split and combine byte for byte
- [x] Batch render farm through CLI `tile render` and MCP `terrane_tile_render`: resumable (skips existing PNGs), `--jobs` worker threads, optional stitched mosaic, `render-manifest.json`
- [x] `.terrane` stays v5 (v1 to v5 load, v5 written); tile sets add a separate `terrane-tiles` v1 manifest, no project payload change
- [x] CLI `tile` command (24 top-level commands), 4 new MCP tools (42 total), batch `tile` jobs
- [x] 317 tests, fmt and clippy clean, VM benchmarks, 43 showcase renders, docs
- [x] CI and Release green on the v0.7.0 commit with 9 verified assets

## v0.8.0 - Wider erosion, plugins and stability (shipped 2026-12-19)

Shipped 2026-12-19.

- [x] Erosion suite beyond hydraulic and thermal: fluvial stream-power, coastal/wave, wind, glacial, snow accumulation, debris flow
- [x] WASM plugin or script interface for custom nodes: sandboxed `wasmi`, ABI v1, example plugin, CLI and MCP
- [x] API stability guarantees and a compatibility policy (`docs/COMPATIBILITY.md`)
- [x] Tests, benchmarks, showcase renders and docs for the new erosion and plugin paths
- [x] CI, Showcase and Release green on the v0.8.0 commit with 9 verified assets

## v1.3.0 - Material layers, protection and glTF scenes (shipped 2026-12-21)

Shipped 2026-12-21. Project schema v2 and envelope 6 stay unchanged; material
layers and pads are additive top-level header fields, sediment is derived from
existing maps and splat weights reuse existing `splat:<name>` channels.

- [x] **Material layers**: five or more layers in the default editor project
  (`grass`, `rock`, `sand`, `snow`, `dirt`), each with colour, roughness,
  optional stored colour/roughness/normal textures, tiling, mute flag and
  slope/height/curvature automatic weight rules. Weight planes stay in
  `splat:<name>` channels; `terrane material list|add|remove|move|mute|texture|auto|paint|export`;
  9 MCP material tools; Material layers panel with live weight-map thumbnails
  and add/reorder/mute/delete/texture/auto/export actions; viewport splat brush
  painting; undoable and saved.
- [x] **Material exports**: per-layer weight PNGs, preview, packed RGBA splat
  maps (four layers each), baked albedo, roughness and combined normal map.
- [x] **Hydrology**: deterministic derived sediment map (`sediment_map`),
  `terrane maps --format png8|png16` (16-bit scalar maps) with `sediment.png` in
  the default set, Map viewer panel for flow/sediment/erosion/deposition/
  wetness/normal/height/shaded with PNG and PNG16 export (`--map-panel`,
  `--map-view`).
- [x] **River paths and protection**: `river carve --path-file` (JSON, GeoJSON
  LineString, CSV), `--width-profile`/`--depth-profile`; flat pads
  (`terrane pad add|list|remove`, 3 MCP tools); erosion protection for rivers,
  roads, pads and the painted `protect` mask; carving protection for pads,
  painted mask and the opposite feature type with `--no-protect` opt-out;
  Protect tool in the editor.
- [x] **glTF/GLB**: import `.gltf`/`.glb` as mesh objects (`--kind gltf
  --gltf`), export the whole scene with terrain mesh, PBR terrain material,
  baked albedo/roughness/normal, splat and packed splat weight images, and
  placed objects as nodes/meshes; round-trip tests compare geometry and
  materials.
- [x] **Parity checklist**: `docs/PARITY.md` with honest Yes/No rows and
  evidence, including explicit No rows for hardware-GPU erosion, volume
  simulation, scattering, USD/FBX/Alembic, instancing and real-display tests.
- [x] 425 tests (228 core, 67 CLI, 57 MCP, 19 render, 54 app), fmt and clippy
  clean, 29 top-level CLI commands, 61 MCP tools, 74 PNG showcase renders,
  `scripts/bench-materials.sh` measured on the named VM, docs, CHANGELOG
  `[1.3.0]`, `docs/releases/v1.3.0.md`, README and refreshed packaging.
- [x] CI, Showcase and Release green on the v1.3.0 commit with 9 verified assets.

Known gaps and honest limits of 1.3.0:

- Erosion, processes and material baking are CPU only. The VM has llvmpipe
  (software Vulkan) only, so no hardware GPU timing exists.
- Real-time fluid/smoke/fire volume simulation (EmberGen class), vegetation or
  object scattering, USD/FBX/Alembic interchange, instancing and animated
  meshes are not implemented.
- glTF export is a static scene export (no animations, skins, cameras or
  lights); imported glTF materials are ignored and node transforms are baked.
- Editor panels and dialogs are verified by headless tests and llvmpipe
  snapshots, not on a real display or on macOS/Windows desktops.

## v1.2.0 - Mesh CSG, native file dialogs and live object editing (shipped 2026-12-20)

Shipped 2026-12-20. Project schema v2 and envelope 6 stay unchanged; the new
object transform fields are additive serde defaults, so v1.2.0 keeps opening
and writing the same `.terrane` files.

- [x] **CSG for mesh objects and terrain heightfields**: union, subtract and intersect between two mesh objects (deterministic BSP solid operations on world-space triangles, inputs kept, result added as a new `obj` mesh object in one undo step) and between a mesh object and the terrain (vertical-column envelope: union raises covered cells to the mesh top, subtract lowers them to the mesh bottom, intersect clamps inside the footprint and flattens outside; undo and redo restore heights). Limits: 20,000 triangles per mesh input, 200,000 output vertices and 400,000 output triangles; a terrain result that covers no cells is an error.
- [x] **CLI and MCP**: `terrane object csg --op union|subtract|intersect --a NAME --b NAME|terrain [--name RESULT]`, `terrane object duplicate`, and `--rotation-x`, `--rotation-z`, `--scale-x`, `--scale-y`, `--scale-z` on `object add`/`move`; MCP `terrane_object_csg`, `terrane_object_duplicate` and the same transform arguments (49 tools total, 27 top-level CLI commands). JSON output reports the operation, target, meshes and terrain changed/covered cells with max delta.
- [x] **Per-object editing a real user needs**: additive `rotation_x_deg`, `rotation_z_deg`, `scale_x`, `scale_y`, `scale_z` fields on `MeshObject` with Euler Y then X then Z rotation and per-axis scale, editable numeric transform fields in the Objects panel (position X/Z, offset Y, rotation X/Y/Z, scale X/Y/Z), an inline **Name** field with **Rename** (Enter commits, Esc cancels, one undo step, updates the CSG target), **Duplicate**, **Remove**, snap toggle, and the Objects panel now takes the full left column with object list, actions, transform grid and CSG controls.
- [x] **Live viewport objects (the remaining large parity gap)**: `LiveTerrain` now draws mesh objects in the editor viewport in Colour and Shaded modes with height-texture terrain occlusion, cached GPU buffers, a selected-object bounding-box outline and RGB transform-axis gizmo, and hides the floating mask/colour panels while the Objects panel is open. `--select-object NAME` selects an object for snapshots; offline rendering already drew objects.
- [x] **Native OS file dialogs**: `rfd` 0.17.2 (XDG desktop portal on Linux, `NSOpenPanel` on macOS, common file dialogs on Windows) for Open project, Save project, Import OBJ/STL, Render PNG and Export OBJ, with filters, current-folder and file-name suggestions and `.terrane`/`.png`/`.obj` extension completion. The existing text-path modals stay as fallback: Shift-click a file action or set `TERRANE_FILE_DIALOG=text`.
- [x] Tests for BSP CSG volumes, determinism, limits and primitives, terrain CSG envelope operations and errors, transform fields and project round trips, undo/redo of duplicate, rename and both CSG targets, CLI and MCP flows, live viewport object/outline pixels, native-dialog outcome helpers and the redesigned Objects panel; 400 tests in total (217 core, 62 CLI, 53 MCP, 19 render, 49 app), fmt and clippy clean.
- [x] Showcase regenerated with mesh CSG, terrain CSG and the Objects panel in Primer dark and light; measured v1.2.0 timings on the named VM, docs, CHANGELOG `[1.2.0]`, `docs/releases/v1.2.0.md`, README and refreshed packaging.
- [x] CI, Showcase and Release green on the v1.2.0 commit with 9 verified assets.

Known gaps and honest limits of 1.2.0:

- Mesh-to-mesh CSG is a BSP plane-splitting solver with a 1 mm plane epsilon (`1e-3 m`), designed for metre-scale props; coplanar faces within that tolerance are treated as one plane. Terrain CSG is a vertical-column envelope, not a general 3D boolean for overhangs or caves.
- Native file dialogs are built and unit-tested for the fallback and outcome logic, and all three archives build in CI, but the dialogs were not clicked on a real Linux/macOS/Windows desktop from this VM; Shift-click or `TERRANE_FILE_DIALOG=text` always reaches the tested text-path fields.
- Editor window interaction and the viewport are verified under Xvfb, offscreen snapshots and synthetic GPU tests only, not on a real display or hardware GPU; the macOS and Windows archives are built by CI and not run on this VM.
- No hardware GPU benchmark has been measured yet; the v1.2.0 timings were recorded on software Vulkan (llvmpipe) on the VM named in `docs/PERFORMANCE.md`.

## v1.1.0 - Erosion guard, normal maps and STL import (shipped 2026-12-20)

Shipped 2026-12-20. A focused quality release on top of the stable v1.0.0
project format.

- [x] Erosion protection for roads and rivers: `protect` mask generator, `--protect`, `--protect-margin-m` and `--protect-feather-m` on `erode`, `thermal` and all six `process` operators, MCP `protect` arguments, a Protect mask generator graph node and an editor `Protect roads/rivers` mask action; protected cells (mask 0) never erode or receive deposition, and protection combines with an explicit mask as `base * (1 - protect)`
- [x] Normal-map generator: `MapKind::Normal`, OpenGL-convention tangent-space normal maps (flat `128,128,255`, strength `0..=16`, default `1.0`), `normal.png` in default `terrane maps` output, `png8`/`raster` exports (including `tiff16`/`geotiff16`), `--normal-strength` and MCP `normal_strength`
- [x] STL import: binary and ASCII STL with shared-vertex dedupe, embedded `stl` mesh object kind, `terrane object add --kind stl --stl FILE`, MCP `kind: "stl"` with `stl_path`, and editor Import STL; imported meshes render and export in OBJ/STL scenes like OBJ meshes
- [x] GitHub Primer desktop UI: `@primer/primitives` light and dark colour roles, typography scale, 4px spacing, borders and radii ported into the native Rust theme; every panel and widget restyled to Primer components; working light/dark toggle (top bar, `Ctrl+Shift+T`, `--theme light|dark`); vendored Inter 4.1 with fontdue; 46 real `@primer/octicons` SVG icons instead of typed glyphs
- [x] Tests for protection (mask geometry, feather, all eight operators, graph context, CLI and MCP), normal maps (flat, slope direction, strength, PNG/raster), STL import (binary, ASCII, errors, project roundtrip, CLI, MCP, editor) and the Primer UI; 380 tests in total (207 core, 61 CLI, 52 MCP, 17 render, 43 app), fmt and clippy clean
- [x] New showcase renders (normal map, protect mask, protected road erosion, STL object render, Primer light editor), measured v1.1.0 benchmarks, docs, CHANGELOG `[1.1.0]`, version `1.1.0` and refreshed packaging
- [x] CI, Showcase and Release green on the v1.1.0 commit with 9 verified assets

Known gaps and honest limits of 1.1.0:

- Constructive solid geometry (union/subtract) for mesh objects and native OS file pickers are still not built.
- Editor window interaction is verified under Xvfb and by offscreen snapshots only, not on a real display or hardware GPU; the macOS and Windows archives are built by CI and not run on this VM.
- No hardware GPU benchmark has been measured yet; the v1.1.0 timings were recorded on software Vulkan (llvmpipe).

## v1.0.0 - Parity with the big tools (shipped 2026-12-19)

Shipped 2026-12-19. Final Terrane milestone.

- [x] Stable `.terrane` project format v2 (envelope version 6, `schema_version: 2`), documented JSON schema in `docs/FORMAT.md`, strict validation, forward-compatible additive top-level header fields, and one-way automatic migration from v1-v5 files; saved compatibility fixtures for v1-v5 and migration tests
- [x] `terrane migrate` CLI command (27 top-level commands) and `terrane_migrate` MCP tool (47 tools)
- [x] Full desktop editor in the Linux, macOS and Windows archives: orbit/pan/zoom viewport, live preview, node graph with every operator as a node (including Tile, Process and Plugin), editable parameter panel, brush tools, mask/splat editing, colour/texture layers, rivers, roads, objects, undo/redo, open/save and Render PNG / Export OBJ from the UI
- [x] Deterministic headless editor modes (`--smoke` under Xvfb, `--snapshot`, `--render-out`, `--export-obj`) and bounded undo memory (256 MiB snapshot budget; dense heightfields remain bounded by the 8192x8192 format limit)
- [x] Packaging under `packaging/`: Homebrew formula, Scoop manifest and `scripts/update-packaging.sh`; release archives carry GitHub OIDC build provenance via `actions/attest-build-provenance`, per-archive `.sha256` files and `SHA256SUMS.txt`; no private signing keys
- [x] Public hardware GPU benchmark suite `scripts/bench-gpu.sh` and a `docs/PERFORMANCE.md` section: erosion ops, graph evaluation, render and tile render farm, recording adapter and driver; llvmpipe numbers recorded on this VM, **no hardware GPU result measured yet**
- [x] 55 PNG showcase renders plus `examples/renders/gpu-bench-vm.txt`, including the editor full node set, Tile node panel, migrated project and editor render path
- [x] 351 tests (193 core, 58 CLI, 49 MCP, 17 render, 34 app), fmt and clippy clean, VM benchmarks, docs, CHANGELOG `[1.0.0]`, DECISIONS, CLI and MCP docs updated
- [x] CI, Showcase and Release green on the v1.0.0 commit with 9 verified assets

Known gaps and honest limits of 1.0.0 (not promised for a later milestone):

- Editor window interaction was tested under Xvfb only, not on a real display or hardware GPU.
- The Homebrew formula and Scoop manifest were not installed on a real Mac, Linuxbrew or Windows machine; archives are not Apple-notarised or Windows Authenticode-signed (they carry GitHub build provenance and sha256 checksums).
- No hardware GPU benchmark has been measured yet; users run `scripts/bench-gpu.sh` on their own machines.
- Constructive solid geometry for mesh objects, erosion masks that protect roads and rivers, a normal-map generator, STL import and native OS file pickers are not in 1.0.0. (Erosion protection, the normal-map generator and STL import shipped in v1.1.0.)

## v1.3.1 - Spectrum 2 rebuild and design audit (shipped 2026-12-28)

- [x] Pinned Spectrum 2 token generator (`@adobe/spectrum-tokens` 15.9.1) writing the web CSS layer and the desktop Rust module
- [x] Web: Primer removed, every control rebuilt as an S2 component, mockup layout, dark/light, 1440/390
- [x] Desktop: theme rewritten on S2 tokens, Source Sans 3 embedded, mockup proportions, Rust layout/token tests
- [x] Fonts: Adobe Clean (not bundled) → Source Sans 3 → Inter, free two self-hosted with OFL
- [x] Checks: `check-spectrum2.mjs` (stale tokens, hard-coded values, missing S2 classes) in a CI job with concurrency cancel-in-progress
- [x] `docs/SPECTRUM2.md`, `docs/DESIGN_AUDIT.md`, proof gallery, before/after images
- [x] Still-open items from 1.3.1 were completed in 1.3.2 (see below)

## v1.3.2 - Design system: tiers, primitives, workbench, snapshots (shipped 2026-12-28)

- [x] Tier 2 semantic tokens (47 colour roles, 36 sizes, 2 plain) and Tier 3 component tokens (79) generated from the pinned `@adobe/spectrum-tokens` 15.9.1 JSON for both web and desktop, light/dark, comfortable/compact, with reduced-motion zeroing of durations
- [x] Shared primitive library by name: button, icon button, tabs, segmented control, slider with number field, number field, text field, picker, combobox, switch, checkbox, tooltip, section, disclosure, split pane, table, badge, toast, dialog, scrollable list, status bar, toolbar, panel header, node card (`web/src/s2.css` + `crates/terrane-app/src/primitives.rs`)
- [x] Desktop node cards, layer cards, toolbar, panel header, project block, sliders and top-bar buttons drawn from primitives; web graph nodes, top bar, status bar, panels and density toggle built on the same classes
- [x] Workbench: desktop `terrane-app --workbench OUT.png --theme dark|light --density comfortable|compact` (1440x1140) and web `web/workbench.html` (four panes); screenshots in `docs/measurements/workbench-*.png`
- [x] Image snapshot tests on the real offscreen wgpu path (`crates/terrane-app/tests/workbench_snapshot.rs`, 6 goldens); CI step requires a Vulkan adapter (lavapipe)
- [x] Audit re-run: every listed defect fixed in tokens/primitives or listed plainly; `docs/DESIGN_AUDIT.md`, `docs/SPECTRUM2.md`, before/after images
- [x] Checks: `check-spectrum2.mjs` now also enforces Tier 2/3 tokens in both outputs, no hard-coded colour in desktop UI sources, workbench coverage on both platforms, and golden presence; `ci.yml` adds the snapshot golden step
- [x] Desktop design-audit debt from this list: old desktop panels in `main.rs`/`editor.rs` (materials, objects, maps, export dialogs, masks) moved onto shared primitives and the desktop text atlas extended beyond ASCII. Shipped in v1.4.0 (PR #5): `primitives::*` panel/frame/field/button/list drawing in `main.rs`, `font.rs` `EXTRA_CHARS` + hollow-box placeholder + `every_ui_string_literal_has_a_glyph`, before/after captures `panel-before-*.png`/`panel-*.png` in `docs/measurements/` and `docs/DESIGN_AUDIT.md`. (Hardware GPU/Mac/real phones stay open below.)

## Audit gate rule (applies from v1.3.2 onward)

No feature work on any UI surface until the component workbench exists for that surface and the visual audit is clean. Every future UI change adds a workbench case for its new state or control and screenshots to `docs/measurements/`, and keeps the desktop snapshot goldens current. `node web/scripts/check-spectrum2.mjs` and `cargo test -p terrane-app --locked --test workbench_snapshot -- --test-threads=1` must pass.

## v1.4.0 - Heightfield and erosion export, larger grids, desktop window tests (next, starts after 1.3.2)

- [x] Heightfield and erosion export in a real format (16-bit PNG or EXR), plus heightfield import round-trip (desktop Map viewer, CLI `heightmap-import`, web Import heightmap) and the new desktop font glyph coverage test (v1.4.0 / web 1.3.0-web.13; proof: `crates/terrane-core/tests/raster_export.rs`, `crates/terrane-cli/tests/cli.rs`, `crates/terrane-mcp/tests/protocol.rs`, `crates/terrane-web/src/lib.rs` tests, `web/scripts/check-web.mjs` 16-bit PNG/EXR checks, `panel-export-dialog-dark.png`)
- [x] Larger grids with the measured memory plan: web ceiling raised to 4096×4096 (1 undo step, 896 MiB plan plus resident last-export buffer against the 1,024 MiB budget; 8192×8192 refused at 3,200 MiB), import/session guard counts the last export buffer, measured peak RSS and wasm memory recorded in `docs/MEASUREMENTS.md`; 4096² generation and 16-bit PNG export covered in `check-web.mjs` (v1.4.0 / web 1.3.0-web.13)
- [x] Desktop image snapshot baseline: 11 goldens (workbench 4 variants, app dark/light, five converted panels/dialogs) in `crates/terrane-app/tests/golden/`; remaining old desktop panels (materials, objects, maps, masks/colour, export dialogs) moved onto the shared primitives with before/after screenshots in `docs/measurements/panel-*.png` and the workbench "Panels and dialogs" specimen (v1.4.0)
- [x] Desktop window tests: interactive winit window pixel compare under Xvfb on top of the image snapshot baseline. Completed 2026-12-29: `terrane-app --pixel-snapshot PATH` opens the real winit window at 1440×900, presents frames, reads one frame back, and `crates/terrane-app/tests/window_pixel.rs` compares it with `crates/terrane-app/tests/golden/window-1440x900-dark.png` (small tolerance; writes actual/golden/diff/compare.txt on failure). CI job `Window pixel baseline (Xvfb)` installs Xvfb + xkb-data, runs under lavapipe software Vulkan (llvmpipe LLVM 20.1.2, renderer Bgra8UnormSrgb swapchain format) and always uploads the `window-pixel` artifact. The existing `--smoke` run stays. The local build VM still cannot run winit under Xvfb (no `/usr/share/X11/xkb`, no root), so the compare is proven in CI only; the committed golden was captured from the first CI run.

## v1.5.0 - Browser masks/splat, rivers/roads, project library, Firefox evidence, desktop window pixel baseline (completed 2026-12-29)

- [x] Desktop window pixel baseline under Xvfb on top of the 11 image goldens: real winit window, fixed 1440×900 size, one frame, committed golden, tolerance compare, diff artifact on failure; CI job `Window pixel baseline (Xvfb)` with XKB available; `--smoke` kept (proof: PR #8, CI run on `c0c973b`; local window run not possible in the VM)
- [x] Masks and splat maps in the browser: core generators slope, height, curvature, flow, wetness, noise, painted; ops invert, blur, erode, dilate, levels, combine; painted dab; splat weights per material (default grass/rock/sand/snow, add material, assign from mask or whole field, weight, replace switch, paint dab); 8-bit PNG splat export (RGB8 preview and grayscale8 material plane); over-budget mask/splat operations refused before allocation against the 1,024 MiB resident plan (proof: PR #12, `masks_and_splat_work_and_refuse_over_budget`, `check-web.mjs` masks and splat sections, 4096² refusals)
- [x] Rivers and roads in the browser: polyline path editing (click add point, drag move, select and delete point, delete path), river width/depth/bed slope/meander noise/bank falloff and road width/shoulder/cut-fill mode/max cut and fill slopes/crown, carve through `carve_rivers`/`carve_roads` as one undoable edit, carved-river and road masks, `.terrane` save/open round-trip of paths and parameters (proof: PR #9, `rivers_and_roads_carve_masks_and_survive_project_roundtrip`, `check-web.mjs` rivers and roads section)
- [x] Project library on the web: folders and tags over the named slots, search and filter by name and tag, rename, move between folders, delete inside a folder, old slot records load unfiled with no tags, 512 MiB per-slot budget unchanged (proof: PR #10, `web/scripts/check-library.mjs` 16 checks, `check-web.mjs` library section)
- [x] Browser evidence: separate Playwright Firefox check (`web/scripts/check-firefox.mjs`, report `web/checks/firefox.json`, CI step + `firefox-checks` artifact) recorded apart from Chromium; CI run on `6e4162f`: Firefox 162.0.1 headed under Xvfb with llvmpipe software GL, 15/15 checks passed. Not tested: hardware GPU, Safari, iOS, a physical phone (named in the Status dialog, `web/README.md` and release notes)
- [x] Batch docs: README, `web/README.md`, ROADMAP, CHANGELOG, MEASUREMENTS, SPECTRUM2, DESIGN_AUDIT, release notes, workbench cases and screenshots for every new UI state
- [x] Final main `c5203a6` CI: Chromium 123/123, Firefox 15/15 (llvmpipe under Xvfb), window pixel baseline passed; live Pages build `1.3.0-web.14` (core 1.4.0), wasm 1,794,741 bytes, sha256 `e365dfcc4d062926b4a091da278e6e74e7b7016e397bd1d9d798ca61ddbf13fa`
- [x] Masks and splat maps survive `.terrane` (envelope 7, schema v2) and `.tses` (version 3) with old-record migration, header budget pre-check before allocation, and round-trip tests per format (PR #17)
- [x] Terrain-view pointer path editing: add/move/delete points, 1/64 snap switch, drafts under 2 points, point-edit undo, real Chromium Terrain-view check asserting carved heights/mask and saved `.terrane` paths (PR #20)
- [x] Windows desktop CI job on `windows-latest` (build, CPU desktop tests, pixel snapshot PNG format check, `--version`), `docs/PLATFORMS.md` untested platform list, CI triggers ignore docs-only changes (PR #18)
- [x] Playwright WebKit check beside Chromium and Firefox with named-untested fallback (`web/checks/webkit.json`; CI WebKit 27.2 Linux, WebGL 2, 12/12) and local-VM winit limitation + CI substitute in `docs/LOCAL_DEVELOPMENT.md` (PR #19)
- [x] Release alignment: desktop/crates/web/Pages at 1.5.0 (core 1.5.0), release notes `docs/releases/v1.5.0.md`, tag `v1.5.0`

## v1.6.0 - Erosion brush, baked exports, save-slot layer contents, real-window pixel evidence (completed 2026-12-30)

- [x] Real-window pixel test on Linux: `crates/terrane-app/tests/window_pixel.rs` compares the real winit frame at 1440×900 with the committed golden under Xvfb + lavapipe; `docs/PLATFORMS.md` says it uses a software rasterizer (Mesa lavapipe/llvmpipe), not a GPU driver; Windows job stays format-only; CI triggers are a narrow code-path allow-list (PR #25)
- [x] Erosion/simulation brush on the Terrain view: core `erode` brush with deterministic passes writing height plus erosion/deposition maps, desktop toolbar key `E`, CLI/MCP, web brush; one drag is one undo step sharing the history stack and `.terrane`/slot save path with path edits (PR #22; core + editor + browser checks)
- [x] Baked height export: `--bake-layers` / MCP `bake_layers` / web Export switch writes `mask_*` and `splat_*` channels into EXR, TIFF and GeoTIFF where supported; PNG16/PNG8/RAW16/RAW32 report `dropped_layers`; docs/INTERCHANGE.md lists formats that drop masks; web combined export priced against the 1,024 MiB resident plan and refused before allocation (PR #23)
- [x] Web save slots: folder/tag grouping kept, slot cards list mask layers and splat materials/bytes from slot metadata, mask/splat edits schedule local save, 4096² save refusals show persistent S2 InlineAlert in Local save and Project library panels (PR #24)
- [x] Release alignment: desktop/crates/web/Pages at 1.6.0 (core 1.6.0), release notes `docs/releases/v1.6.0.md`, tag `v1.6.0`; browser checks on Chromium, Firefox and Linux Playwright WebKit; untested cases named in `docs/PLATFORMS.md` and release notes
- [x] Post-release fix (PR #28): web viewport redraws one frame when the window resizes (canvas buffer tracks CSS size × clamped device pixel ratio at 1x and 2x; resize handler redraws instead of leaving the cleared buffer black), and the canvas wrapper backdrop is static black in both themes; Chromium resize regression added (1000→1440, draw counter + no-draw readback)

## Browser application (shipped web build 1.6.0; see evidence below)

The native desktop application remains the primary full-capability product. A continuously updated browser version is also a product goal, not merely a marketing page or static demo.

Shipped 2026-12-26, last updated 2027-01-02 (v1.9.0 round; browser evidence below; earlier live Pages build verified HTTP 200 at commit `b426a74`, 2,215,580 wasm bytes): <https://opencodepers.github.io/terrane/>, tag `v1.6.0`, source in `web/` and `crates/terrane-web/`. The page runs the repository's `terrane-core` 1.6.0 as WebAssembly (live Pages `build.json` verified HTTP 200 this round: version 1.6.0, core 1.6.0, 2,215,580 bytes, sha256 `f63c25aa…7d09`, commit `b426a74`, built 2027-01-01T03:03:54.180Z) with WebGL 2 and a WebGL 1 fallback, running every core call in a Web Worker: generators and presets, hydraulic and thermal erosion with core progress, brush edits with stroke-level undo/redo, map layers, mesh views, PNG/OBJ/STL export, 16-bit PNG and EXR height/erosion/scalar map export, heightfield import (PNG16/EXR), and `.terrane` project save/open, on grids from 64×64 to 4096×4096 (1 undo step at 4096², 896 MiB plan plus the resident last-export buffer against the 1,024 MiB ceiling; 8192×8192 is refused by the plan before allocation). Named IndexedDB save slots (slots 1–3 by default plus extra named slots; pick by name, rename, save current terrain as a new slot, delete) keep separate terrains with their undo/redo stacks and restore the active slot on reload; snapshots are stored one at a time as separate records under a generation key with a 512 MiB per-slot budget priced before encoding (over-budget refused, last save kept), so a 2048² session with four map-bearing undo snapshots stores 419,431,640 bytes with 0 dropped. `.tses` export/import is part-based (format version 3: header plus separate snapshot parts, same 512 MiB budget priced before encoding; old single-blob version 1 and version 2 files still import), so the 2048² four-snapshot session exports as 419,431,822 bytes and imports back with all four undo snapshots. When a large export or import finishes and the engine is idle, the page recycles the Web Worker: it drops it, starts a new one and re-imports the current terrain and undo/redo stacks through the same part-based path (export parts are reused; import parts are encoded again), keeping the current slot record and undo/redo. The quoted import figure stays the fresh-worker peak, **579.6 MiB (607,715,328 bytes)**; the honest same-session figure on the recycled worker is **996.3 MiB (1,044,709,376 bytes)** (import then recycle then import), 27.7 MiB under the 1,024 MiB grid budget; recycling does not lower the import peak (the live 514.7 MiB session stays resident while the incoming one is staged), it lowers idle memory afterwards: export 594.8 → 514.7 MiB (80.1 MiB) at 1.8–3.2 s, import 996.3 → 514.7 MiB (481.6 MiB) at 1.9–3.5 s (staged parts are freed as they stage, including the per-part input copy and the derived sediment map, rebuilt at commit). Plainly about cost: the import recycle is worth it when more work follows in the tab; the export recycle is marginal (80.1 MiB for ~1.8–3.2 s); if the tab closes right after the operation, it is not worth its cost at all. Legacy v1 `current` and v2 `slot-N` records migrate to named slots. Measured 2048² peak wasm linear memory with four map-bearing undo snapshots (stored-slot test): 610.8 MiB (640,483,328 bytes) against the 608 MiB written plan (480 MiB raw + 128 MiB conservative allowance) and a 1,024 MiB budget. Proof: `web/scripts/check-web.mjs` (72/72 checks in headless Chromium at 1440 and 390 px, dark and light, plus `?gl=1`, including worker ownership and recycle, core progress monotonicity, a 512×512 responsive erosion run, 1024×1024 and 2048×2048 generation/view/map, IndexedDB reload checks at 256² and 2048², the 2048² four-snapshot memory test and restore, export recycle, export-then-import, import recycle, import-then-recycle-then-import, fresh-worker import, 4096² refusal in the normal browser and under a capped JS heap with `?grid=4096`, named slots with pick-by-name/rename/duplicate refusal/create/delete, `.tses` export/import, invalid-file and legacy-migration checks; see `web/checks/report.json` and the screenshots in `web/checks/`), the `web` job in `ci.yml`, the Pages workflow, and `docs/releases/web-1.3.0-web.10.md`. It does not have feature parity with the desktop app: the wgpu renderer, node graph, material layers, colour stacks, textures, plugins, GPU erosion, 32-bit TIFF/GeoTIFF and RAW raster export, glTF import, native file dialogs, prompt plans, CLI, MCP server and tile render farm are missing and listed in the app's Status dialog and `web/README.md`. Grids are capped at 4096×4096 (memory plan in `web/README.md` and measured numbers in `docs/MEASUREMENTS.md`; 8192×8192 stays closed), erosion is still single-threaded wasm (the worker result: the freeze is gone, wall time unchanged), and persistence is named browser-local slots with a 512 MiB budget each plus part-based `.tses` export/import (format version 2, 512 MiB budget; reads old single-blob version 1 files), with a project library (folders, tags, mask/splat layer contents in slot cards, visible refusal alerts) and no cross-device sync. Hardware GPU, Safari, iOS and a physical phone are untested; CI runs a separate Playwright Firefox check (Firefox 162.0.1 headed under Xvfb with llvmpipe software GL, 15/15 checks in `web/checks/firefox.json`) and a separate Linux Playwright WebKit check (27.2 headed under Xvfb, 12/12 checks in `web/checks/webkit.json`, not Safari).

- [x] Establish a real browser application with its own documented build and deployment pipeline. (proof: `web/README.md`, `web/scripts/build-web.mjs`, `.github/workflows/pages.yml` deploying `web/dist`; live at <https://opencodepers.github.io/terrane/>)
- [x] Keep the browser build continuously updated from approved changes to this repository; use preview deployments for testing and a stable release channel for users. (proof: Pages rebuilds on every push to main that touches `web/`, the WASM crates or the lockfile; separate `Preview build` workflow `.github/workflows/preview.yml` dispatched on main on 2027-01-01, run 53077351380 success, artifact `terrane-preview-53077351380` (857,064 bytes) with a not-stable page and link to the stable app; `pages.yml` untouched; `docs/measurements/v1.7.1-item6.md`)
- [x] Show the browser app's version/build identifier and make release status clear. (proof: header pill `1.3.0-web.1 · <commit>`, status line with solver version, grid, renderer and limits, Status dialog with what works, what is missing and what is not tested)
- [x] Support browser-native project creation, editing, saving, import and export wherever the underlying feature can run safely in a browser. (proof: presets and custom generators, erosion, brush edits with undo/redo, `.terrane` v2 save/open through `terrane-core`'s own reader/writer, PNG map, PNG view, OBJ, STL; asserted in `check-web.mjs`)
- [x] Use WebAssembly and WebGPU where they are supported and appropriate; provide a clear fallback or explain the limitation when a browser lacks a required capability. (proof: Rust/WASM core in `crates/terrane-web` running in a Web Worker; WebGL 2 mesh and map views with a WebGL 1 fallback; missing WebGL shows a message; no WebGPU renderer on the web side, stated in the Status dialog)
- [x] Keep browser work local-first. Do not make an account, subscription, paid service or cloud storage mandatory. (proof: static site, no network calls at runtime; `check-web.mjs` runs against the local static server)
- [x] Add browser-specific automated tests and smoke tests, including project round-trips and representative workflows. (proof: `web/scripts/check-web.mjs`: 67 checks covering generators, erosion, brush edits, undo/redo, maps, mesh views, PNG/OBJ/STL/project exports, Web Worker ownership and main-thread responsiveness during a 512×512 run, core progress counts, 1024×1024 and 2048×2048 generation/view/map, IndexedDB reload of terrain and undo at 256² and 2048², the 2048² four-map-snapshot memory test and restore, the 4096² plan refusal in a normal and capped-heap browser, named save slots (pick by name, rename, duplicate refusal, create from current terrain, delete), `.tses` part-based version 2 export/import at 256² and 2048² (four map-bearing undo snapshots), old version 1 single-blob import, over-budget refusal and invalid-file refusal, legacy-record migration, 1440 and 390 px, dark and light, WebGL 1, console errors; `.terrane` save → open round-trip asserted)
- [x] Track browser support and limitations explicitly. Do not mark a feature complete merely because the desktop implementation exists; verify it in the browser build. (proof: `web/README.md` "What works" / "What is missing against the desktop app" / "Memory plan and the 1,024 MiB grid budget" / "Local persistence (IndexedDB): named save slots and `.tses` files", the in-app Status dialog, the Limits section of `docs/releases/web-1.3.0-web.6.md`)
- [x] Preserve the native desktop application and its existing workflows. Browser limitations must not silently reduce desktop functionality. (proof: desktop crates and app unchanged apart from three additive helper refactors in `terrane-core` that produce the same bytes; the `.terrane` format is unchanged)
- [x] Do not claim desktop/browser feature parity until each relevant workflow has been tested in both environments. (proof: limits are listed in the app, README and release notes; no parity is claimed; hardware GPU, Firefox, Safari, iOS and physical phones are untested)

### New gaps found by the browser build

- [ ] Support grids above 2048×2048 on a host that can send COOP/COEP headers: the threaded preview now exists and runs erosion on 4 wasm threads behind COOP/COEP with a clean single-thread fallback (v1.9.0 item 5; `docs/measurements/v1.9.0-item5.md`), but 1.3.0-web.5 still prices 4096×4096 at 2,048 MiB planned and refuses it cleanly under the 1,024 MiB budget; higher grids wait for that work.
- [x] Real progress reporting from the core (1.3.0-web.3): `HydraulicErosion` / `ErosionProgress` in `terrane-core`, `tw_erode_begin`/`step`/`finish`, worker `erodeChunked`; check asserts 41 monotonic updates 0 → 20,000 droplets in 40 waves (`docs/releases/web-1.3.0-web.3.md`).
- [x] Wasm threads behind a COOP/COEP preview (v1.9.0 item 5; `docs/measurements/v1.9.0-item5.md`): optional 4-thread rayon wasm built with nightly `-Z build-std` + `rust-src` and `wasm-bindgen-rayon`, served by `npm run serve:threaded`; stable Pages stays single-threaded and the page falls back automatically with no console errors when `crossOriginIsolated`/`SharedArrayBuffer` are absent. Measured shared-VM medians: 512² 1396.2 vs 1497.7 ms, 1024² 1853.6 vs 1951.1 ms, outputs identical; ranges overlap, so no scaling claim.
- [x] Persist the working terrain and undo history in IndexedDB so a reload does not start from a fresh alpine preset (1.3.0-web.4): `tw_session_save`/`tw_session_load`, `web/src/persist.js`, 128 MiB cap with oldest-snapshot drops reported; check reloads at 256² (terrain + undo work after reload) and 2048² (save, reload, cap drop 3 snapshots, reload).
- [x] Write the memory plan for grids above 1024 and raise the ceiling only where the plan and browser test support it (1.3.0-web.4): plan in `web/README.md` and `docs/releases/web-1.3.0-web.4.md`; ceiling raised to 2048×2048; 4096×4096 not shipped (3.4 GiB worst case).
- [x] Multiple local save slots and exporting/importing the undo history between browsers (1.3.0-web.5): three IndexedDB slots with picker, active slot, migration from the version 1 record, per-slot summaries, clear, and `.tses` session export/import validated by `tw_session_load`; check keeps two terrains in slots 1 and 2, reloads, switches slots with undo, exports/imports and refuses bad/truncated files (`docs/releases/web-1.3.0-web.5.md`).
- [x] Named save slots (1.3.0-web.6): slots have names (slots 1–3 plus extra named slots), the Project panel picks by name, renames, saves the current terrain as a new named slot and deletes; duplicate/empty names are refused; legacy v1 `current` and v2 `slot-N` records migrate to 'Slot 1'…; check keeps 'Alpine ridge' (256²) and 'Island' (128²), reloads, picks by name, renames, refuses a duplicate, creates and deletes 'Alpine copy', and migrates a legacy `current` TSES record (`docs/releases/web-1.3.0-web.6.md`).
- [x] Fix the 2048² four-snapshot case (1.3.0-web.6): `tw_session_plan`, `tw_session_part`, `tw_session_stage_begin`/`target`/`part`/`commit`; snapshots stored one at a time as separate generation-keyed records with a 512 MiB per-slot budget priced before encoding (over budget refused, last save kept, no silent drops). Check stores 2048² current + 4 map-bearing undo snapshots = 419,431,640 bytes, 0 dropped, reload restores all 4 in 2,177 ms; measured wasm peak 675.1 MiB (707,854,336 bytes) against the 608 MiB plan and 1,024 MiB budget. 4096² and 8192² stay closed.
- [x] Part-based `.tses` export/import (1.3.0-web.7): format version 2 is a header plus separate snapshot parts (current, undo[0..], redo[0..]), priced against the 512 MiB per-slot budget and refused before encoding when over; the page encodes parts one at a time (`tw_session_part`), builds the header with `tw_session_container_header`, and imports by slicing parts from the file and staging them through `tw_session_stage_begin`/`target`/`part`/`commit`. Version 1 single-blob files (128 MiB cap) still read through `tw_session_load`. Check exports the 2048² session with four map-bearing undo snapshots as 419,431,822 bytes (header 170 bytes + 5 × 83,886,328 parts), imports it back to 4 undo, refuses an over-budget export header before encoding and an over-budget import header before reading parts, and imports an old v1 256² file; peak wasm 723.3 MiB after export and 1,044.5 MiB after import (stated, above the 1,024 MiB grid budget). 4096² and 8192² stay closed.
- [x] Bring the `.tses` import peak inside the 1,024 MiB grid budget (1.3.0-web.8): staged parts are freed as they stage (`tw_session_stage_begin` drops leftover input/output, `tw_session_stage_target`/`part` take the input buffer so each part's encoded copy is dropped after parsing, staged snapshots drop the derived sediment map and `tw_session_commit` swaps the old state out before rebuilding it, `tw_session_part` drops the previous output before encoding, `tw_session_load` takes its input); the page transfers each part to the worker and drops it. Check 68/68: 2048² export 419,431,822 bytes, peak 594.8 MiB; same-worker import restores 4 undo with peak 996.3 MiB (1,044,709,376 bytes, inside the 1,024 MiB budget; was 1,044.5 MiB in 1.3.0-web.7); fresh-worker import peak 579.6 MiB (607,715,328 bytes); stored-slot 2048² memory test peak 610.8 MiB; over-budget export/import refused before start, old v1 files still import. 4096² and 8192² stay closed.
- [x] Quote the fresh-worker `.tses` import peak as the import figure (1.3.0-web.9): fresh-worker import 579.6 MiB (607,715,328 bytes), restored 4 undo / 0 redo in 13,024 ms; same-worker export-then-import stress case 996.3 MiB (1,044,709,376 bytes) in 4,574 ms, inside the 1,024 MiB budget; stored-slot peak 610.8 MiB stays separate. Docs state which number a user sees (fresh worker after open/reload; same-worker only when importing in the same tab right after exporting) and why (wasm memory never shrinks). Check 69/69 adds the quoted-figure assertion. 4096² and 8192² stay closed.
- [x] Recycle the Web Worker after large session operations (1.3.0-web.10): when an export or import finishes and the engine is idle, the page drops the worker, starts a new one and re-imports the current terrain and undo/redo stacks through the part-based path (export parts reused; import parts encoded again), flushing a pending autosave first. Check 72/72: export recycle 594.8 → 514.7 MiB (3,186.6 ms, 4 undo / 0 redo and slot record kept); import recycle 996.3 → 514.7 MiB (3,501.2 ms; 3,065.2 ms in the next cycle); fresh-worker import (quoted import figure) 579.6 MiB (607,715,328 bytes); honest same-session figure 996.3 MiB (1,044,709,376 bytes) (import then recycle then import); stored-slot test 610.8 MiB. Recycling does not lower the import peak; it is worth its cost after an import when more work follows (481.6 MiB headroom), marginal after an export (80.1 MiB). 4096² and 8192² stay closed.
- [x] Project library: folders and tags over named browser-local slots, and part-based `.tses` export that keeps slot name, folder and tags (v1.7.0 PR #29; `docs/measurements/v1.7.0-item4.md`). Folders/tags live in this browser profile only, stated in the panel.
- [ ] Local saves synced between browsers or devices (needs a server and is against the local-first rule without an explicit opt-in; browser-local slots, folders, tags and `.tses` files exist).
- [x] Measure the 2048² memory peak and test a 4096² clean refusal under a capped heap (1.3.0-web.5): plan corrected to current + 4 map-bearing snapshots = 480 MiB raw + 128 MiB copy = 608 MiB at 2048²; measured wasm peak 674.6 MiB (`WebAssembly.Memory.buffer.byteLength` high-water); 4096² plans 2,048 MiB and is refused before allocation in the normal browser and under `--js-flags=--max-old-space-size=96` (`?grid=4096`), page alive and 128² still generates.
- [x] Browser mask layers and protect masks in erosion with the same core evaluation (`project_protect_mask` + `combine_with_mask`), and the six extended erosion processes through `ProcessParams::apply_masked` (v1.7.0 item 5 and the item 2 swap; `docs/measurements/v1.7.0-item{5,2}.md`).
- [ ] Bring the remaining desktop feature set to the browser where it can run safely: GPU erosion (masks/splat, rivers/roads, pad editing, protect masks in erosion, extended processes, stratification hardness, material layers with weights, shared-core node graph, colour/albedo stacks and PNG textures with channel previews and bake, RAW32 normal/aux map export, multi-file glTF folder/ZIP import and sandboxed plugin nodes are done: v1.7.1 items 2/4, v1.7.2 items 3/4, v1.8.0 round-3 items 3/4 and v1.9.0 items 2-4; `docs/measurements/v1.9.0-item{2,3,4}.md`).
- [x] Browser pad editing (draw, move, edit and remove pads on the map through the project protect mask path, saved in `.terrane` and `.tses`) and mesh objects with CSG (union, subtract and intersect with the heightfield and between objects through shared core code; measured at 512² and 1024² off the main thread) (v1.7.1 items 3 and 4; `docs/measurements/v1.7.1-item{3,4}.md`).
- [x] Browser import of EXR (fixture read-back), TIFF, GeoTIFF and RAW (raw16/raw32) heightfields and glTF/GLB scene export, each through one shared core path with committed fixtures (v1.7.0 item 3; `docs/measurements/v1.7.0-item3.md`).
- [x] Browser 16-bit TIFF and GeoTIFF export and OBJ/STL mesh import through shared core paths, with committed real fixtures read back in tests and clear refusals (v1.7.1 item 5; `docs/measurements/v1.7.1-item5.md`).
- [x] Browser import/export for the remaining interchange formats: normal/aux RAW32 export and multi-file glTF import with external buffers and images read from a picked folder or ZIP, through shared core paths with committed fixtures and refusals listed in `docs/INTERCHANGE.md` (v1.9.0 item 3; `docs/measurements/v1.9.0-item3.md`; 32-bit TIFF/GeoTIFF and height RAW32 were v1.7.2 item 5).
- [ ] Native-style file dialogs in the browser (picked folder/ZIP and file inputs work; the browser has no OS-native save/save-as dialog).
- [x] Browser colour/albedo stacks and PNG textures (v1.9.0 item 2; `docs/measurements/v1.9.0-item2.md`): colour, slope, height, noise, splat-mask and texture layers, tiling/scale/rotation/triplanar, material channel previews, core bake, `.terrane` round trip, workbench case and 1440/390 dark/light screenshots (2D map previews, not 3D PBR shading).
- [x] Browser plugin nodes (v1.9.0 item 4; `docs/measurements/v1.9.0-item4.md`): picked `.wasm`/`.wat` runs through the shared core sandbox, broken and wrong-ABI fixtures refused, one undo step, workbench case and screenshots; bytes stay in browser session state.
- [ ] Add a hardware-GPU, Firefox, Safari and iOS Safari browser test result to the check evidence; the current evidence is headless Chromium with SwiftShader only.

### Agent instructions

Treat this file as the canonical roadmap for this repository. Update the existing sections and checkboxes in place; do not create a competing roadmap or copy this roadmap into another file. Preserve the current release history, evidence requirements, known limitations and project-specific scope. Never mark work as done without implementation and verification evidence. Browser work is planned until the relevant checkbox is checked with proof. Do not infer that a browser version already exists from this roadmap entry.
