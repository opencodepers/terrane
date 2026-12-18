# Terrane

**A free, MIT, native terrain studio: procedural heightfields, erosion, node graph, brush tools, a desktop editor, maps, meshes and offscreen renders. Rust + wgpu. No web wrapper, no Python.**

[![CI](https://github.com/opencodepers/terrane/actions/workflows/ci.yml/badge.svg)](https://github.com/opencodepers/terrane/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/opencodepers/terrane)](https://github.com/opencodepers/terrane/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust 1.88](https://img.shields.io/badge/rust-1.88-orange.svg)](rust-toolchain.toml)

![Terrane editor with live terrain viewport and node graph](examples/renders/editor.png)

## What it is

Terrane is a terrain tool in the class of World Machine, Gaea and World Creator,
built as a native desktop editor, a command line program and a stdio MCP server
in one Rust workspace of five crates.

Version 0.2.0 is **Interactive editor and node graph**:

- **Editor** (`terrane-app`, new in 0.2.0): a native winit + wgpu window with a
  custom Meridian-style immediate-mode UI. Orbit camera and live shaded terrain
  viewport, node graph panel, brush and parameter panels, open/save `.terrane`
  projects, clear, undo and redo. Default 1440x900, minimum 960x640.
- **Node graph**: generator, scalar, mask, operation, erosion, thermal and
  output nodes with typed ports (heightfield, scalar, mask). Add, move, connect,
  disconnect, delete and edit parameters; evaluation runs through the same
  deterministic `terrane-core` code as the CLI, so results match bit for bit.
  Undo/redo covers graph edits, brush strokes and Clear.
- **Brush tools** on the viewport: raise, lower, smooth and flatten, each with
  radius and strength, applied as undoable edits to the active heightfield.
- **`.terrane` v2 projects**: the node graph is embedded as JSON in the header.
  Version 1 files still open and rewrite cleanly as v2.
- **Realtime preview**: reduced-resolution terrain while orbiting or dragging,
  then a progressive refine when the view is idle.
- **CLI and MCP**: `graph validate`, `graph run` and `brush` commands plus batch
  jobs; 14 top-level CLI commands and 12 MCP tools (three new graph/brush tools).
- Still here from 0.1.0: dense float32 heightfields (16x16 to 8192x8192),
  generators (fBm, ridged, billow, domain warp, island, terraces, gradient),
  ten operations, hydraulic and thermal erosion with stored maps, PNG/RAW/OBJ/
  STL exports, and the wgpu offscreen renderer (hillshade, self-shadow, horizon
  AO, materials, water, haze, wireframe).

Not in 0.2.0 yet: mask generators or mask editing data, splat maps, textures,
road or river carving, prompt tools and EXR/TIFF exports. Those are later
milestones on the [roadmap](docs/ROADMAP.md).

## Editor quick start

Build the workspace from source with Rust 1.88.0 (pinned in
`rust-toolchain.toml`):

```bash
cargo build --release --locked
./target/release/terrane --version       # terrane 0.2.0
./target/release/terrane-app --version   # terrane-app 0.2.0
./target/release/terrane-app             # open the editor on the demo graph
```

The editor opens on a built-in eight-node alpine graph (fBm + ridged, blend,
curve, autolevel, hydraulic erosion, thermal erosion, output) at 512x512.

- **Viewport**: Orbit tool (1) drags to orbit; with any brush tool, left-drag
  paints and right-drag orbits. Shift+right-drag pans, the wheel zooms. Tools:
  Orbit, Raise, Lower, Smooth, Flatten (keys 1 to 5); radius and strength
  sliders on the left.
- **Node graph**: click a node to select and edit it in the left panel (use
  `-` / `+` on parameter rows). Drag nodes to move them. Drag from an output
  port dot to an input port dot to connect; right-click a link to disconnect;
  Delete removes the selected node (the only Output node cannot be removed).
  Add nodes from the palette; press G or click Eval to evaluate.
- **Files**: New (Ctrl+N), Open (Ctrl+O, `.terrane` v1 or v2), Save (Ctrl+S),
  Clear (fills the active heightfield with 0.5, undoable), Undo (Ctrl+Z), Redo
  (Ctrl+Shift+Z or Ctrl+Y), Shade (M switches clay/colour), R resets the
  camera. Open and Save use a simple path prompt.
- **Headless modes**: `terrane-app --snapshot out.png --width 1440 --height 900
  --backend vulkan` renders the whole UI offscreen (works on llvmpipe with no
  display); `--bench-preview` measures the preview path; `--smoke --frames 3`
  opens the real window, renders frames and tests a brush dab and undo.

The editor is not in the prebuilt archives in 0.2.0; the archives keep the
0.1.0 layout (`terrane`, `terrane-mcp`). Build `terrane-app` from source as
above.

## Install

Prebuilt archives are on the [Releases page](https://github.com/opencodepers/terrane/releases/tag/v0.2.0):

| Platform | Asset |
| --- | --- |
| Linux x86_64 | `terrane-v0.2.0-linux-x86_64.tar.gz` |
| macOS arm64 (Apple silicon) | `terrane-v0.2.0-macos-arm64.tar.gz` |
| Windows x86_64 | `terrane-v0.2.0-windows-x86_64.zip` |
| Source | `terrane-v0.2.0-source.tar.gz` |

Each archive has a `.sha256` file and `terrane-v0.2.0-SHA256SUMS.txt` lists all
four. Unpack, then check the binary:

```bash
tar -xzf terrane-v0.2.0-linux-x86_64.tar.gz
./terrane-v0.2.0-linux-x86_64/terrane --version   # terrane 0.2.0
```

The archives contain `terrane` and `terrane-mcp` (plus `LICENSE` and this
README). No admin rights and no runtime installer are needed. On Linux the
renderer and editor need a Vulkan or OpenGL driver; Mesa lavapipe is enough on
a headless server for offscreen rendering. The source archive contains the full
workspace including `terrane-app` and `Cargo.lock`.

## CLI quickstart

```bash
# Make a preset terrain with the new v2 format
terrane new --preset alpine --size 1024 --out alpine.terrane

# Validate and run a node graph, then brush it and inspect the project
terrane graph validate --file graph.json --json
terrane graph run --file graph.json --out graph.terrane --size 512 --json
terrane info --in graph.terrane --json          # format_version 2, graph summary
terrane brush --in graph.terrane --out brushed.terrane \
  --tool raise --x 0.5 --y 0.5 --radius 0.15 --strength 0.2 --json

# Classic generator and erosion steps, export and render
terrane gen --out hills.terrane --generator fbm --size 1024 --seed 7 \
  --ops '[{"op":"blend","layer":{"kind":"generator","generator":{"type":"ridged","seed":38,"frequency":3.2,"octaves":8}},"amount":0.45}]'
terrane erode --in hills.terrane --out hills.terrane --droplets 150000 --seed 3
terrane thermal --in hills.terrane --out hills.terrane --talus 35 --strata 9
terrane maps --in hills.terrane --out-dir maps
terrane export --in hills.terrane --out hill.obj --format obj --max-vertices 512
terrane render --in hills.terrane --out hills.png --mode colour --width 1440 --height 900

# MCP server over stdio (12 tools)
terrane mcp
```

All commands accept `--json`. `terrane batch --file plan.json` runs a list of
jobs in one process, including `graph` (`action: "validate" | "run"`) and
`brush` jobs. See [docs/CLI.md](docs/CLI.md), [docs/MCP.md](docs/MCP.md) and
[docs/SPEC.md](docs/SPEC.md) for the graph schema and brush formulas.

## Showcase

All images come from the release binary through
[`scripts/build-showcase.sh`](scripts/build-showcase.sh). The editor images are
rendered by `terrane-app --snapshot` with the same layout and draw code as the
window:

![Editor at 1440x900](examples/renders/editor.png)

| Editor, erosion node selected | Editor at the 960x640 minimum size |
| --- | --- |
| ![Editor with erosion node selected](examples/renders/editor-graph.png) | ![Editor minimum size](examples/renders/editor-min.png) |

Erosion before/after uses the same terrain, camera, sun and exposure:

| Before erosion | After hydraulic and thermal erosion |
| --- | --- |
| ![Before](examples/renders/erosion-before.png) | ![After](examples/renders/erosion-after.png) |

| Shaded relief | Ridge close-up |
| --- | --- |
| ![Shaded relief](examples/renders/shaded.png) | ![Ridges](examples/renders/ridges-closeup.png) |

| Large overview | Flow accumulation map |
| --- | --- |
| ![Overview](examples/renders/overview-large.png) | ![Flow](examples/renders/flow.png) |

![Wireframe](examples/renders/wireframe.png)

## Measured numbers

Measured on the **Freebuff cloud VM `tl9amwnysw`**: 2 online vCPUs of an
AMD Ryzen 7 3800X, 3.8 GiB RAM, Linux 7.0.0-38-generic x86_64, no display.
Renders, previews and editor snapshots ran on **llvmpipe (LLVM 20.1.2,
256 bits)**, Mesa's software Vulkan driver. Release build, single runs; a
shared VM adds about 10 to 30 percent run-to-run noise on the slower rows. Full
tables and caveats are in [docs/PERFORMANCE.md](docs/PERFORMANCE.md).

Editor, graph and brush (0.2.0, same VM):

| Task (Freebuff cloud VM: 2 vCPU Ryzen 7 3800X, 3.8 GiB RAM, llvmpipe) | Time |
| --- | --- |
| Editor graph evaluation, 8 nodes, 512x512 (30k droplet erosion) | 1,560 ms |
| Editor interactive preview frame, 0.4 scale (warm average, 1440x900) | 82.3 ms |
| Editor refine to full resolution frame | 286.0 ms |
| Offscreen editor snapshot 1440x900 (process wall time) | 2.32 s |
| `terrane graph run` 8 nodes, 512x512 | 1,766 ms |
| `terrane brush` one raise dab, 512x512 | 23 ms |

Core and renderer (0.1.0 tables, same VM):

| Task (Freebuff cloud VM: 2 vCPU Ryzen 7 3800X, 3.8 GiB RAM, llvmpipe) | Time |
| --- | --- |
| Generate domain warp 1024x1024 | 0.20 s |
| Generate domain warp 2048x2048 | 0.79 s |
| Generate fBm 4096x4096 (peak RSS 132 MB) | 1.80 s |
| Hydraulic erosion 1024x1024, 150,000 droplets | 11.41 s |
| Hydraulic erosion 2048x2048, 300,000 droplets | 54.73 s |
| Thermal erosion 1024x1024, 40 iterations + strata | 1.33 s |
| Save / load 2048x2048 with 4 maps | 0.23 s / 0.12 s |
| Export 7 PNG maps 2048x2048 | 8.31 s |
| Render 1280x800 colour (llvmpipe) | 1.13 s |
| Render 1920x1080 colour (llvmpipe) | 1.68 s |
| Render 1280x800 wireframe (llvmpipe) | 0.12 s |

Hardware GPU timing (render or editor) has **not** been measured.

## Limits and honest notes

- **Editor: one window on one machine.** The editor was built and run on the
  headless VM through its offscreen snapshot and preview paths (llvmpipe
  Vulkan). The build VM has no X server and no root to install Xvfb, so the
  windowed path is exercised only by the CI smoke test under Xvfb
  (`terrane-app --smoke --frames 3 --backend vulkan`). It has not been tried on
  a physical GPU or on macOS/Windows. On llvmpipe a reduced preview frame takes
  about 60 ms, so interaction is usable but not smooth on software rendering.
- **Not in the editor yet.** Masks are only constant numeric mask nodes; mask
  generators (slope, height, curvature, flow), mask editing, splats, texture
  painting, road/river carving, mesh objects, prompt tools and EXR/TIFF are
  later milestones. Graph nodes have fixed parameter rows and no scrolling;
  at the 960x640 minimum, long parameter lists (for example erosion) show the
  rows that fit above the status line. Open/Save use a path text prompt, not a
  native file dialog.
- **Platforms.** The Linux archive was unpacked and run on this VM
  (`terrane --version` prints `terrane 0.2.0`). The macOS arm64 and Windows
  x86_64 archives are built by GitHub Actions runners and were not executed on
  this VM, so they are unverified at runtime. Binaries are not code-signed or
  notarised. The prebuilt archives contain `terrane` and `terrane-mcp`;
  `terrane-app` is built from source.
- **Determinism.** Same seed, parameters and graph give bit-identical results
  for any thread count on the same build and platform. The editor, CLI and MCP
  share one graph evaluator and one brush implementation. Cross-platform
  bit-identity is not claimed because libm `sin`/`cos`/`pow` can differ in the
  last bit between platforms.
- **Grid size.** 16 to 8192 per side. 4096x4096 was generated and measured;
  8192x8192 is accepted by the format and code but was not benchmarked. The
  editor demo graph runs at 512x512.
- **Water plane.** Island presets (most of the border below sea level) draw an
  open sea to the horizon. Closed terrains draw water only inside the tile.
- **Benchmarks** are single runs on a shared cloud VM, not averages with error
  bars. They describe this VM, not your hardware.
- **Meshes.** OBJ and STL use a vertex stride; for large grids pick
  `--max-vertices` or `--stride` deliberately so the mesh stays manageable.

## Documentation

- [docs/SPEC.md](docs/SPEC.md) - formats (v1/v2), graph schema, brush formulas, algorithms and guarantees
- [docs/ROADMAP.md](docs/ROADMAP.md) - what shipped and what ships next, up to v1.0.0
- [docs/CHANGELOG.md](docs/CHANGELOG.md) - release notes for 0.2.0 and 0.1.0
- [docs/DECISIONS.md](docs/DECISIONS.md) - design choices and why
- [docs/CLI.md](docs/CLI.md) - every command and flag
- [docs/MCP.md](docs/MCP.md) - MCP protocol and all 12 tools
- [docs/PERFORMANCE.md](docs/PERFORMANCE.md) - benchmark method and full results
- [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md) - build, test and style rules
- [docs/BRAND.md](docs/BRAND.md) - Meridian palette, editor look and brand rules

## License

MIT. See [LICENSE](LICENSE).
