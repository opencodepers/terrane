# Changelog

All notable changes to Terrane are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and
Terrane uses [Semantic Versioning](https://semver.org/).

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

[0.2.0]: https://github.com/opencodepers/terrane/releases/tag/v0.2.0
[0.1.0]: https://github.com/opencodepers/terrane/releases/tag/v0.1.0
