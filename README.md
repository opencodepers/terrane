# Terrane

**A free, MIT, native terrain studio: procedural heightfields, erosion, editable masks, splat maps, PNG textures, an albedo colour layer stack, baked material channels, node graph, brush tools, a desktop editor, maps, meshes and offscreen renders. Rust + wgpu. No web wrapper, no Python.**

[![CI](https://github.com/opencodepers/terrane/actions/workflows/ci.yml/badge.svg)](https://github.com/opencodepers/terrane/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/opencodepers/terrane)](https://github.com/opencodepers/terrane/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust 1.88](https://img.shields.io/badge/rust-1.88-orange.svg)](rust-toolchain.toml)

![Terrane editor with the colour/texture panel and a textured terrain view](examples/renders/editor-texture.png)

## What it is

Terrane is a terrain tool in the class of World Machine, Gaea and World Creator,
built as a native desktop editor, a command line program and a stdio MCP server
in one Rust workspace of five crates.

Version 0.4.0 is **Texture and colour splatting**:

- **Albedo layer stack** stored in the project: `colour`, `slope`, `height`,
  `noise`, `splat_mask` and `texture` layers, each with opacity, blend mode
  (`normal`, `multiply`, `add`, `screen`, `overlay`), an optional mask (mask
  layer or splat material weight) and an enabled flag.
- **PNG texture import**: textures are stored as RGBA8 with a name and kind
  (`albedo`, `roughness`, `normal`) and sampled with tiling, scale, rotation
  and triplanar projection on slopes (or planar projection).
- **Material channels**: albedo, roughness and normal baked at grid resolution
  and blended in the offscreen renderer and the editor's live terrain shader:
  baked albedo as surface colour, roughness on specular strength and power,
  normal map on the shading normal. Projects without material data render
  exactly as before.
- **Colour-map bake and export**: `terrane bake` writes the colour map PNG
  (optionally roughness and normal PNGs) at grid resolution; the colour map is
  also available as `maps --maps albedo` (included in default `maps` when the
  project has albedo or splat data) and `export --format png8 --map albedo`.
  The bake is deterministic and available from the CLI, batch jobs and MCP.
- **Editor colour and texture support**: a `COLOUR / TEXTURE` panel for adding
  and editing colour layers, texture layers and roughness, all undoable; a
  Texture viewport view (key V) showing the baked colour map; Terrain and
  Shaded views use baked material channels when present; snapshot flags
  `--view texture` and `--colour-layer NAME`.
- **`.terrane` format v4**: optional `textures` and `albedo` metadata in the
  JSON header, with raw RGBA8 texture pixels after the float channels. Version
  1, 2 and 3 files still open and rewrite cleanly as v4.
- **CLI, MCP and batch**: new `texture`, `albedo` and `bake` commands, **19
  top-level CLI commands**, **26 MCP tools** and new batch actions. Everything
  runs through the same deterministic `terrane-core` code as the editor.
- **236 tests**, fmt and clippy clean; 130 core, 39 CLI, 36 MCP, 14 render and
  17 app tests.
- Still here from 0.3.0, 0.2.0 and 0.1.0: editable masks and splat maps with
  mask inputs on generators, operations and erosion; the native winit + wgpu
  editor with node graph, orbit camera, live preview, realtime refine and
  brush tools; dense float32 heightfields (16x16 to 8192x8192); procedural
  generators (fBm, ridged, billow, domain warp, island, terraces, gradient);
  ten heightfield operations; hydraulic and thermal erosion with stored maps;
  PNG/RAW/OBJ/STL exports; and the wgpu offscreen renderer (hillshade,
  self-shadow, horizon AO, materials, water, haze, wireframe).

Not in 0.4.0 yet: road and river carving, mesh objects, prompt tools and
EXR/TIFF exports. Those are later milestones on the
[roadmap](docs/ROADMAP.md); v0.5.0 "Mesh, road and river carving" is next.
Normal maps are imported and blended, but 0.4.0 has no normal-map generator.

## Editor quick start

Build the workspace from source with Rust 1.88.0 (pinned in
`rust-toolchain.toml`):

```bash
cargo build --release --locked
./target/release/terrane --version       # terrane 0.4.0
./target/release/terrane-app --version   # terrane-app 0.4.0
./target/release/terrane-app             # open the editor on the demo graph
```

The editor opens on a built-in nine-node alpine graph (fBm + ridged, blend,
curve, autolevel, a height mask limiting hydraulic erosion, thermal erosion,
output) at 512x512, with masks `highlands`, `slope`, `valley` and a four-material
splat map (`grass`, `rock`, `sand`, `snow`).

- **Viewport**: Orbit tool (1) drags to orbit; with any brush tool, left-drag
  paints and right-drag orbits. Shift+right-drag pans, the wheel zooms. Tools:
  Orbit, Raise, Lower, Smooth, Flatten, Mask, Splat (keys 1 to 7); radius and
  strength sliders on the left. V cycles Terrain, Mask, Splat and Texture
  views.
- **Masks and splats**: the `MASKS / SPLATS` panel cycles view, active mask and
  active material; assigns the active material from the active mask; creates
  noise or height masks; inverts or blurs a mask; and adds mask generator or
  mask operation nodes. Mask and splat painting use the same soft dab falloff as
  terrain brushes and are undoable.
- **Colour and textures**: the `COLOUR / TEXTURE` panel adds colour layers
  (cycling palette), cycles layer, blend and texture, adjusts opacity and
  roughness base, toggles and removes layers, and adds a texture layer from the
  stored albedo textures; edits are undoable. Load textures with
  `terrane texture import` first (the editor has no PNG file picker).
- **Node graph**: click a node to select and edit it in the left panel (use
  `-` / `+` on parameter rows). Drag nodes to move them. Drag from an output
  port dot to an input port dot to connect; right-click a link to disconnect;
  Delete removes the selected node (the only Output node cannot be removed).
  Add nodes from the palette; press G or click Eval to evaluate.
- **Files**: New (Ctrl+N), Open (Ctrl+O, `.terrane` v1, v2, v3 or v4), Save
  (Ctrl+S), Clear (fills the active heightfield with 0.5, undoable), Undo
  (Ctrl+Z), Redo (Ctrl+Shift+Z or Ctrl+Y), Shade (M switches clay/colour), R
  resets the camera. Open and Save use a simple path prompt.
- **Headless modes**: `terrane-app --snapshot out.png --width 1440 --height 900
  --backend vulkan` renders the whole UI offscreen (works on llvmpipe with no
  display, or `--open project.terrane --view texture --colour-layer NAME`);
  add `--view terrain|mask|splat|texture`, `--mask-name NAME`, `--material
  NAME`, `--colour-layer NAME` to choose the state. `--bench-preview` measures
  the preview path and mask/splat painting; `--smoke --frames 3` opens the real
  window, renders frames and tests a brush dab and undo.

The editor is not in the prebuilt archives in 0.4.0; the archives keep the
layout `terrane`, `terrane-mcp`, `LICENSE`, `README.md`. Build `terrane-app`
from source as above.

## Install

Prebuilt archives are on the [Releases page](https://github.com/opencodepers/terrane/releases/tag/v0.4.0):

| Platform | Asset |
| --- | --- |
| Linux x86_64 | `terrane-v0.4.0-linux-x86_64.tar.gz` |
| macOS arm64 (Apple silicon) | `terrane-v0.4.0-macos-arm64.tar.gz` |
| Windows x86_64 | `terrane-v0.4.0-windows-x86_64.zip` |
| Source | `terrane-v0.4.0-source.tar.gz` |

Each archive has a `.sha256` file and `terrane-v0.4.0-SHA256SUMS.txt` lists all
four. Unpack, then check the binary:

```bash
tar -xzf terrane-v0.4.0-linux-x86_64.tar.gz
./terrane-v0.4.0-linux-x86_64/terrane --version   # terrane 0.4.0
```

The archives contain `terrane` and `terrane-mcp` (plus `LICENSE` and this
README). No admin rights and no runtime installer are needed. On Linux the
renderer needs a Vulkan or OpenGL driver; Mesa lavapipe is enough on a headless
server for offscreen rendering. The source archive contains the full workspace
including `terrane-app` and `Cargo.lock`.

## CLI quickstart

```bash
# Make a terrain, erode it and build masks from the result
terrane new --preset alpine --size 1024 --out alpine.terrane
terrane erode --in alpine.terrane --out alpine.terrane --preset alpine --seed 7
terrane mask generate --in alpine.terrane --name slope --kind slope --min-deg 5 --max-deg 55 --json
terrane mask generate --in alpine.terrane --name snowline --kind height --low 0.62 --high 0.88 --json
terrane mask op --in alpine.terrane --name rock --op combine --a slope --b snowline --mode screen --json
terrane mask paint --in alpine.terrane --name painted --x 0.5 --y 0.5 --radius 0.2 --strength 0.8 --json
terrane mask export --in alpine.terrane --name slope --out slope.png --json

# Assign material weights, paint them, and export 8-bit splat PNGs
terrane splat assign --in alpine.terrane --material grass --weight 1.0 --json
terrane splat assign --in alpine.terrane --material rock --mask slope --weight 0.9 --json
terrane splat assign --in alpine.terrane --material snow --mask snowline --weight 1.0 --json
terrane splat export --in alpine.terrane --out-dir splats --prefix splat --json

# Mask-limited erosion and thermal relaxation
terrane erode --in alpine.terrane --out alpine.terrane --droplets 150000 --mask painted --json
terrane thermal --in alpine.terrane --out alpine.terrane --talus 35 --strata 9 --mask slope --json

# Import PNG textures, build the albedo stack and bake material channels
terrane texture import --in alpine.terrane --png ground.png --name ground --kind albedo --json
terrane texture import --in alpine.terrane --png rough.png --name rough --kind roughness --json
terrane albedo layer --in alpine.terrane --name base --kind colour --color 0.22,0.34,0.18 --opacity 0.9 --json
terrane albedo layer --in alpine.terrane --name ground --kind texture --texture ground --tiling 2 --rotation 15 --opacity 0.55 --json
terrane albedo layer --in alpine.terrane --name rock --kind slope --min-deg 22 --max-deg 55 --color 0.45,0.42,0.38 --mask slope --json
terrane albedo layer --in alpine.terrane --name snow --kind height --low 0.68 --high 0.9 --color 0.93,0.95,0.98 --json
terrane albedo layer --in alpine.terrane --name mottle --kind noise --frequency 9 --color-a 0.12,0.16,0.1 --color-b 0.55,0.58,0.45 --blend overlay --mask wetness --json
terrane albedo roughness --in alpine.terrane --base 0.55 --texture rough --strength 0.6 --json
terrane bake --in alpine.terrane --out colour.png --roughness rough.png --normal normal.png --json
terrane render --in alpine.terrane --out albedo.png --mode colour --width 1440 --height 900 --json

# Node graph, info, export and render
terrane graph validate --file graph.json --json
terrane graph run --file graph.json --out graph.terrane --size 512 --json
terrane info --in graph.terrane --json          # format_version 4, textures, albedo, masks, splat, graph summary
terrane brush --in graph.terrane --out brushed.terrane \
  --tool raise --x 0.5 --y 0.5 --radius 0.15 --strength 0.2 --json
terrane maps --in alpine.terrane --out-dir maps
terrane render --in alpine.terrane --out alpine.png --mode colour --width 1440 --height 900

# MCP server over stdio (26 tools)
terrane mcp
```

All commands accept `--json`. `terrane batch --file plan.json` runs a list of
jobs in one process, including `graph`, `brush`, `mask`, `splat`, `texture`,
`albedo` and `bake` jobs. See
[docs/CLI.md](docs/CLI.md), [docs/MCP.md](docs/MCP.md) and
[docs/SPEC.md](docs/SPEC.md) for the texture, albedo, mask, splat and graph schemas.

## Showcase

All images come from the release binary through
[`scripts/build-showcase.sh`](scripts/build-showcase.sh). The editor images are
rendered by `terrane-app --snapshot` with the same layout and draw code as the
window:

| Textured and colour-splatted terrain | Textured close-up |
| --- | --- |
| ![Textured terrain](examples/renders/textured-terrain.png) | ![Textured close-up](examples/renders/textured-closeup.png) |

| Baked colour map (grid resolution) | Baked roughness map |
| --- | --- |
| ![Baked colour map](examples/renders/bake-colour.png) | ![Baked roughness map](examples/renders/bake-roughness.png) |

| Editor Texture view with colour/texture panel | Editor Terrain view with material channels |
| --- | --- |
| ![Editor texture view](examples/renders/editor-texture.png) | ![Editor textured terrain](examples/renders/editor-textured.png) |

| Editor with mask/splat panel (splat view) | Editor in mask view |
| --- | --- |
| ![Editor splat view](examples/renders/editor-splat.png) | ![Editor mask view](examples/renders/editor-mask.png) |

| Splat-weighted 3D terrain | Combined splat preview |
| --- | --- |
| ![Splat-weighted terrain](examples/renders/splat-terrain.png) | ![Splat preview](examples/renders/splat-preview.png) |

Mask previews (8-bit grayscale PNGs exported from the project masks):

| Slope mask | Flow mask | Wetness mask | Snowline height mask |
| --- | --- | --- | --- |
| ![Slope mask](examples/renders/mask-slope.png) | ![Flow mask](examples/renders/mask-flow.png) | ![Wetness mask](examples/renders/mask-wetness.png) | ![Snowline mask](examples/renders/mask-snowline.png) |

Splat material planes (8-bit grayscale, weights per cell):

| Grass | Rock | Snow |
| --- | --- | --- |
| ![Grass plane](examples/renders/splat-grass.png) | ![Rock plane](examples/renders/splat-rock.png) | ![Snow plane](examples/renders/splat-snow.png) |

Earlier renders are kept: the default editor and node graph views, erosion
before/after, shaded relief, ridge close-up, island colour, large overview,
flow map and wireframe:

| Editor | Erosion node selected | Minimum size |
| --- | --- | --- |
| ![Editor](examples/renders/editor.png) | ![Editor graph](examples/renders/editor-graph.png) | ![Editor minimum](examples/renders/editor-min.png) |

| Before erosion | After hydraulic and thermal erosion |
| --- | --- |
| ![Before](examples/renders/erosion-before.png) | ![After](examples/renders/erosion-after.png) |

| Shaded relief | Ridge close-up |
| --- | --- |
| ![Shaded relief](examples/renders/shaded.png) | ![Ridges](examples/renders/ridges-closeup.png) |

| Large overview | Flow accumulation map |
| --- | --- |
| ![Overview](examples/renders/overview-large.png) | ![Flow](examples/renders/flow.png) |

![Island colour](examples/renders/colour.png)
![Wireframe](examples/renders/wireframe.png)

## Measured numbers

Measured on the **Freebuff cloud VM `tl9amwnysw`**: 2 online vCPUs of an
AMD Ryzen 7 3800X, 3.8 GiB RAM, Linux 7.0.0-38-generic x86_64, no display.
Renders, previews and editor snapshots ran on **llvmpipe (LLVM 20.1.2,
256 bits)**, Mesa's software Vulkan driver. Release build, single runs; a
shared VM adds run-to-run noise. Full tables and caveats are in
[docs/PERFORMANCE.md](docs/PERFORMANCE.md).

Textures, albedo layers and bake (0.4.0, same VM, 1024x1024):

| Task (Freebuff cloud VM: 2 vCPU Ryzen 7 3800X, 3.8 GiB RAM, llvmpipe) | Time |
| --- | --- |
| Texture import 1024x1024 albedo / roughness, 512x512 albedo (incl. save) | 162 / 175 / 166 ms |
| Albedo layer colour / texture / splat-mask / slope / height / noise | 164 / 172 / 199 / 610 / 244 / 217 ms |
| Albedo roughness with texture / normal channel setting | 222 / 197 ms |
| Bake albedo + roughness + normal 1024x1024 PNG (six layers, three textures) | 781 ms |
| Bake albedo only / `maps --maps albedo` | 753 / 730 ms |
| Colour render 1280x800 with baked material channels (llvmpipe) | 1,390 ms |

Masks, splats and masked erosion (0.3.0, same VM, 1024x1024):

| Task (Freebuff cloud VM: 2 vCPU Ryzen 7 3800X, 3.8 GiB RAM, llvmpipe) | Time |
| --- | --- |
| Mask generate slope / height / curvature (each saves project) | 98 / 101 / 131 ms |
| Mask generate flow / wetness / noise / painted | 163 / 126 / 195 / 210 ms |
| Mask op combine / invert / blur / erode / dilate / levels | 180 / 185 / 221 / 218 / 279 / 250 ms |
| Mask paint one dab, mask export 8-bit PNG | 175 / 203 ms |
| Hydraulic erosion with height mask, 150k droplets | 12,252 ms |
| Thermal erosion with noise mask, 40 iterations, strata 9 | 1,369 ms |
| Splat assign grass / rock / snow | 299 / 321 / 320 ms |
| Splat export 3 planes + combined preview (4 PNG8) | 563 ms |
| Editor mask paint average per dab (10 dabs total 3.09 ms) | 0.31 ms |
| Editor splat paint average per dab (10 dabs total 28.09 ms) | 2.81 ms |
| Editor graph evaluation, 9 nodes, 512x512, masked 30k erosion | 2,031 ms |
| Editor interactive preview frame after warm-up (1440x900, 0.4 scale) | 68.3 to 80.4 ms |
| Editor refine to full resolution frame | 318.6 ms |

Earlier measured tables on the same VM (0.1.0 and 0.2.0):

| Task (Freebuff cloud VM: 2 vCPU Ryzen 7 3800X, 3.8 GiB RAM, llvmpipe) | Time |
| --- | --- |
| Generate domain warp 1024x1024 | 0.20 s |
| Generate domain warp 2048x2048 | 0.79 s |
| Generate fBm 4096x4096 (peak RSS 132 MB) | 1.80 s |
| Hydraulic erosion 1024x1024, 150,000 droplets (unmasked) | 11.41 s |
| Hydraulic erosion 2048x2048, 300,000 droplets | 54.73 s |
| Thermal erosion 1024x1024, 40 iterations + strata | 1.33 s |
| Save / load 2048x2048 with 4 maps | 0.23 s / 0.12 s |
| Export 7 PNG maps 2048x2048 | 8.31 s |
| Render 1280x800 colour (llvmpipe) | 1.13 s |
| Render 1920x1080 colour (llvmpipe) | 1.68 s |
| Render 1280x800 wireframe (llvmpipe) | 0.12 s |
| `terrane graph run` 8 nodes, 512x512 (0.2.0 default graph) | 1,766 ms |
| `terrane brush` one raise dab, 512x512 | 23 ms |

Hardware GPU timing (render or editor) has **not** been measured.

## Limits and honest notes

- **Editor: one window, verified by Xvfb smoke only.** The editor was built
  and run on the headless VM through its offscreen snapshot and preview paths
  (llvmpipe Vulkan). The windowed path is exercised only by the CI smoke test
  under Xvfb (`terrane-app --smoke --frames 3 --backend vulkan`). It has not
  been tried by hand on a desktop, on a physical GPU, or on macOS/Windows. On
  llvmpipe a reduced preview frame takes about 70 to 80 ms after warm-up, so
  interaction is usable but not smooth on software rendering.
- **Not built yet.** Road and river carving, mesh objects, prompt tools and
  EXR/TIFF exports are later milestones in `docs/ROADMAP.md` (v0.5.0 is next).
  There is no normal-map generator in 0.4.0: normal and roughness maps are
  imported PNGs, and triplanar blending is a weighted blend, not a full
  tangent-space normal reconstruction. Textures are stored uncompressed in
  `.terrane` files, and the editor imports textures only through projects
  prepared with the CLI or MCP (no PNG file picker). The editor panels are
  mouse-only for cycling and actions; Open/Save use a path text prompt, not a
  native file dialog; graph parameter rows have no scrolling, so long lists
  show the rows that fit above the status line at the 960x640 minimum.
- **Platforms.** The Linux archive was unpacked and run on this VM
  (`terrane --version` prints `terrane 0.4.0`). The macOS arm64 and Windows
  x86_64 archives are built by GitHub Actions runners and were not executed on
  this VM, so they are unverified at runtime. Binaries are not code-signed or
  notarised. The prebuilt archives contain `terrane` and `terrane-mcp`;
  `terrane-app` is built from source.
- **Determinism.** Same seed, parameters, masks and graph give bit-identical
  results for any thread count on the same build and platform. The editor, CLI
  and MCP share one graph evaluator, one brush implementation and one mask/splat
  core; albedo bakes, texture sampling and colour-map export are also
  deterministic for any thread count. Cross-platform bit-identity is not
  claimed because libm `sin`/`cos`/`pow`/`atan` can differ in the last bit
  between platforms.
- **Grid size, masks and textures.** 16 to 8192 per side. Masks and splat
  planes are the same grid size as the heightfield and add one float32 channel
  each to the project file. Textures are stored at their imported PNG size as
  RGBA8 pixels (three 1024x1024 textures make a 1024 project roughly 55 MB).
  Bakes run at grid resolution. 4096x4096 generation was measured; 8192x8192 is
  accepted by the format and code but was not benchmarked. Mask, splat,
  texture and bake benchmarks measure 1024x1024; editor demo runs at 512x512.
- **Water plane.** Island presets (most of the border below sea level) draw an
  open sea to the horizon. Closed terrains draw water only inside the tile.
  Mask and splat views hide water.
- **Benchmarks** are single runs on a shared cloud VM, not averages with error
  bars. They describe this VM, not your hardware.
- **Meshes.** OBJ and STL use a vertex stride; for large grids pick
  `--max-vertices` or `--stride` deliberately so the mesh stays manageable.

## Documentation

- [docs/SPEC.md](docs/SPEC.md) - formats (v1/v2/v3/v4), texture, albedo, mask and splat schema, graph schema, brush formulas, algorithms and guarantees
- [docs/ROADMAP.md](docs/ROADMAP.md) - what shipped and what ships next, up to v1.0.0
- [docs/CHANGELOG.md](docs/CHANGELOG.md) - release notes for 0.4.0, 0.3.0, 0.2.0 and 0.1.0
- [docs/DECISIONS.md](docs/DECISIONS.md) - design choices and why
- [docs/CLI.md](docs/CLI.md) - every command and flag
- [docs/MCP.md](docs/MCP.md) - MCP protocol and all 26 tools
- [docs/PERFORMANCE.md](docs/PERFORMANCE.md) - benchmark method and full results
- [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md) - build, test and style rules
- [docs/BRAND.md](docs/BRAND.md) - Meridian palette, editor look and brand rules

## License

MIT. See [LICENSE](LICENSE).
